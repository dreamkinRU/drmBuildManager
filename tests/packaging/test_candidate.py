import tempfile
import unittest
from pathlib import Path
from check_candidate import check_version, embedded_digest, embedded_files

ROOT = Path(__file__).resolve().parents[2] / "portable-next"


class Candidate(unittest.TestCase):
    def test_wrong_version(self):
        target = (ROOT / "candidate-version.txt").read_text().strip()
        check_version(ROOT, target)
        self.assertRaises(ValueError, check_version, ROOT, target + "0")

    def test_every_external_input_matters(self):
        paths = embedded_files(ROOT)
        known = {"profiles/" + name + "/profile.json" for name in (
            "drmllmstudio-historical", "drmllmstudio-modular-745", "drmllmstudio-modular-local")}
        known.update("tools/modular/" + name for name in (
            "acquire_release.py", "import_release.py", "materialize.py", "studio-preview-745.json"))
        self.assertTrue(known.issubset(paths))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "portable-next"
            for name in paths:
                file = root.parent / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(b"before")
            baseline = embedded_digest(root, paths)
            for name in paths:
                file = root.parent / name
                file.write_bytes(b"after")
                self.assertNotEqual(baseline, embedded_digest(root, paths), name)
                file.write_bytes(b"before")
            (root.parent / "README.md").write_bytes(b"unrelated")
            self.assertEqual(baseline, embedded_digest(root, paths))

    def test_application_version_is_not_a_component_input(self):
        for module in ["build_graph.rs", "studio.rs"]:
            path = ROOT / "src" / module
            if path.exists():
                self.assertNotIn("CARGO_PKG_VERSION", path.read_text("utf-8"))


if __name__ == "__main__":
    unittest.main()
