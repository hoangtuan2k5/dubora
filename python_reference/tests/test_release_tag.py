import os
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().parents[2] / "scripts/sign-release-tag.sh"


class ReleaseTagTest(unittest.TestCase):
    def test_changelog_ignores_pending_notes_in_both_languages(self):
        script = SCRIPT.parents[1] / "scripts/changelog-release.py"
        with tempfile.TemporaryDirectory(prefix="dubora-changelog-") as temp:
            changelog = Path(temp) / "CHANGELOG.md"
            for heading in ("Chưa phát hành", "Unreleased"):
                changelog.write_text(
                    f"## [{heading}]\n\nChưa đưa vào bản phát hành.\n\n"
                    f"## [2.0.2] - 2026-11-30\n\n### Sửa lỗi\n\nĐã sửa.\n\n"
                    f"## [{heading}]\n\nKhông thuộc bản 2.0.2.\n",
                    encoding="utf-8",
                )
                version = subprocess.check_output(
                    [sys.executable, str(script), "version", str(changelog)], text=True
                ).strip()
                notes = subprocess.check_output(
                    [sys.executable, str(script), "notes", str(changelog)], text=True
                )
                self.assertEqual(version, "2.0.2")
                self.assertIn("Đã sửa.", notes)
                self.assertNotIn("Không thuộc", notes)

    @unittest.skipUnless(shutil.which("python3.11"), "requires Python 3.11 for tomllib")
    def test_release_metadata_rejects_mismatched_application_versions(self):
        project = SCRIPT.parents[1]
        workflow = (project / ".github/workflows/build-windows.yml").read_text()
        version = subprocess.check_output([sys.executable, str(project / "scripts/changelog-release.py"),
                                           "version", str(project / "CHANGELOG.md")], text=True).strip()
        step = workflow.split("      - name: Read version and notes from CHANGELOG\n", 1)[1]
        script = textwrap.dedent(step.split("        run: |\n", 1)[1].split("\n      - name:", 1)[0])
        with tempfile.TemporaryDirectory(prefix="dubora-release-metadata-") as tmp:
            root = Path(tmp)
            for name in ("Cargo.toml", "Cargo.lock", "CHANGELOG.md", "apps/desktop/package.json",
                         "apps/desktop/package-lock.json", "apps/desktop/src-tauri/tauri.conf.json",
                         f"docs/releases/v{version}.md", "scripts/changelog-release.py"):
                dest = root / name
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(project / name, dest)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            (bin_dir / "python3").symlink_to(shutil.which("python3.11"))
            env = {**os.environ, "PATH": f"{bin_dir}{os.pathsep}{os.environ['PATH']}",
                   "RUNNER_TEMP": str(root), "GITHUB_OUTPUT": str(root / "output")}
            subprocess.run(["bash", "-e", "-o", "pipefail", "-c", script], cwd=root,
                           env=env, check=True, capture_output=True, text=True)
            self.assertIn(f"tag=v{version}", (root / "output").read_text())
            self.assertIn("## Nhật ký thay đổi", (root / "release-notes.md").read_text())
            package = root / "apps/desktop/package.json"
            package.write_text(package.read_text().replace(f'"version": "{version}"', '"version": "999.999.999"', 1))
            mismatch = subprocess.run(["bash", "-e", "-o", "pipefail", "-c", script], cwd=root,
                                      env=env, capture_output=True, text=True)
            self.assertNotEqual(mismatch.returncode, 0)
            self.assertIn("Version mismatch", mismatch.stderr)

    def test_main_build_skips_old_version_and_advanced_main(self):
        workflow = (SCRIPT.parents[1] / ".github/workflows/build-windows.yml").read_text()
        step = workflow.split("      - name: Create or validate release tag\n", 1)[1]
        step = step.split("        run: |\n", 1)[1].split("\n      - name:", 1)[0]
        script = textwrap.dedent(step)
        with tempfile.TemporaryDirectory(prefix="dubora-release-plan-") as tmp:
            root = Path(tmp)
            remote, repo = root / "remote.git", root / "repo"

            def git(*args, cwd=None):
                return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()

            git("init", "--bare", str(remote))
            git("init", "-b", "main", str(repo))
            git("config", "user.name", "Test", cwd=repo)
            git("config", "user.email", "test@example.test", cwd=repo)
            git("config", "commit.gpgsign", "false", cwd=repo)
            git("remote", "add", "origin", str(remote), cwd=repo)
            (repo / "file").write_text("one", encoding="utf-8")
            git("add", "file", cwd=repo)
            git("commit", "-m", "first", cwd=repo)
            git("-c", "tag.gpgsign=false", "tag", "v1.0.0", cwd=repo)
            (repo / "file").write_text("two", encoding="utf-8")
            git("commit", "-am", "second", cwd=repo)
            head = git("rev-parse", "HEAD", cwd=repo)
            git("push", "origin", "main", "refs/tags/v1.0.0", cwd=repo)
            output = root / "output"
            env = {**os.environ, "GITHUB_REF": "refs/heads/main", "GITHUB_SHA": head,
                   "GITHUB_OUTPUT": str(output), "GITHUB_REPOSITORY": "example/test",
                   "RELEASE_TAG": "v1.0.0"}
            subprocess.run(["bash", "-c", script], cwd=repo, env=env, check=True, capture_output=True, text=True)
            self.assertIn("publish=false", output.read_text())
            output.unlink()
            env.update(GITHUB_SHA="0" * 40, RELEASE_TAG="v2.0.0")
            subprocess.run(["bash", "-c", script], cwd=repo, env=env, check=True, capture_output=True, text=True)
            self.assertIn("publish=false", output.read_text())
            self.assertEqual(git("--git-dir", str(remote), "tag", "--list", "v2.0.0"), "")

    def test_signs_and_pushes_exact_commit_without_replacing_a_tag(self):
        with tempfile.TemporaryDirectory(prefix="dubora-release-test-") as tmp:
            root = Path(tmp)
            home = root / "gnupg"
            home.mkdir(mode=0o700)
            env = {**os.environ, "GNUPGHOME": str(home), "GIT_CONFIG_NOSYSTEM": "1"}

            def run(*args, cwd=None, env=env):
                return subprocess.run(args, cwd=cwd, env=env, check=True, capture_output=True, text=True)

            run("gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", "test-passphrase",
                "--quick-generate-key", "Dubora Release Test <release@example.test>", "rsa2048", "sign", "1d")
            private_key = run("gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", "test-passphrase",
                              "--armor", "--export-secret-keys", "release@example.test").stdout
            remote = root / "remote.git"
            repo = root / "repo"
            run("git", "init", "--bare", str(remote))
            run("git", "init", str(repo))
            run("git", "config", "user.name", "Test", cwd=repo)
            run("git", "config", "user.email", "test@example.test", cwd=repo)
            run("git", "config", "commit.gpgsign", "false", cwd=repo)
            run("git", "remote", "add", "origin", str(remote), cwd=repo)
            (repo / "file.txt").write_text("fixture", encoding="utf-8")
            run("git", "add", "file.txt", cwd=repo)
            run("git", "commit", "-m", "fixture", cwd=repo)
            commit = run("git", "rev-parse", "HEAD", cwd=repo).stdout.strip()
            signing_env = {**env, "RELEASE_GPG_PRIVATE_KEY": private_key,
                           "RELEASE_GPG_PASSPHRASE": "test-passphrase"}
            run("bash", str(SCRIPT), "v1.2.3", commit, cwd=repo, env=signing_env)
            self.assertEqual(run("git", "cat-file", "-t", "v1.2.3", cwd=repo).stdout.strip(), "tag")
            self.assertEqual(run("git", "rev-parse", "v1.2.3^{}", cwd=repo).stdout.strip(), commit)
            run("git", "verify-tag", "v1.2.3", cwd=repo)
            self.assertEqual(run("git", "--git-dir", str(remote), "rev-parse", "refs/tags/v1.2.3^{}").stdout.strip(), commit)
            bad_env = {**signing_env, "RELEASE_GPG_PASSPHRASE": "wrong-passphrase"}
            bad = subprocess.run(["bash", str(SCRIPT), "v1.2.4", commit], cwd=repo,
                                 env=bad_env, capture_output=True, text=True)
            self.assertNotEqual(bad.returncode, 0)
            self.assertNotIn("wrong-passphrase", bad.stdout + bad.stderr)
            self.assertEqual(run("git", "--git-dir", str(remote), "tag", "--list", "v1.2.4").stdout.strip(), "")
            retry = subprocess.run(["bash", str(SCRIPT), "v1.2.3", commit], cwd=repo,
                                   env=signing_env, capture_output=True, text=True)
            self.assertNotEqual(retry.returncode, 0)
            self.assertEqual(run("git", "--git-dir", str(remote), "rev-parse", "refs/tags/v1.2.3^{}").stdout.strip(), commit)
            run("gpgconf", "--kill", "gpg-agent")


if __name__ == "__main__":
    unittest.main()
