"""Check release notes include vendor source references."""

from pathlib import Path
import os
import subprocess
import tempfile
import unittest


class ReleaseSourceLinksTest(unittest.TestCase):
    def test_release_notes_include_upstream_links_and_release_guard(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/build-windows.yml").read_text()
        self.assertIn("https://github.com/FFmpeg/FFmpeg", workflow)
        self.assertIn("https://github.com/yt-dlp/yt-dlp", workflow)
        self.assertNotIn(
            "Các liên kết trên dẫn đến kho mã nguồn gốc; chưa xác minh đầy đủ mã nguồn "
            "tương ứng cho mọi thư viện và công cụ tạo bản đóng gói.",
            workflow,
        )
        self.assertNotIn("THIRD_PARTY_SOURCE_URL", workflow)
        self.assertIn('gh release edit "$RELEASE_TAG" --draft=false --latest', workflow)
        self.assertIn("startsWith(github.ref, 'refs/tags/v')", workflow)
        self.assertIn("bash scripts/verify-release-tag.sh", workflow)
        self.assertIn("--draft --verify-tag", workflow)

    def test_release_guard_rejects_unverified_or_wrong_tags(self):
        root = Path(__file__).resolve().parents[2]
        guard = root / "scripts/verify-release-tag.sh"
        with tempfile.TemporaryDirectory(prefix="dubora-release-guard-") as temp:
            path = Path(temp)
            subprocess.run(["git", "init", "-q", str(path)], check=True)
            subprocess.run(["git", "-C", str(path), "config", "user.name", "Test"], check=True)
            subprocess.run(["git", "-C", str(path), "config", "user.email", "test@example.invalid"], check=True)
            subprocess.run(["git", "-C", str(path), "config", "core.hooksPath", ".git/no-hooks"], check=True)
            (path / "sample").write_text("first\n")
            subprocess.run(["git", "-C", str(path), "add", "sample"], check=True)
            subprocess.run(
                ["git", "-C", str(path), "-c", "user.name=Test", "-c",
                 "user.email=test@example.invalid", "-c", "commit.gpgsign=false",
                 "commit", "-qm", "first"], check=True,
            )
            commit = subprocess.check_output(["git", "-C", str(path), "rev-parse", "HEAD"], text=True).strip()
            subprocess.run(["git", "-C", str(path), "-c", "tag.gpgsign=false",
                            "tag", "-a", "v2.0.0", "-m", "test"], check=True)
            subprocess.run(["git", "-C", str(path), "-c", "tag.gpgsign=false",
                            "tag", "v2.0.1"], check=True)
            fake_bin = path / "bin"
            fake_bin.mkdir()
            fake_gh = fake_bin / "gh"
            fake_gh.write_text('#!/bin/sh\nprintf "%s\\n" "$MOCK_VERIFIED"\n')
            fake_gh.chmod(0o755)
            env = {**os.environ, "PATH": f"{fake_bin}{os.pathsep}{os.environ['PATH']}"}

            def check(tag, ref, expected, verified):
                return subprocess.run(
                    ["bash", str(guard), tag, ref, expected, "example/dubora"],
                    cwd=path, env={**env, "MOCK_VERIFIED": verified},
                    text=True, capture_output=True,
                )

            self.assertEqual(check("v2.0.0", "refs/tags/v2.0.0", commit, "true").returncode, 0)
            self.assertNotEqual(check("v2.0.0", "refs/heads/main", commit, "true").returncode, 0)
            self.assertNotEqual(check("v2.0.0", "refs/tags/v2.0.0", commit, "false").returncode, 0)
            self.assertNotEqual(check("v2.0.1", "refs/tags/v2.0.1", commit, "true").returncode, 0)
            (path / "sample").write_text("second\n")
            subprocess.run(["git", "-C", str(path), "add", "sample"], check=True)
            subprocess.run(
                ["git", "-C", str(path), "-c", "user.name=Test", "-c",
                 "user.email=test@example.invalid", "-c", "commit.gpgsign=false",
                 "commit", "-qm", "second"], check=True,
            )
            new_commit = subprocess.check_output(["git", "-C", str(path), "rev-parse", "HEAD"], text=True).strip()
            self.assertNotEqual(check("v2.0.0", "refs/tags/v2.0.0", new_commit, "true").returncode, 0)


if __name__ == "__main__":
    unittest.main()
