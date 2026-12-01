"""Generate one WAV per subtitle using the pinned VieNeu CUDA backend."""

import contextlib
import json
import os
import queue
import sys
import threading
import traceback
from pathlib import Path

MODEL_REVISION = "61b85e3d937fbbacb387714180e8182823512523"
CODEC_REVISION = "6aa02b01e445cc585582cf0ba480bc3ea6c8dd68"

# File sizes belong to the pinned revisions above and detect incomplete cache entries.
MODEL_FILES = {
    "config.json": 1553,
    "speaker_encoder.onnx": 28303423,
    "update/config.json": 2152,
    "update/model.safetensors": 247974928,
    "update/special_tokens_map.json": 1108,
    "update/tokenizer.json": 22320,
    "update/tokenizer_config.json": 8617,
}
CODEC_FILES = {
    "__init__.py": 52,
    "config.json": 7385,
    "configuration_moss_audio_tokenizer.py": 19249,
    "model-00001-of-00001.safetensors": 87922568,
    "model.safetensors.index.json": 34346,
    "modeling_moss_audio_tokenizer.py": 138814,
}


def model_snapshot(repo, revision, cache_dir, files, events, repair_dir):
    root = Path(cache_dir) / ("models--" + repo.replace("/", "--")) / "snapshots" / revision
    for name, size in files.items():
        path = root / name
        if path.is_file() and path.stat().st_size == size:
            continue
        print(json.dumps({"status": f"Đang tải thành phần VieNeu Turbo: {name}"}), file=events, flush=True)
        from huggingface_hub import hf_hub_download
        if not path.exists() and not path.is_symlink():
            from requests import HTTPError
            try:
                hf_hub_download(repo_id=repo, filename=name, revision=revision, cache_dir=cache_dir,
                                token=False, etag_timeout=15)
            except HTTPError as error:
                if error.response is None or error.response.status_code != 416:
                    raise
        if not path.is_file() or path.stat().st_size != size:
            # The Hub leaves an existing snapshot file untouched, even with force_download.
            downloaded = Path(hf_hub_download(
                repo_id=repo, filename=name, revision=revision, cache_dir=repair_dir,
                token=False, etag_timeout=15,
            ))
            if not downloaded.is_file() or downloaded.stat().st_size != size:
                raise RuntimeError(f"Tệp model VieNeu Turbo chưa đầy đủ: {name}")
            path.parent.mkdir(parents=True, exist_ok=True)
            os.replace(downloaded.resolve(), path)
    return str(root)


def load_model(manifest, events):
    with contextlib.redirect_stdout(sys.stderr):
        import numpy as np
        import soundfile as sf
        import torch
        from vieneu import Vieneu

        if not torch.cuda.is_available():
            raise RuntimeError("Không tìm thấy GPU NVIDIA CUDA. Hãy kiểm tra driver hoặc chọn VieNeu Nano.")
        model = model_snapshot("pnnbao-ump/VieNeu-TTS-v3-Turbo", MODEL_REVISION,
                               manifest["model_cache"], MODEL_FILES, events, manifest["repair_dir"])
        codec = model_snapshot("OpenMOSS-Team/MOSS-Audio-Tokenizer-Nano", CODEC_REVISION,
                               manifest["model_cache"], CODEC_FILES, events, manifest["repair_dir"])
        print(json.dumps({"status": "Đang nạp model VieNeu Turbo vào GPU."}), file=events, flush=True)
        return Vieneu(
            mode="v3turbo",
            backbone_repo=model,
            moss_tokenizer=codec,
            device="cuda",
            backend="pytorch",
            max_batch_size=manifest["batch_size"],
        ), np, sf, torch


def synthesize(model, manifest, output, events):
    tts, np, sf, torch = model
    with contextlib.redirect_stdout(sys.stderr):
        segments = manifest["segments"]
        for start in range(0, len(segments), manifest["batch_size"]):
            batch = segments[start : start + manifest["batch_size"]]
            try:
                samples = tts.infer_batch(
                    [segment["text"] for segment in batch],
                    voice=manifest["voice"],
                    batch_size=manifest["batch_size"],
                    apply_watermark=False,
                )
            except torch.cuda.OutOfMemoryError as error:
                raise RuntimeError("Không đủ VRAM cho VieNeu Turbo. Hãy giảm kích thước batch.") from error
            if len(samples) != len(batch):
                raise RuntimeError("VieNeu Turbo trả về sai số đoạn âm thanh.")
            for segment, audio in zip(batch, samples):
                audio = np.asarray(audio, dtype=np.float32).reshape(-1)
                if not audio.size or not np.isfinite(audio).all():
                    raise RuntimeError("VieNeu Turbo trả về âm thanh rỗng hoặc không hợp lệ.")
                peak = float(np.max(np.abs(audio)))
                if peak == 0:
                    raise RuntimeError("VieNeu Turbo trả về âm thanh im lặng.")
                if peak > 0.999:
                    audio = audio * (0.999 / peak)
                path = output / f"{segment['ordinal']}.wav"
                sf.write(str(path), audio, 48000, subtype="PCM_16")
                print(json.dumps({"ordinal": segment["ordinal"]}), file=events, flush=True)


def main():
    events = sys.stdout
    if hasattr(events, "reconfigure"):
        events.reconfigure(encoding="utf-8")
    os.environ["HF_HUB_DISABLE_PROGRESS_BARS"] = "1"
    os.environ.setdefault("HF_HUB_DOWNLOAD_TIMEOUT", "60")
    persistent = sys.argv[1] == "--persistent"
    manifest = json.loads(Path(sys.argv[2] if persistent else sys.argv[1]).read_text(encoding="utf-8"))
    # Windows native imports can stall when the stdin reader starts first.
    model = load_model(manifest, events)
    if persistent:
        requests = queue.Queue()
        def read_requests():
            try:
                for line in sys.stdin:
                    requests.put(line)
            finally:
                requests.put(None)
                os._exit(0)
        threading.Thread(target=read_requests, daemon=True).start()
    print(json.dumps({"ready": True}), file=events, flush=True)
    if persistent:
        while True:
            line = requests.get()
            if line is None:
                break
            request = json.loads(line)
            job = json.loads(Path(request["manifest"]).read_text(encoding="utf-8"))
            synthesize(model, job, Path(request["output"]), events)
            print(json.dumps({"done": True}), file=events, flush=True)
    else:
        synthesize(model, manifest, Path(sys.argv[2]), events)


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        traceback.print_exc()
        cause = error
        while cause.__cause__ is not None:
            cause = cause.__cause__
        if cause is not error:
            print(f"Root cause: {type(cause).__name__}: {cause}", file=sys.stderr, flush=True)
        sys.exit(1)
