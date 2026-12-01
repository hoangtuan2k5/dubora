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


def load_model(manifest):
    with contextlib.redirect_stdout(sys.stderr):
        import numpy as np
        import soundfile as sf
        import torch
        from huggingface_hub import snapshot_download
        from vieneu import Vieneu

        if not torch.cuda.is_available():
            raise RuntimeError("Không tìm thấy GPU NVIDIA CUDA. Hãy kiểm tra driver hoặc chọn VieNeu Nano.")
        model = snapshot_download(
            "pnnbao-ump/VieNeu-TTS-v3-Turbo",
            revision=MODEL_REVISION,
            cache_dir=manifest["model_cache"],
            allow_patterns=["config.json", "speaker_encoder.onnx", "update/*"],
            token=False,
        )
        codec = snapshot_download(
            "OpenMOSS-Team/MOSS-Audio-Tokenizer-Nano",
            revision=CODEC_REVISION,
            cache_dir=manifest["model_cache"],
            allow_patterns=["*.json", "*.py", "*.safetensors"],
            token=False,
        )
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
    persistent = sys.argv[1] == "--persistent"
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
    manifest = json.loads(Path(sys.argv[2] if persistent else sys.argv[1]).read_text(encoding="utf-8"))
    model = load_model(manifest)
    if persistent:
        print(json.dumps({"ready": True}), file=events, flush=True)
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
