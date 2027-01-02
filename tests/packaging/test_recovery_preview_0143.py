"""Offline regression: the recovery checker may read and verify only."""
import copy
import io
import json
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/release"))
import recovery_preview_0143 as r
from protected_preview import PATHS, REQUIRED_FAST, digest

HEAD = "e" * 40
PR = 154


def zipped(files):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for name, value in files.items():
            z.writestr(name, value)
    return out.getvalue()


def payload(version, source, exe):
    files = {r.NAMES[0]: exe, r.NAMES[1]: b'{"project":"builder"}',
             r.NAMES[2]: b'{"project":"studio"}'}
    files["update.json"] = json.dumps({
        "schemaVersion": 1, "version": version, "sourceSha": source,
        "files": [{"asset": n, "path": PATHS[n], "bytes": len(b), "sha256": digest(b)}
                  for n, b in files.items()],
    }).encode()
    return files


def good_job(name, steps):
    return {"name": name, "conclusion": "success",
            "steps": [{"name": s, "conclusion": "success"} for s in steps]}


class Fixture:
    def __init__(self):
        self.c = json.loads(r.CONTRACT.read_text(encoding="utf-8"))
        self.routes = {}
        self.reads = []
        self.after = {}
        c = self.c
        self.env = {"GITHUB_REPOSITORY": r.REPO, "GITHUB_EVENT_NAME": "pull_request",
                    "GITHUB_ACTOR": r.OWNER, "GITHUB_TRIGGERING_ACTOR": r.OWNER,
                    "GITHUB_RUN_ATTEMPT": "1", "GITHUB_REF": f"refs/pull/{PR}/merge",
                    "GITHUB_RUN_ID": "9001"}
        self.open = {"number": PR, "state": "open", "draft": True, "user": {"login": r.OWNER},
                     "head": {"ref": r.BRANCH, "sha": HEAD, "repo": {"full_name": r.REPO}},
                     "base": {"ref": "develop", "sha": c["source"], "repo": {"full_name": r.REPO}}}
        self.event = {"action": "opened", "number": PR, "pull_request": copy.deepcopy(self.open)}
        self.routes[f"/pulls/{PR}"] = self.open
        self.routes[f"/pulls/{c['acceptedPr']}"] = {
            "number": c["acceptedPr"], "state": "closed", "merged": True,
            "merge_commit_sha": c["source"], "head": {"sha": c["source"], "repo": {"full_name": r.REPO}},
            "base": {"ref": "develop", "repo": {"full_name": r.REPO}}}
        for branch, sha in (("main", c["main"]), ("develop", c["source"]), (r.BRANCH, HEAD)):
            self.routes["/git/ref/heads/" + branch] = {"object": {"type": "commit", "sha": sha}}
        self.run(c["fast"]["run"], r.FAST_WORKFLOW, c["source"], r.LIVE_SOURCE_BRANCH)
        self.run(c["production"]["run"], r.PRODUCTION_WORKFLOW, c["source"], r.LIVE_SOURCE_BRANCH)
        self.run(c["previousDeliveryRun"], r.WORKFLOW, c["main"], "main")
        self.jobset(c["fast"]["run"], [good_job("fast", REQUIRED_FAST | {"Verify uploaded EXE and embedded version"})])
        self.jobset(c["production"]["run"], [
            good_job("producer", {"Find successful Fast artifact for this revision"}),
            good_job("portable (auto)", r.PRODUCTION_STEPS),
            {"name": "publish-preview", "conclusion": "skipped"},
            {"name": "retired-preview-publication", "conclusion": "skipped"},
        ])
        exe = b"fixture EXE bytes"
        files = payload(c["version"], c["source"], exe)
        c["candidateHashes"] = {n: digest(b) for n, b in files.items()}
        c["exeBytes"] = len(exe)
        self.bind_archive(c["fast"], zipped({r.NAMES[0]: exe, "sha256.txt": digest(exe).encode()}))
        self.bind_archive(c["production"], zipped(files))
        for key, path in (("preview", "/releases/tags/preview"), ("stable", "/releases/latest")):
            channel = c["channels"][key]
            self.routes[path] = {**channel["meta"], "immutable": False}
            old = payload(channel["version"], channel["source"], key.encode())
            asset_rows = []
            for name, data in old.items():
                a = channel["assets"][name]
                a["sha256"] = digest(data)
                asset_rows.append({"name": name, "id": a["id"], "size": len(data),
                                   "digest": "sha256:" + digest(data)})
                self.routes[f"/releases/assets/{a['id']}"] = data
            self.routes[f"/releases/{channel['meta']['id']}/assets?per_page=100"] = asset_rows

    def run(self, run_id, workflow, source, branch):
        self.routes[f"/actions/runs/{run_id}"] = {
            "id": run_id, "path": workflow, "head_sha": source, "head_repository": {"full_name": r.REPO},
            "head_branch": branch, "status": "completed", "conclusion": "success",
            "run_attempt": 1, "event": "workflow_dispatch", "actor": {"login": r.OWNER},
            "triggering_actor": {"login": r.OWNER}}

    def jobset(self, run_id, jobs):
        self.routes[self.jobpath(run_id)] = {"total_count": len(jobs), "jobs": jobs}

    @staticmethod
    def jobpath(run_id):
        return f"/actions/runs/{run_id}/jobs?filter=latest&per_page=100"

    def bind_archive(self, spec, raw):
        from urllib.parse import quote
        spec["archiveSha256"] = digest(raw)
        a = {"id": spec["artifact"], "name": spec["name"], "expired": False,
             "size_in_bytes": len(raw), "digest": "sha256:" + digest(raw),
             "workflow_run": {"id": spec["run"], "head_sha": self.c["source"],
                              "repository_id": 1, "head_repository_id": 1}}
        self.routes[f"/actions/artifacts/{spec['artifact']}"] = a
        self.routes[f"/actions/artifacts/{spec['artifact']}/zip"] = raw
        self.routes[f"/actions/runs/{spec['run']}/artifacts?name={quote(spec['name'])}&per_page=100"] = {
            "total_count": 1, "artifacts": [a]}

    def request(self, path, method="GET", body=None, raw=False, **kwargs):
        assert method == "GET" and body is None
        self.reads.append(path)
        if path in self.after and self.reads.count(path) > 1:
            return copy.deepcopy(self.after[path])
        return copy.deepcopy(self.routes[path])


