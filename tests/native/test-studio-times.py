"""Regression tests for the disposable Studio target cache."""
import os
from pathlib import Path
import runpy
import subprocess
from tempfile import TemporaryDirectory
import unittest


api = runpy.run_path(str(Path(__file__).with_name("restore-studio-times.py")))


class CacheTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.sql = self.write("crates/drm-storage/src/schema.sql", "SELECT 1")
        self.config = self.write("apps/desktop/src-tauri/tauri.conf.json", "{}")
        self.acl = self.write(api["TAURI"] / "capabilities/default.json", "{}").parent
        self.git("init", "-q")
        self.git("add", ".")
        self.git("-c", "user.name=ci", "-c", "user.email=ci@example.invalid", "commit", "-qm", "test")
        self.pin = self.git("rev-parse", "HEAD").decode().strip()
        self.stamp = int(self.git("show", "-s", "--format=%ct"))
        os.utime(self.sql, (self.stamp + 60,) * 2)

    def write(self, name, contents):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents, encoding="utf-8")
        return path

    def git(self, *args):
        return api["git"](self.root, *args)

    def test_exact_pin_clean_tree_only(self):
        extra = self.write("crates/drm-storage/src/other.sql", "other")
        before = extra.stat().st_mtime_ns
        with self.assertRaises(ValueError):
            api["restore"](self.root, "0" * 40)
        self.config.write_text("changed")
        with self.assertRaises(subprocess.CalledProcessError):
            api["restore"](self.root, self.pin)
        self.assertGreater(self.sql.stat().st_mtime, self.stamp)
        self.git("restore", ".")
        api["restore"](self.root, self.pin)
        for path in self.sql, self.config:
            self.assertEqual(path.stat().st_mtime, self.stamp)
        self.assertEqual(extra.stat().st_mtime_ns, before)

    def test_acl_directory_requires_tracked_children(self):
        extra = self.write(self.acl / "local.json", "{}")
        os.utime(self.acl, (self.stamp + 60,) * 2)
        api["restore"](self.root, self.pin)
        self.assertGreater(self.acl.stat().st_mtime, self.stamp)
        extra.unlink()
        api["restore"](self.root, self.pin)
        self.assertEqual(self.acl.stat().st_mtime, self.stamp)

    def test_generated_inputs_must_match_as_a_set(self):
        self.write("apps/desktop/dist/index.html", "page")
        js = self.write("apps/desktop/dist/app.js", "bundle")
        self.write(api["TAURI"] / "icons/icon.ico", "icon")
        worker = self.write(api["TAURI"] / "binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe", "worker")
        os.utime(js, (self.stamp + 60,) * 2)
        def check(record=False):
            api["generated"](self.root, self.pin, record)
        check()
        self.assertGreater(js.stat().st_mtime, self.stamp)
        check(True)
        worker.write_text("edited")
        check()
        self.assertGreater(js.stat().st_mtime, self.stamp)
        worker.write_text("worker")
        extra = self.write("apps/desktop/dist/extra.js", "extra")
        check()
        self.assertGreater(js.stat().st_mtime, self.stamp)
        extra.unlink()
        check()
        self.assertEqual(js.stat().st_mtime, self.stamp)


if __name__ == "__main__":
    unittest.main()
