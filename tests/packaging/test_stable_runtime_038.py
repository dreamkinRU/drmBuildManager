"""Проверка точного профиля Studio и синтетического кэша без сети."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import unittest
import ssl
import socket
import http.client
from contextlib import redirect_stdout
import urllib.error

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


# The old fixture remains unchanged to preserve the original installed kit.
V2_SPEC = importlib.util.spec_from_file_location(
    "stable_runtime_038_v2", ROOT / "tools/modular/stable_runtime_038_v2.py")
v2 = importlib.util.module_from_spec(V2_SPEC)
V2_SPEC.loader.exec_module(v2)


class ReliableRuntime(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.prev = Path.cwd()
        os.chdir(self.temp.name)
        self.root = Path("target/dbm-stable-038")
        self.name = v2.FILES[0]
        self.blobs = {name: name.encode() for name in v2.FILES}
        self.pin = {"repository": "dreamkinRU/drmLLMstudio", "tag": v2.TAG, "sourceSha": v2.SHA,
                    "assets": {name: {"size": len(blob), "sha256": hashlib.sha256(blob).hexdigest()}
                               for name, blob in self.blobs.items()}}
        self.calls = []
        self.sleeps = []
        self.failures = []
        for folder in ("cache", "candidate"):
            (self.root / folder).mkdir(parents=True)
            for name, blob in self.blobs.items():
                (self.root / folder / name).write_bytes(blob)

    def tearDown(self):
        os.chdir(self.prev)
        self.temp.cleanup()

    def opener(self, url, timeout):
        self.calls.append((url, timeout))
        if self.failures:
            failure = self.failures.pop(0)
            if isinstance(failure, Exception):
                raise failure
            return io.BytesIO(failure)
        return io.BytesIO(self.blobs[url.rsplit("/", 1)[-1]])

    def run_materialize(self, offline=False):
        v2.materialize(self.pin, self.root, offline, self.opener, self.sleeps.append)

    def damage(self):
        for folder in ("cache", "candidate"):
            (self.root / folder / self.name).write_bytes(b"old")

    def assert_no_replacement(self):
        for folder in ("cache", "candidate"):
            path = self.root / folder
            self.assertEqual((path / self.name).read_bytes(), b"old")
            self.assertEqual(set(p.name for p in path.iterdir()), set(v2.FILES))
            for name in v2.FILES[1:]:
                self.assertEqual((path / name).read_bytes(), self.blobs[name])

    def test_candidate_restores_missing_cache_offline(self):
        (self.root / "cache" / self.name).unlink()
        dest = self.root / "candidate" / self.name
        mtime = dest.stat().st_mtime_ns
        self.run_materialize(offline=True)
        self.assertEqual(self.calls, [])
        self.assertEqual((self.root / "cache" / self.name).read_bytes(), self.blobs[self.name])
        self.assertEqual(dest.stat().st_mtime_ns, mtime)

    def test_staged_worker_restores_both_offline(self):
        self.damage()
        staged = Path("apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe")
        staged.parent.mkdir(parents=True)
        staged.write_bytes(self.blobs[self.name])
        self.run_materialize(offline=True)
        self.assertEqual(self.calls, [])
        self.assertEqual(staged.read_bytes(), self.blobs[self.name])
        for folder in ("cache", "candidate"):
            self.assertEqual((self.root / folder / self.name).read_bytes(), self.blobs[self.name])

    def test_valid_cache_recovers_candidate_without_network(self):
        (self.root / "candidate" / self.name).write_bytes(b"bad")
        self.run_materialize(offline=True)
        self.assertEqual(self.calls, [])
        self.assertEqual((self.root / "candidate" / self.name).read_bytes(), self.blobs[self.name])

    def test_tls_timeout_then_partial_then_success(self):
        self.damage()
        self.failures = [urllib.error.URLError(TimeoutError("TLS handshake timeout")), b"x"]
        self.run_materialize()
        self.assertEqual(len(self.calls), 3)
        self.assertEqual(self.sleeps, [1, 2])
        self.assertTrue(all(call[1] == v2.SOCKET_TIMEOUT for call in self.calls))
        self.assertTrue(all(call[0].endswith("/v0.1.38/" + self.name) for call in self.calls))
        for folder in ("cache", "candidate"):
            self.assertEqual((self.root / folder / self.name).read_bytes(), self.blobs[self.name])

    def test_temporary_dns_and_incomplete_read_retry(self):
        self.damage()
        self.failures = [
            urllib.error.URLError(socket.gaierror(socket.EAI_AGAIN, "temporary DNS")),
            http.client.IncompleteRead(b"partial"),
        ]
        self.run_materialize()
        self.assertEqual(len(self.calls), 3)
        self.assertEqual(self.sleeps, [1, 2])

    def test_cp1252_diagnostics_cannot_abort_materialization(self):
        self.damage()
        self.failures = [urllib.error.URLError(TimeoutError("Сбой TLS: проверка"))]
        self.assertEqual(len(self.calls), 0)
        data = io.BytesIO()
        out = io.TextIOWrapper(data, encoding="cp1252", errors="strict")
        with redirect_stdout(out):
            self.run_materialize()
        out.flush()
        self.assertIn(b"retry in 1s", data.getvalue())
        self.assertEqual(len(self.calls), 2)
        out.detach()

    def test_permanent_dns_failure_stops(self):
        self.damage()
        self.failures = [urllib.error.URLError(socket.gaierror(socket.EAI_NONAME, "unknown host"))]
        with self.assertRaises(RuntimeError):
            self.run_materialize()
        self.assertEqual(len(self.calls), 1)
        self.assert_no_replacement()

    def test_three_timeouts_fail_preserving_old_files(self):
        self.damage()
        self.failures = [urllib.error.URLError(TimeoutError("TLS handshake timeout"))] * 3
        with self.assertRaisesRegex(RuntimeError, self.name):
            self.run_materialize()
        self.assertEqual(len(self.calls), 3)
        self.assertEqual(self.sleeps, [1, 2])
        self.assert_no_replacement()

    def test_certificate_failure_is_not_retried(self):
        self.damage()
        self.failures = [urllib.error.URLError(ssl.SSLCertVerificationError("certificate rejected"))]
        with self.assertRaises(RuntimeError):
            self.run_materialize()
        self.assertEqual(len(self.calls), 1)
        self.assertEqual(self.sleeps, [])
        self.assert_no_replacement()

    def test_http_permanent_and_transient(self):
        self.damage()
        self.failures = [urllib.error.HTTPError("https://example.invalid", 404, "Not Found", None, None)]
        with self.assertRaises(RuntimeError):
            self.run_materialize()
        self.assertEqual(len(self.calls), 1)
        self.assert_no_replacement()
        self.failures = [urllib.error.HTTPError("https://example.invalid", 503, "Unavailable", None, None)]
        self.run_materialize()
        self.assertEqual(len(self.calls), 3)
        self.assertEqual(self.sleeps, [1])

    def test_bad_digest_and_oversize_never_replace(self):
        self.damage()
        for bad in (b"x" * len(self.blobs[self.name]), self.blobs[self.name] + b"x"):
            self.failures = [bad]
            with self.assertRaises(ValueError):
                self.run_materialize()
            self.assert_no_replacement()
        self.assertEqual(len(self.calls), 2)
        self.assertEqual(self.sleeps, [])

    def test_offline_missing_and_wrong_staged_hash_fail(self):
        self.damage()
        staged = Path("apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe")
        staged.parent.mkdir(parents=True)
        staged.write_bytes(b"x" * len(self.blobs[self.name]))
        with self.assertRaises(ValueError):
            self.run_materialize(offline=True)
        self.assertEqual(self.calls, [])
        self.assert_no_replacement()

    def test_shared_cas_across_worktrees_offline(self):
        shared = Path(self.temp.name).resolve() / "global" / "components-v1"
        v2.materialize(self.pin, self.root, True, self.opener, self.sleeps.append, shared)
        other = Path(self.temp.name) / "second"
        other.mkdir()
        os.chdir(other)
        v2.materialize(self.pin, self.root, True, self.opener, self.sleeps.append, shared)
        self.assertEqual(self.calls, [])
        for name, blob in self.blobs.items():
            dest = self.root / "candidate" / name
            self.assertEqual(dest.read_bytes(), blob)
            dest.write_bytes(b"changed")
            self.assertTrue(v2.valid(v2.shared_blob(shared, self.pin["assets"][name]), self.pin["assets"][name]))

    def test_shared_corrupt_blob_preserved_and_repaired(self):
        shared = Path(self.temp.name).resolve() / "global"
        spec = self.pin["assets"][self.name]
        v2.materialize(self.pin, self.root, True, self.opener, self.sleeps.append, shared)
        blob = v2.shared_blob(shared, spec)
        blob.write_bytes(b"bad")
        v2.materialize(self.pin, self.root, True, self.opener, self.sleeps.append, shared)
        self.assertTrue(v2.valid(blob, spec))
        self.assertEqual([x.read_bytes() for x in blob.parent.glob(blob.name + ".bad-*")], [b"bad"])
        self.assertEqual(self.calls, [])

    def test_shared_corrupt_missing_local_offline_fails(self):
        shared = Path(self.temp.name).resolve() / "global"
        v2.materialize(self.pin, self.root, True, self.opener, self.sleeps.append, shared)
        v2.shared_blob(shared, self.pin["assets"][self.name]).write_bytes(b"bad")
        self.damage()
        with self.assertRaises(ValueError):
            v2.materialize(self.pin, self.root, True, self.opener, self.sleeps.append, shared)
        self.assertEqual(self.calls, [])
        self.assert_no_replacement()

    def test_shared_parallel_publish(self):
        from concurrent.futures import ThreadPoolExecutor
        shared = Path(self.temp.name).resolve() / "global"
        spec = self.pin["assets"][self.name]
        src = self.root / "cache" / self.name
        with ThreadPoolExecutor(max_workers=4) as pool:
            list(pool.map(lambda _: v2.publish_shared(shared, src, spec), range(12)))
        self.assertTrue(v2.valid(v2.shared_blob(shared, spec), spec))
        self.assertEqual(list(shared.rglob("*.bad-*")), [])

    def test_shared_rejects_reparse_and_invalid_pin(self):
        shared = Path(self.temp.name).resolve() / "global"
        spec = self.pin["assets"][self.name]
        with self.assertRaises(ValueError):
            v2.shared_blob(shared, dict(spec, sha256="../wrong"))
        real = Path(self.temp.name) / "real"
        real.mkdir()
        try:
            shared.symlink_to(real, target_is_directory=True)
        except OSError:
            self.skipTest("symlink not available")
        with self.assertRaises(ValueError):
            v2.shared_blob(shared, spec)

    def test_v2_wiring_leaves_v1_kit_and_receipt_contract(self):
        studio = (ROOT / "portable-next/src/studio.rs").read_text(encoding="utf-8")
        main = (ROOT / "portable-next/src/main.rs").read_text(encoding="utf-8")
        self.assertIn('("stable_runtime_038.py",SCRIPT_038)', studio)
        self.assertIn('("stable_runtime_038_v2.py",SCRIPT_038_V2)', studio)
        self.assertIn('p.join("drmllmstudio-stable-038/stable_runtime_038_v2.py")', main)
        self.assertIn('("материализация".into(),digest(SCRIPT_038))', studio)
        self.assertEqual(v2.FILES, runtime.FILES)
        self.assertEqual((v2.TAG, v2.SHA), (runtime.TAG, runtime.SHA))


if __name__ == "__main__":
    unittest.main()