class RecoveryTests(unittest.TestCase):
    def setUp(self):
        self.f = Fixture()
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def verify(self):
        with patch.object(r, "check_checkout") as checkout:
            receipt = r.preflight(self.f, self.root, self.f.env, self.f.event, self.root, self.f.c)
            checkout.assert_called_once_with(self.root, HEAD, self.f.c)
            return receipt

    def fail(self, message):
        with self.assertRaisesRegex(RuntimeError, message):
            self.verify()
        self.assertFalse((self.root / "receipt.json").exists())

    def test_exact_package_and_snapshots_get_only(self):
        result = self.verify()
        self.assertEqual(result["status"], "PASS")
        self.assertFalse(result["releaseAuthorized"])
        self.assertEqual(result["publication"], "NOT_RUN")
        self.assertEqual(result["physicalAcceptance"], "NOT_RUN")
        self.assertEqual(result["builderCompilations"], 0)
        self.assertEqual(result["studioCompilations"], 0)
        self.assertTrue((self.root / "receipt.json").is_file())
        for key in ("candidate", "fast", "stable", "preview"):
            self.assertTrue((self.root / key / r.NAMES[0]).is_file())
        self.assertFalse((self.root / "recovery-bundle").exists())

    def test_transport_refuses_write_before_transport(self):
        g = r.GetOnly(self.f)
        for method in ("POST", "PATCH", "DELETE", "PUT"):
            with self.assertRaisesRegex(RuntimeError, "GET-only"):
                g.request("/releases/1", method=method)
        with self.assertRaisesRegex(RuntimeError, "GET-only"):
            g.request("/releases/1", body={})
        with self.assertRaisesRegex(RuntimeError, "GET-only"):
            g.request("https://uploads.github.com/x")
        self.assertFalse(self.f.reads)

    def test_non_owner_and_rerun(self):
        self.f.env["GITHUB_ACTOR"] = "stranger"
        self.fail("Owner")
        self.assertFalse(self.f.reads)

    def test_rerun_refused(self):
        self.f.env["GITHUB_RUN_ATTEMPT"] = "2"
        self.fail("Owner")

    def test_draft_required(self):
        self.f.event["pull_request"]["draft"] = False
        self.fail("Draft PR")

    def test_fork_refused(self):
        self.f.event["pull_request"]["head"]["repo"]["full_name"] = "other/repo"
        self.fail("Draft PR")

    def test_main_moved(self):
        self.f.routes["/git/ref/heads/main"]["object"]["sha"] = "a" * 40
        self.fail("Ref moved: main")

    def test_develop_moved(self):
        self.f.routes["/git/ref/heads/develop"]["object"]["sha"] = "a" * 40
        self.fail("Ref moved: develop")

    def test_gate_ref_moved_midflight(self):
        path = "/git/ref/heads/" + r.BRANCH
        self.f.after[path] = {"object": {"type": "commit", "sha": "a" * 40}}
        self.fail("Ref moved:")

    def test_accepted_pr_not_merged(self):
        self.f.routes["/pulls/153"]["merged"] = False
        self.fail("Accepted PR")

    def test_fast_wrong_source(self):
        self.f.routes[f"/actions/runs/{self.f.c['fast']['run']}"]["head_sha"] = "a" * 40
        self.fail("Run source mismatch")

    def test_fast_missing_gate(self):
        self.f.routes[self.f.jobpath(self.f.c["fast"]["run"])]["jobs"][0]["steps"] = []
        self.fail("Missing full Fast gates")

    def test_production_missing_gate(self):
        self.f.routes[self.f.jobpath(self.f.c["production"]["run"])]["jobs"][1]["steps"] = []
        self.fail("Missing Production gates")

    def test_production_publish_not_skipped(self):
        self.f.routes[self.f.jobpath(self.f.c["production"]["run"])]["jobs"][2]["conclusion"] = "success"
        self.fail("publication was not skipped")

    def test_expired_artifact(self):
        self.f.routes[f"/actions/artifacts/{self.f.c['fast']['artifact']}"]["expired"] = True
        self.fail("Artifact identity/expiry")

    def test_wrong_archive_bytes(self):
        a = self.f.c["fast"]["artifact"]
        data = self.f.routes[f"/actions/artifacts/{a}/zip"]
        self.f.routes[f"/actions/artifacts/{a}/zip"] = b"X" + data[1:]
        self.fail("Downloaded archive SHA-256")

    def test_archive_path_traversal(self):
        self.f.bind_archive(self.f.c["fast"], zipped({"../outside": b"escape", "sha256.txt": b"x"}))
        self.fail("Unexpected archive entries")
        self.assertFalse((self.root.parent / "outside").exists())

    def test_wrong_fast_hash(self):
        self.f.bind_archive(self.f.c["fast"], zipped({r.NAMES[0]: b"wrong", "sha256.txt": b"x"}))
        self.fail("EXE mismatch")

    def test_wrong_candidate_manifest(self):
        files = payload("0.1.44", self.f.c["source"], b"fixture EXE bytes")
        self.f.c["candidateHashes"] = {n: digest(b) for n, b in files.items()}
        self.f.bind_archive(self.f.c["production"], zipped(files))
        self.fail("Manifest version")

    def test_preview_cas(self):
        self.f.routes["/releases/tags/preview"]["updated_at"] = "changed"
        self.fail("Channel metadata/CAS changed: preview")

    def test_stable_cas(self):
        self.f.routes["/releases/latest"]["name"] = "changed"
        self.fail("Channel metadata/CAS changed: stable")

    def test_release_asset_bytes_tampered(self):
        a = self.f.c["channels"]["preview"]["assets"]["update.json"]["id"]
        b = self.f.routes[f"/releases/assets/{a}"]
        self.f.routes[f"/releases/assets/{a}"] = b"X" + b[1:]
        self.fail("Downloaded digest mismatch")

    def test_release_moved_after_snapshots(self):
        self.f.after["/releases/tags/preview"] = {
            **self.f.routes["/releases/tags/preview"], "updated_at": "moved"}
        self.fail("Channel metadata/CAS changed: preview")

    def test_run_attempt_changed_midflight(self):
        path = f"/actions/runs/{self.f.c['fast']['run']}"
        self.f.after[path] = {**self.f.routes[path], "run_attempt": 2}
        self.fail("Run identity changed")


