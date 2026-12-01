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

worker_path = Path(__file__).parents[1] / "src" / "vieneu_turbo_worker.py"
spec = importlib.util.spec_from_file_location("vieneu_turbo_worker", worker_path)
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class TurboWorkerTest(unittest.TestCase):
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
                "voice": "Hải Đăng", "batch_size": 8, "model_cache": directory,
                "segments": [{"ordinal": 0, "text": "Xin chào"}, {"ordinal": 1, "text": "Spring Boot"}],
            }), encoding="utf-8")
            stream = io.StringIO()
            with patch.dict(sys.modules, modules), patch.object(sys, "argv", ["worker", str(manifest), directory]), contextlib.redirect_stdout(stream):
                worker.main()
        return output, calls, [json.loads(line) for line in stream.getvalue().splitlines()]

    def test_batches_keep_order_and_prevent_clipping(self):
        output, calls, events = self.run_worker([
            np.array([0.5, -2.0], dtype=np.float32),
            np.array([0.2, 0.3], dtype=np.float32),
        ])
        self.assertEqual(calls[0][0], ["Xin chào", "Spring Boot"])
        self.assertEqual(calls[0][1]["batch_size"], 8)
        self.assertEqual(events, [{"ordinal": 0}, {"ordinal": 1}])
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
                "voice": "Hải Đăng", "batch_size": 8, "model_cache": directory,
                "segments": [{"ordinal": 0, "text": "Xin chào"}],
            }), encoding="utf-8")
            request = json.dumps({"manifest": str(manifest), "output": directory})
            stdout = io.StringIO()
            stdin = io.StringIO(f"{request}\n{request}\n")
            exit_called = threading.Event()
            with patch.dict(sys.modules, modules), patch.object(sys, "argv", ["worker", "--persistent", str(manifest)]), patch.object(sys, "stdin", stdin), patch.object(worker.os, "_exit", side_effect=lambda code: exit_called.set()), contextlib.redirect_stdout(stdout):
                worker.main()
                self.assertTrue(exit_called.wait(timeout=1))
        self.assertEqual(calls, [["Xin chào"], ["Xin chào"]])
        self.assertEqual(len(loads), 1)
        self.assertEqual([json.loads(line) for line in stdout.getvalue().splitlines()], [
            {"ready": True}, {"ordinal": 0}, {"done": True},
            {"ordinal": 0}, {"done": True},
        ])

    def test_persistent_worker_exits_when_parent_closes_stdin(self):
        script = """
import runpy, sys, types
sys.modules['torch'] = types.SimpleNamespace(cuda=types.SimpleNamespace(is_available=lambda: True))
sys.modules['soundfile'] = types.SimpleNamespace()
sys.modules['huggingface_hub'] = types.SimpleNamespace(snapshot_download=lambda *a, **k: '/model')
sys.modules['vieneu'] = types.SimpleNamespace(Vieneu=lambda **kwargs: object())
sys.argv = sys.argv[1:]
runpy.run_path(sys.argv[0], run_name='__main__')
"""
        with tempfile.TemporaryDirectory() as directory:
            manifest = Path(directory) / "model.json"
            manifest.write_text(json.dumps({"batch_size": 8, "model_cache": directory}), encoding="utf-8")
            process = subprocess.Popen(
                [sys.executable, "-c", script, str(worker_path), "--persistent", str(manifest)],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            try:
                self.assertEqual(json.loads(process.stdout.readline()), {"ready": True})
                process.stdin.close()
                self.assertEqual(process.wait(timeout=5), 0)
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()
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
