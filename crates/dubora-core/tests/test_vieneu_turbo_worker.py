import contextlib
import importlib.util
import io
import json
import subprocess
import sys
import tempfile
import threading
import types
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
from requests import HTTPError

worker_path = Path(__file__).parents[1] / "src" / "vieneu_turbo_worker.py"
spec = importlib.util.spec_from_file_location("vieneu_turbo_worker", worker_path)
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class TurboWorkerTest(unittest.TestCase):
    def test_complete_cache_initializes_and_synthesizes_without_network(self):
        with tempfile.TemporaryDirectory() as directory:
            cache = Path(directory) / "cache"
            model = cache / "models--pnnbao-ump--VieNeu-TTS-v3-Turbo" / "snapshots" / worker.MODEL_REVISION
            codec = cache / "models--OpenMOSS-Team--MOSS-Audio-Tokenizer-Nano" / "snapshots" / worker.CODEC_REVISION
            for root in (model, codec):
                root.mkdir(parents=True)
                (root / "config.json").write_bytes(b"ok")
            repair = cache / ".dubora-repair-test"
            repair.mkdir()
            manifest = Path(directory) / "job.json"
            manifest.write_text(json.dumps({
                "voice": "Adam bựa", "batch_size": 8, "model_cache": str(cache),
                "repair_dir": str(repair), "segments": [{"ordinal": 0, "text": "Xin chào"}],
            }), encoding="utf-8")
            loaded, saved = [], []
            class FakeTts:
                def infer_batch(self, texts, **kwargs):
                    return [np.array([0.5], dtype=np.float32)]
            modules = {
                "torch": types.SimpleNamespace(cuda=types.SimpleNamespace(is_available=lambda: True, OutOfMemoryError=MemoryError)),
                "soundfile": types.SimpleNamespace(write=lambda *args, **kwargs: saved.append(args)),
                "huggingface_hub": types.SimpleNamespace(hf_hub_download=lambda **kwargs: self.fail("network accessed")),
                "vieneu": types.SimpleNamespace(Vieneu=lambda **kwargs: (loaded.append(kwargs), FakeTts())[1]),
            }
            stdout = io.StringIO()
            with patch.dict(worker.MODEL_FILES, {"config.json": 2}, clear=True), patch.dict(worker.CODEC_FILES, {"config.json": 2}, clear=True), patch.dict(sys.modules, modules), patch.object(sys, "argv", ["worker", str(manifest), directory]), contextlib.redirect_stdout(stdout):
                worker.main()
            self.assertEqual(loaded[0]["backbone_repo"], str(model))
            self.assertEqual(loaded[0]["moss_tokenizer"], str(codec))
            self.assertEqual(len(saved), 1)
            self.assertEqual([json.loads(line) for line in stdout.getvalue().splitlines()], [
                {"status": "Đang nạp model VieNeu Turbo vào GPU."}, {"ready": True}, {"ordinal": 0},
            ])

    def test_complete_pinned_snapshot_uses_cache_without_network(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "models--example--model" / "snapshots" / "revision"
            (root / "update").mkdir(parents=True)
            (root / "config.json").write_bytes(b"abc")
            (root / "update/model.bin").write_bytes(b"12345")
            hub = types.SimpleNamespace(hf_hub_download=lambda **kwargs: self.fail("network accessed"))
            with patch.dict(sys.modules, {"huggingface_hub": hub}):
                result = worker.model_snapshot(
                    "example/model", "revision", directory,
                    {"config.json": 3, "update/model.bin": 5}, io.StringIO(), directory,
                )
            self.assertEqual(Path(result), root)

    def test_missing_and_truncated_files_are_repaired_individually(self):
        calls = []
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "models--example--model" / "snapshots" / "revision"
            repair = Path(directory) / ".dubora-repair-test"
            repair.mkdir()
            root.mkdir(parents=True)
            (root / "valid.json").write_bytes(b"ok")
            (root / "truncated.bin").write_bytes(b"x")

            def download(**kwargs):
                calls.append(kwargs)
                path = (Path(kwargs["cache_dir"]) / "models--example--model" /
                        "snapshots" / "revision" / kwargs["filename"])
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"abc")
                return str(path)

            hub = types.SimpleNamespace(hf_hub_download=download)
            with patch.dict(sys.modules, {"huggingface_hub": hub}):
                worker.model_snapshot(
                    "example/model", "revision", directory,
                    {"valid.json": 2, "missing.bin": 3, "truncated.bin": 3}, io.StringIO(), repair,
                )
            self.assertEqual([call["filename"] for call in calls], ["missing.bin", "truncated.bin"])
            self.assertEqual(Path(calls[0]["cache_dir"]), Path(directory))
            self.assertTrue(Path(calls[1]["cache_dir"]).name.startswith(".dubora-repair-"))
            self.assertTrue(all(call["revision"] == "revision" for call in calls))
            self.assertTrue(all(call["etag_timeout"] > 0 for call in calls))
            self.assertEqual((root / "truncated.bin").read_bytes(), b"abc")

    def test_incomplete_download_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "models--example--model" / "snapshots" / "revision"
            root.mkdir(parents=True)
            repair = Path(directory) / ".dubora-repair-test"
            repair.mkdir()
            def download(**kwargs):
                path = (Path(kwargs["cache_dir"]) / "models--example--model" /
                        "snapshots" / "revision" / kwargs["filename"])
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"x")
                return str(path)
            with patch.dict(sys.modules, {"huggingface_hub": types.SimpleNamespace(hf_hub_download=download)}):
                with self.assertRaisesRegex(RuntimeError, "missing.bin"):
                    worker.model_snapshot("example/model", "revision", directory, {"missing.bin": 3}, io.StringIO(), repair)

    def test_failed_repair_preserves_original_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "models--example--model" / "snapshots" / "revision"
            root.mkdir(parents=True)
            repair = Path(directory) / ".dubora-repair-test"
            repair.mkdir()
            original = root / "truncated.bin"
            original.write_bytes(b"x")
            def fail(**kwargs):
                raise OSError("network unavailable")
            with patch.dict(sys.modules, {"huggingface_hub": types.SimpleNamespace(hf_hub_download=fail)}):
                with self.assertRaisesRegex(OSError, "network unavailable"):
                    worker.model_snapshot("example/model", "revision", directory, {"truncated.bin": 3}, io.StringIO(), repair)
            self.assertEqual(original.read_bytes(), b"x")

    def test_invalid_resume_uses_clean_repair_but_other_http_errors_propagate(self):
        for status in (416, 403):
            with self.subTest(status=status), tempfile.TemporaryDirectory() as directory:
                cache = Path(directory)
                repair = cache / ".dubora-repair-test"
                repair.mkdir()
                calls = []

                def download(**kwargs):
                    calls.append(kwargs["cache_dir"])
                    if Path(kwargs["cache_dir"]) == cache:
                        raise HTTPError("server error", response=types.SimpleNamespace(status_code=status))
                    path = repair / "download.bin"
                    path.write_bytes(b"abc")
                    return str(path)

                with patch.dict(sys.modules, {"huggingface_hub": types.SimpleNamespace(hf_hub_download=download)}):
                    if status == 416:
                        root = worker.model_snapshot("example/model", "revision", cache, {"file.bin": 3}, io.StringIO(), repair)
                        self.assertEqual((Path(root) / "file.bin").read_bytes(), b"abc")
                        self.assertEqual(len(calls), 2)
                    else:
                        with self.assertRaises(HTTPError):
                            worker.model_snapshot("example/model", "revision", cache, {"file.bin": 3}, io.StringIO(), repair)
                        self.assertEqual(len(calls), 1)

    def run_worker(self, audios):
        output = {}
        calls = []

        class FakeTts:
            def infer_batch(self, texts, **kwargs):
                calls.append((texts, kwargs))
                return audios[: len(texts)]

        def save(path, audio, rate, subtype):
            output[Path(path).name] = (audio.copy(), rate, subtype)

        fake_torch = types.SimpleNamespace(
            cuda=types.SimpleNamespace(is_available=lambda: True, OutOfMemoryError=MemoryError)
        )
        modules = {
            "torch": fake_torch,
            "soundfile": types.SimpleNamespace(write=save),
            "huggingface_hub": types.SimpleNamespace(snapshot_download=lambda *a, **k: "/model"),
            "vieneu": types.SimpleNamespace(Vieneu=lambda **kwargs: FakeTts()),
        }
        with tempfile.TemporaryDirectory() as directory:
            manifest = Path(directory) / "job.json"
            manifest.write_text(json.dumps({
                "voice": "Hải Đăng", "batch_size": 8, "model_cache": directory, "repair_dir": directory,
                "segments": [{"ordinal": 0, "text": "Xin chào"}, {"ordinal": 1, "text": "Spring Boot"}],
            }), encoding="utf-8")
            stream = io.StringIO()
            with patch.dict(sys.modules, modules), patch.object(worker, "model_snapshot", return_value="/model"), patch.object(sys, "argv", ["worker", str(manifest), directory]), contextlib.redirect_stdout(stream):
                worker.main()
        return output, calls, [json.loads(line) for line in stream.getvalue().splitlines()]

    def test_batches_keep_order_and_prevent_clipping(self):
        output, calls, events = self.run_worker([
            np.array([0.5, -2.0], dtype=np.float32),
            np.array([0.2, 0.3], dtype=np.float32),
        ])
        self.assertEqual(calls[0][0], ["Xin chào", "Spring Boot"])
        self.assertEqual(calls[0][1]["batch_size"], 8)
        self.assertEqual(events, [{"status": "Đang nạp model VieNeu Turbo vào GPU."}, {"ready": True}, {"ordinal": 0}, {"ordinal": 1}])
        self.assertLessEqual(float(np.max(np.abs(output["0.wav"][0]))), 0.9991)
        self.assertEqual(output["1.wav"][1:], (48000, "PCM_16"))

    def test_invalid_audio_is_rejected(self):
        with self.assertRaisesRegex(RuntimeError, "không hợp lệ"):
            self.run_worker([np.array([float("nan")]), np.array([0.1])])

    def test_persistent_worker_loads_once_for_multiple_jobs(self):
        calls = []
        loads = []
        class FakeTts:
            def infer_batch(self, texts, **kwargs):
                calls.append(texts)
                return [np.array([0.5], dtype=np.float32) for _ in texts]
        fake_torch = types.SimpleNamespace(
            cuda=types.SimpleNamespace(is_available=lambda: True, OutOfMemoryError=MemoryError)
        )
        modules = {
            "torch": fake_torch,
            "soundfile": types.SimpleNamespace(write=lambda *args, **kwargs: None),
            "huggingface_hub": types.SimpleNamespace(snapshot_download=lambda *a, **k: "/model"),
            "vieneu": types.SimpleNamespace(Vieneu=lambda **kwargs: (loads.append(kwargs), FakeTts())[1]),
        }
        with tempfile.TemporaryDirectory() as directory:
            manifest = Path(directory) / "job.json"
            manifest.write_text(json.dumps({
                "voice": "Hải Đăng", "batch_size": 8, "model_cache": directory, "repair_dir": directory,
                "segments": [{"ordinal": 0, "text": "Xin chào"}],
            }), encoding="utf-8")
            request = json.dumps({"manifest": str(manifest), "output": directory})
            stdout = io.StringIO()
            stdin = io.StringIO(f"{request}\n{request}\n")
            exit_called = threading.Event()
            original_thread = threading.Thread
            def start_reader(*args, **kwargs):
                self.assertEqual(len(loads), 1, "stdin reader started before model initialization")
                return original_thread(*args, **kwargs)
            with patch.dict(sys.modules, modules), patch.object(worker, "model_snapshot", return_value="/model"), patch.object(worker.threading, "Thread", side_effect=start_reader), patch.object(sys, "argv", ["worker", "--persistent", str(manifest)]), patch.object(sys, "stdin", stdin), patch.object(worker.os, "_exit", side_effect=lambda code: exit_called.set()), contextlib.redirect_stdout(stdout):
                worker.main()
                self.assertTrue(exit_called.wait(timeout=1))
        self.assertEqual(calls, [["Xin chào"], ["Xin chào"]])
        self.assertEqual(len(loads), 1)
        self.assertEqual([json.loads(line) for line in stdout.getvalue().splitlines()], [
            {"status": "Đang nạp model VieNeu Turbo vào GPU."}, {"ready": True}, {"ordinal": 0}, {"done": True},
            {"ordinal": 0}, {"done": True},
        ])

    def test_persistent_worker_exits_when_parent_closes_stdin(self):
        script = """
import faulthandler, importlib.util, sys, types
faulthandler.dump_traceback_later(10, file=sys.stderr)
sys.modules['torch'] = types.SimpleNamespace(cuda=types.SimpleNamespace(is_available=lambda: True))
sys.modules['soundfile'] = types.SimpleNamespace()
sys.modules['huggingface_hub'] = types.SimpleNamespace(snapshot_download=lambda *a, **k: '/model')
sys.modules['vieneu'] = types.SimpleNamespace(Vieneu=lambda **kwargs: object())
sys.argv = sys.argv[1:]
spec = importlib.util.spec_from_file_location('turbo_worker', sys.argv[0])
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)
worker.model_snapshot = lambda *args: '/model'
worker.main()
"""
        with tempfile.TemporaryDirectory() as directory:
            manifest = Path(directory) / "model.json"
            manifest.write_text(json.dumps({"batch_size": 8, "model_cache": directory, "repair_dir": directory}), encoding="utf-8")
            process = subprocess.Popen(
                [sys.executable, "-I", "-X", "utf8", "-u", "-c", script, str(worker_path), "--persistent", str(manifest)],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8",
            )
            def stop_stalled_worker():
                try:
                    process.kill()
                except OSError:
                    pass
            watchdog = threading.Timer(20, stop_stalled_worker)
            watchdog.daemon = True
            watchdog.start()
            try:
                for expected in ({"status": "Đang nạp model VieNeu Turbo vào GPU."}, {"ready": True}):
                    line = process.stdout.readline()
                    if not line:
                        stop_stalled_worker()
                        process.wait(timeout=5)
                        self.fail(f"Worker did not start: {process.stderr.read()}")
                    self.assertEqual(json.loads(line), expected)
                process.stdin.close()
                self.assertEqual(process.wait(timeout=5), 0)
            finally:
                watchdog.cancel()
                if process.poll() is None:
                    process.kill()
                    process.wait()
                if not process.stdin.closed:
                    process.stdin.close()
                process.stdout.close()
                process.stderr.close()

    def test_worker_reports_the_underlying_exception(self):
        script = """
import json, runpy, sys
def fail(*args, **kwargs):
    try:
        raise ValueError("underlying problem")
    except ValueError as error:
        raise RuntimeError("wrapped problem") from error
json.loads = fail
sys.argv = sys.argv[1:]
runpy.run_path(sys.argv[0], run_name="__main__")
"""
        with tempfile.TemporaryDirectory() as directory:
            manifest = Path(directory) / "job.json"
            manifest.write_text("{}", encoding="utf-8")
            result = subprocess.run(
                [sys.executable, "-c", script, str(worker_path), str(manifest), directory],
                capture_output=True, text=True,
            )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Traceback", result.stderr)
        self.assertIn("Root cause: ValueError: underlying problem", result.stderr)


if __name__ == "__main__":
    unittest.main()
