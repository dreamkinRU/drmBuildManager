"""Self-contained synthetic Git regressions. No native build or GPU needed."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).parent))
from ci_native_impact import classify


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], check=True, text=True,
                          capture_output=True).stdout.strip()


class ScopeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        git(self.root, "init")
        git(self.root, "config", "user.email", "ci@local.test")
        git(self.root, "config", "user.name", "CI")
        for d in ("portable-next", "profiles", ".github/workflows"):
            (self.root / d).mkdir(parents=True)
        self.version("0.1.20")
        (self.root / "profiles/profile.json").write_text("{}")
        (self.root / ".github/workflows/local-modular.yml").write_text("name: native\n")
        self.base = self.commit()

    def version(self, v):
        (self.root / "portable-next/Cargo.toml").write_text(
            f'[package]\nname = "drmbuildmanager"\nversion = "{v}"\nedition = "2021"\n')
        (self.root / "portable-next/Cargo.lock").write_text(
            f'version = 4\n[[package]]\nname = "drmbuildmanager"\nversion = "{v}"\n')
        (self.root / "portable-next/tauri.conf.json").write_text(
            json.dumps({"productName": "drmBuildManager", "version": v}))

    def commit(self):
        git(self.root, "add", ".")
        git(self.root, "commit", "-m", "fixture")
        return git(self.root, "rev-parse", "HEAD")

    def decide(self):
        head = self.commit()
        old = Path.cwd()
        try:
            import os
            os.chdir(self.root)
            return classify(self.base, head)[0]
        finally:
            os.chdir(old)

    def test_version_bump_and_ci_gate(self):
        self.version("0.1.21")
        (self.root / ".github/workflows/local-modular.yml").write_text("name: native\n# gate\n")
        self.assertTrue(self.decide())

    def test_ci_script_only(self):
        (self.root / "tests/packaging").mkdir(parents=True)
        (self.root / "tests/packaging/ci_reuse_pr.cjs").write_text("CI helper")
        self.assertTrue(self.decide())

    def test_source_change_never_reuses(self):
        self.version("0.1.21")
        (self.root / "portable-next/ui").mkdir()
        (self.root / "portable-next/ui/app.js").write_text("product changed")
        self.assertFalse(self.decide())

    def test_profile_change_never_reuses(self):
        (self.root / "profiles/profile.json").write_text('{"modified":true}')
        self.assertFalse(self.decide())

    def test_cargo_metadata_tamper(self):
        self.version("0.1.21")
        path = self.root / "portable-next/Cargo.toml"
        path.write_text(path.read_text() + 'rust-version = "1.99"\n')
        self.assertFalse(self.decide())

    def test_lock_metadata_tamper(self):
        self.version("0.1.21")
        path = self.root / "portable-next/Cargo.lock"
        path.write_text(path.read_text() + 'checksum = "malicious"\n')
        self.assertFalse(self.decide())

    def test_tauri_metadata_tamper(self):
        self.version("0.1.21")
        path = self.root / "portable-next/tauri.conf.json"
        doc = json.loads(path.read_text())
        doc["identifier"] = "different"
        path.write_text(json.dumps(doc))
        self.assertFalse(self.decide())

    def test_inconsistent_version(self):
        self.version("0.1.21")
        path = self.root / "portable-next/Cargo.lock"
        path.write_text(path.read_text().replace("0.1.21", "0.1.20"))
        self.assertFalse(self.decide())

    def test_downgrade(self):
        self.version("0.1.19")
        self.assertFalse(self.decide())

    def test_missing_ancestor(self):
        self.version("0.1.21")
        head = self.commit()
        old = Path.cwd()
        try:
            import os
            os.chdir(self.root)
            self.assertFalse(classify("0"*40, head)[0])
        finally:
            os.chdir(old)

    def test_no_change(self):
        old = Path.cwd()
        try:
            import os
            os.chdir(self.root)
            self.assertFalse(classify(self.base, self.base)[0])
        finally:
            os.chdir(old)


if __name__ == "__main__":
    unittest.main()
