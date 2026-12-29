import copy
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools/modular'))
import stable_runtime as sr

PIN = json.loads((ROOT / "tools/modular/studio-stable-037.json").read_text())


class Runtime(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.pin = copy.deepcopy(PIN)
        for name in sr.FILES:
            self.pin['assets'][name] = dict(size=len(name), sha256=hashlib.sha256(name.encode()).hexdigest())

    def test_pins(self):
        profile = json.loads((ROOT/'profiles/drmllmstudio-stable-037/profile.json').read_text())
        self.assertEqual((PIN['tag'], PIN['sourceSha']), (profile['releaseTag'], profile['sourceSha']))
        self.assertEqual(set(PIN['assets']), set(sr.FILES))
        self.assertEqual(sum(f['size'] for f in PIN['assets'].values()), 58868224)
        self.assertEqual({Path(i['path']).name for i in profile['outputs']}, set(sr.FILES)|{'drmLLMstudio.exe'})

    def test_cold_offline_and_corruption(self):
        calls = []
        def opener(url,timeout):
            calls.append(url)
            self.assertIn('/releases/download/v0.1.37/',url)
            return io.BytesIO(url.split('/')[-1].encode())
        sr.materialize(self.pin, self.root, opener=opener)
        self.assertEqual(len(calls),7)
        dll = self.root/'candidate'/'ggml.dll'
        dll.write_bytes(b'xxxxxxxx')
        self.assertFalse(sr.valid(dll,self.pin['assets'][dll.name]))
        sr.materialize(self.pin, self.root, True, opener=self.fail)
        self.assertTrue(sr.valid(dll,self.pin['assets'][dll.name]))
        (self.root/'cache'/dll.name).write_bytes(b'xxxxxxxx')
        with self.assertRaises(ValueError):
            sr.materialize(self.pin, self.root, True, opener=self.fail)
        with self.assertRaises(ValueError):
            sr.materialize(self.pin, self.root, opener=lambda url,timeout:io.BytesIO(b'xxxxxxxx'))

    def test_reject_other_release(self):
        for field in ('tag','sourceSha','repository'):
            with self.assertRaises(ValueError):
                sr.materialize({**self.pin,field:'other'},self.root,opener=self.fail)


if __name__ == "__main__":
    unittest.main()
