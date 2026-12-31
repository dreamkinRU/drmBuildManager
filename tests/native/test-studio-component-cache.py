"""Проверки переноса между двумя независимыми рабочими папками."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest

cache = runpy.run_path(str(Path(__file__).with_name("studio-component-cache.py")))
transfer = cache["transfer"]


class ComponentCache(unittest.TestCase):
    def test_development_profile_requires_full_commit(self):
        layout = cache["layout"]
        prefix = "drmllmstudio-dev-"
        for digit in "ab":
            self.assertEqual(layout(prefix + digit * 40), layout("drmllmstudio-stable-038"))
        for bad in ("", "a" * 8, "g" * 40, "b" * 41, "../other"):
            with self.assertRaises(ValueError):
                layout(prefix + bad)

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.dest = self.root / "runner"
        self.dest.mkdir()
        self.profile = "drmllmstudio-stable-037"
        self.receipt = self.root / "apps/desktop/src-tauri/target/dbm-graph-stable-037.json"
        self.receipt.parent.mkdir(parents=True)
        self.records = {}
        for component, rel in [
            ("desktop", "target/dbm-stable-037/candidate/drmLLMstudio.exe"),
            ("stable-runtime", "target/dbm-stable-037/candidate/ggml.dll"),
            ("frontend", "apps/desktop/dist/index.html")
        ]:
            path = self.root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(component.encode())
            self.records[component] = {"outputs": {rel: cache["digest"](path)}}
        acl = self.root / "apps/desktop/src-tauri/permissions"
        acl.mkdir()
        (acl / "generated.toml").write_text("generated")
        self.records["desktop"]["outputs"].update({
            "apps/desktop/src-tauri/permissions": "directory",
            "apps/desktop/src-tauri/permissions/generated.toml": cache["digest"](acl / "generated.toml")
        })
        self.receipt.write_text(json.dumps(self.records))

    def test_reader_change_runs_native_without_invalidating_components(self):
        workflow = (Path(__file__).resolve().parents[2] / ".github/workflows/local-modular.yml").read_text(encoding="utf-8")
        reader = "portable-next/src/output_hash.rs"
        self.assertIn(reader, workflow.split("permissions:", 1)[0])
        rules, = [line for line in workflow.splitlines() if line.strip().startswith("RULES:")]
        self.assertNotIn(reader, rules)
        self.assertNotIn("portable-next/src/*", rules)
        for required in ("studio.rs", "build_graph.rs", "profile.json", "tools/modular/*.json",
                         "tools/modular/*.py", "studio-component-cache.py"):
            self.assertIn(required, rules)

    def test_round_trip(self):
        first = transfer(self.root, self.dest, self.profile)
        fresh = self.root / "fresh"
        fresh.mkdir()
        self.assertEqual(transfer(self.dest, fresh, self.profile), first)

    def test_damage_before_copy(self):
        (self.root / "apps/desktop/dist/index.html").write_bytes(b"other")
        with self.assertRaises(ValueError):
            transfer(self.root, self.dest, self.profile)
        self.assertEqual(list(self.dest.iterdir()), [])

    def test_reject_escape_and_wrong_family(self):
        for rel in ["apps/desktop/dist/../../../Cargo.toml", "apps/desktop/dist/x:bad", "target/dbm-stable-038/candidate/file"]:
            self.records["frontend"]["outputs"] = {rel: "directory"}
            self.receipt.write_text(json.dumps(self.records))
            with self.assertRaises(ValueError):
                transfer(self.root, self.dest, self.profile)

    def test_incomplete(self):
        del self.records["frontend"]
        self.receipt.write_text(json.dumps(self.records))
        with self.assertRaises(ValueError):
            transfer(self.root, self.dest, self.profile)


if __name__ == "__main__":
    unittest.main()
