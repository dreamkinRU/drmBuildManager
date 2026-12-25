import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("modular", Path(__file__).resolve().parents[2] / "tools/modular/import_release.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

class ImportTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "source"
        self.root.mkdir()
        self.out = self.root.parent / "output"
        for name in m.BASE + m.RUNTIME + (m.SKIN[0],):
            (self.root / name).write_bytes(name.encode())
        (self.root / m.SKIN[1]).write_text(f"{m.digest(self.root / m.SKIN[0])}  {m.SKIN[0]}\n", encoding="ascii")
        self.refresh()

    def refresh(self):
        manifest = self.root / "SHA256SUMS.txt"
        manifest.write_bytes("".join(f"{m.digest(self.root / n)}  {n}\n" for n in m.BASE + m.RUNTIME).encode("ascii"))
        self.pin = m.digest(manifest)
        self.skin_pin = m.digest(self.root / m.SKIN[1])

    def stage(self):
        m.stage(self.root, self.out, self.pin, self.skin_pin)

    def rejected(self):
        with self.assertRaises((ValueError, FileNotFoundError)):
            self.stage()
        self.assertFalse(self.out.exists())

    def test_valid(self):
        self.stage()
        self.assertEqual(set(p.name for p in self.out.iterdir()), set(m.BASE + m.RUNTIME + m.SKIN + ("SHA256SUMS.txt",)))
        m.verify(self.out, self.pin, self.skin_pin)

    def test_tamper(self):
        (self.root / m.RUNTIME[0]).write_bytes(b"tamper")
        self.rejected()

    def test_missing_dll(self):
        (self.root / "ggml.dll").unlink()
        self.rejected()

    def test_budget(self):
        with (self.root / "drm-shaders.pack").open("wb") as f:
            f.truncate(m.LIMIT + 1)
        self.refresh()
        self.rejected()

    def test_manifest_pin(self):
        self.pin = "0" * 64
        self.rejected()

    def test_skin(self):
        (self.root / m.SKIN[0]).write_bytes(b"tamper")
        self.rejected()

    def test_skin_pin(self):
        self.skin_pin = "0" * 64
        self.rejected()

    def test_existing(self):
        self.out.mkdir()
        sentinel = self.out / "keep"
        sentinel.write_bytes(b"keep")
        with self.assertRaises(FileExistsError):
            self.stage()
        self.assertEqual(sentinel.read_bytes(), b"keep")
        self.assertEqual(list(self.out.iterdir()), [sentinel])

    def test_duplicate_manifest(self):
        p = self.root / "SHA256SUMS.txt"
        p.write_bytes(p.read_bytes() + p.read_bytes().splitlines()[0] + b"\n")
        self.pin = m.digest(p)
        self.rejected()

if __name__ == "__main__":
    unittest.main(verbosity=2)