class CheckoutTests(unittest.TestCase):
    def test_real_git_allows_only_direct_additions(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            def git(*args):
                return subprocess.check_output(["git", "-C", str(path), *args], text=True,
                                               stderr=subprocess.STDOUT).strip()
            git("init", "-q")
            git("config", "user.email", "test@example.invalid")
            git("config", "user.name", "Fixture")
            (path / "portable-next").mkdir()
            (path / "portable-next" / "Cargo.toml").write_text("fixture")
            git("add", ".")
            git("commit", "-qm", "source")
            source = git("rev-parse", "HEAD")
            tree = git("rev-parse", "HEAD:portable-next")
            for name in sorted(r.FILES):
                file = path / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("preflight only")
            git("add", ".")
            git("commit", "-qm", "preflight")
            head = git("rev-parse", "HEAD")
            contract = {"source": source, "builderTree": tree}
            r.check_checkout(path, head, contract)
            (path / "portable-next" / "Cargo.toml").write_text("tampered")
            with self.assertRaisesRegex(RuntimeError, "Tracked checkout dirty"):
                r.check_checkout(path, head, contract)
            git("add", ".")
            git("commit", "-qm", "product change")
            with self.assertRaisesRegex(RuntimeError, "single direct child"):
                r.check_checkout(path, git("rev-parse", "HEAD"), contract)


if __name__ == "__main__":
    unittest.main(verbosity=2)
