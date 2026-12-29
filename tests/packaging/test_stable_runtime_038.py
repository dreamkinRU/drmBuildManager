"""Проверка точного профиля Studio и синтетического кэша без сети."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("stable_runtime_038", ROOT / "tools/modular/stable_runtime_038.py")
runtime = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(runtime)


class StableRuntime(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.prev = Path.cwd()
        os.chdir(self.temp.name)
        self.root = Path("target/dbm-stable-038")
        self.blobs = {name: name.encode() for name in runtime.FILES}
        self.pin = {"repository": "dreamkinRU/drmLLMstudio", "tag": runtime.TAG, "sourceSha": runtime.SHA,
                    "assets": {name: {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
                               for name, data in self.blobs.items()}}
        self.calls = []

    def tearDown(self):
        os.chdir(self.prev)
        self.temp.cleanup()

    def opener(self, url, **kwargs):
        self.calls.append(url)
        return io.BytesIO(self.blobs[url.rsplit("/", 1)[-1]])

    def test_exact_cache_and_offline_repair(self):
        runtime.materialize(self.pin, self.root, opener=self.opener)
        self.assertEqual(len(self.calls), len(runtime.FILES))
        self.assertTrue(all("/releases/download/v0.1.38/" in url for url in self.calls))
        self.assertFalse(any(url.endswith("/drmLLMstudio.exe") for url in self.calls))
        name = runtime.FILES[0]
        dest = self.root / "candidate" / name
        dest.write_bytes(b"bad")
        runtime.materialize(self.pin, self.root, offline=True, opener=self.opener)
        self.assertEqual(dest.read_bytes(), self.blobs[name])
        self.assertEqual(len(self.calls), len(runtime.FILES))
        (self.root / "cache" / name).write_bytes(b"bad")
        with self.assertRaises(ValueError):
            runtime.materialize(self.pin, self.root, offline=True, opener=self.opener)

    def test_wrong_sha_and_corrupt_download_refused(self):
        with self.assertRaises(ValueError):
            runtime.materialize(dict(self.pin, sourceSha="0" * 40), self.root, opener=self.opener)
        name = runtime.FILES[0]
        self.blobs[name] = b"x" * len(self.blobs[name])
        with self.assertRaises(ValueError):
            runtime.materialize(self.pin, self.root, opener=self.opener)
        self.assertFalse((self.root / "cache" / name).exists())

    def test_recipe_matches_pin_and_local_desktop(self):
        pin = json.loads((ROOT / "tools/modular/studio-stable-038.json").read_text())
        profile = json.loads((ROOT / "profiles/drmllmstudio-stable-038/profile.json").read_text())
        self.assertEqual((pin["sourceSha"], pin["tag"]), (runtime.SHA, runtime.TAG))
        self.assertEqual((profile["sourceSha"], profile["releaseTag"]), (runtime.SHA, runtime.TAG))
        self.assertEqual(set(pin["assets"]), set(runtime.FILES))
        self.assertEqual({Path(item["path"]).name for item in profile["outputs"] if item["kind"] == "asset"}, set(runtime.FILES))
        self.assertTrue(any(step.get("executable") == "cargo" and "build" in step.get("args", []) and
                            step["env"]["DRM_BUILD_RELEASE_TAG"] == runtime.TAG for step in profile["steps"]))


if __name__ == "__main__":
    unittest.main()
