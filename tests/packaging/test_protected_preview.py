"""Air-gapped targeted release transaction regressions; no GitHub writes."""
import importlib.util
import io
import zipfile
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import urllib.parse

path = Path(__file__).resolve().parents[2] / "tools/release/protected_preview.py"
spec = importlib.util.spec_from_file_location("protected_preview", path)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

SRC = "1" * 40
OLD_SRC = "2" * 40
STABLE_SRC = "3" * 40
ENV = {
    "GITHUB_RUN_ID":"88","GITHUB_RUN_ATTEMPT":"1","GITHUB_SHA":SRC,
    "GITHUB_REPOSITORY":m.REPO,"GITHUB_ACTOR":"dreamkinRU","GITHUB_EVENT_NAME":"workflow_dispatch",
    "GITHUB_REF":"refs/heads/main","INPUT_OPERATION":"publish"
}


def fixture(folder, ver, source):
    folder.mkdir(parents=True)
    rows = []
    for n in m.NAMES[:-1]:
        b = f"{ver} {n}".encode()
        (folder/n).write_bytes(b)
        rows.append({"asset":n,"path":m.PATHS[n],"bytes":len(b),"sha256":m.digest(b)})
    (folder/"update.json").write_text(json.dumps({"schemaVersion":1,"version":ver,"sourceSha":source,"files":rows}))
    return m.file_hashes(folder)


class FakeApi:
    def __init__(self):
        self.releases = {}
        self.tables = {}
        self.ids = {}
        self.seq = 100
        self.writes = []
        self.fail_upload = None

    def add_release(self,rid,tag,folder=None,draft=False):
        self.releases[rid] = {"id":rid,"tag_name":tag,"target_commitish":SRC,"name":tag,"body":"baseline", "updated_at":"T", "draft":draft,"prerelease":tag!="latest","immutable":False,
                              "upload_url":f"https://uploads.github.com/repos/{m.REPO}/releases/{rid}/assets{{?name,label}}"}
        self.tables[rid] = {}
        if folder:
            for n in m.NAMES:
                self.add_asset(rid,n,(folder/n).read_bytes())
        return self.releases[rid].copy()

    def add_asset(self,rid,n,b):
        self.seq += 1
        a = {"id":self.seq,"name":n,"size":len(b),"digest":"sha256:"+m.digest(b),"state":"uploaded"}
        self.tables[rid][n] = a
        self.ids[self.seq] = (rid,n,b)
        return a.copy()

    def request(self,path,method="GET",body=None,raw=False,mime="application/json"):
        if method!="GET":
            self.writes.append((method,path))
        if path.startswith("https://uploads.github.com"):
            parts = urllib.parse.urlsplit(path)
            rid = int(parts.path.split("/")[-2]); n = urllib.parse.parse_qs(parts.query)["name"][0]
            if self.fail_upload==(rid,n):
                self.fail_upload=None
                raise RuntimeError("injected partial upload failure")
            return self.add_asset(rid,n,body)
        if path=="/releases/latest":
            return self.releases[2].copy()
        if path=="/releases/tags/preview":
            return self.releases[1].copy()
        if path=="/releases" and method=="POST":
            return self.add_release(3,body["tag_name"],draft=True)
        if path.startswith("/releases/assets/"):
            aid = int(path.split("/")[-1]); rid,n,b = self.ids[aid]
            if method=="DELETE":
                del self.tables[rid][n];del self.ids[aid];return None
            return b
        if path.endswith("/assets?per_page=100"):
            rid=int(path.split("/")[2])
            return [x.copy() for x in self.tables[rid].values()]
        if path.startswith("/releases/"):
            rid=int(path.split("/")[2])
            if method=="PATCH":
                self.releases[rid].update({k:v for k,v in body.items() if k!="make_latest"})
            elif method=="DELETE":
                del self.releases[rid];del self.tables[rid];return None
            return self.releases[rid].copy()
        raise AssertionError(path)


class ProtectedPreviewTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.api = FakeApi()
        self.g = m.Gate(self.api,self.root,dict(ENV))
        self.old = fixture(self.g.bundle/"previous","2.3.0",OLD_SRC)
        self.stable = fixture(self.g.bundle/"stable","2.2.0",STABLE_SRC)
        self.new = fixture(self.g.bundle/"candidate","2.4.0",SRC)
        previous=self.api.add_release(1,"preview",self.g.bundle/"previous")
        stable=self.api.add_release(2,"latest",self.g.bundle/"stable")
        self.c={"sourceSha":SRC,"version":"2.4.0","fastRun":100,"mainFastRun":101,"artifactId":200,"exeSha":self.new[m.NAMES[0]],"previousManifest":self.old["update.json"]}
        self.s={"schema":1,"operation":"publish","producerRun":88,"producerAttempt":1,"candidate":self.c,
                "preview":self.g.meta(previous),"stable":self.g.meta(stable),"previewAssets":self.g.fingerprint(1),"stableAssets":self.g.fingerprint(2),"candidateHashes":self.new}
        self.g.state_path.write_text(json.dumps(self.s))

    def assert_restored(self):
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(1)),self.old)
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(2)),self.stable)
        self.assertEqual(self.api.releases[1]["body"],"baseline")

    def test_read_only_token_refuses_mutation(self):
        with self.assertRaisesRegex(RuntimeError,"Read-only"):
            m.GitHub("not-a-token",read_only=True).request("/releases","POST",{})
        self.assertEqual(self.api.writes,[])

    def test_dynamic_version_and_full_bundle(self):
        self.g.verify_bundle(self.s)
        self.g.check_unchanged(self.s)
        self.assertEqual(self.api.writes,[])

    def test_previous_manifest_compare_and_swap(self):
        self.s["candidate"]["previousManifest"]="a"*64
        with self.assertRaisesRegex(RuntimeError,"Previous manifest"):
            self.g.verify_bundle(self.s)

    def test_candidate_tamper(self):
        (self.g.bundle/"candidate"/m.NAMES[0]).write_bytes(b"evil")
        with self.assertRaisesRegex(RuntimeError,"Candidate bytes"):
            self.g.verify_bundle(self.s)

    def test_manifest_target_path(self):
        p=self.g.bundle/"candidate"/"update.json"
        doc=json.loads(p.read_text());doc["files"][0]["path"]="../other.exe";p.write_text(json.dumps(doc))
        with self.assertRaisesRegex(RuntimeError,"Manifest payload"):
            m.manifest(p.parent)

    def test_remote_draft_roundtrip(self):
        self.g.probe(self.s)
        self.assert_restored()
        self.assertNotIn(3,self.api.releases)
        self.assertTrue(json.loads((self.g.evidence/"rollback-probe.json").read_text())["pass"])

    def test_stable_write_forbidden(self):
        with self.assertRaisesRegex(RuntimeError,"Stable write"):
            self.g.write_payload(self.s,2,self.g.bundle/"candidate")
        self.assertEqual(self.api.writes,[])

    def test_manifest_uploaded_last(self):
        self.api.request("/releases/1","PATCH",self.g.pending_meta(self.s))
        self.g.write_payload(self.s,1,self.g.bundle/"candidate")
        uploads=[urllib.parse.parse_qs(urllib.parse.urlsplit(p).query)["name"][0] for method,p in self.api.writes if method=="POST"]
        self.assertEqual(uploads,list(m.NAMES))

    def test_public_write_requires_owned_transaction(self):
        with self.assertRaisesRegex(RuntimeError,"requires transaction marker"):
            self.g.write_payload(self.s,1,self.g.bundle/"candidate")
        self.assertEqual(self.api.writes,[])

    def test_interrupted_upload_remote_recovery(self):
        self.api.request("/releases/1","PATCH",self.g.pending_meta(self.s))
        self.api.fail_upload=(1,m.NAMES[1])
        with self.assertRaisesRegex(RuntimeError,"injected"):
            self.g.write_payload(self.s,1,self.g.bundle/"candidate")
        # New instance models the original runner being gone.
        g=m.Gate(self.api,self.root,dict(ENV))
        g.rollback(g.load_bundle())
        self.assert_restored()

    def test_foreign_transaction_refused(self):
        self.api.releases[1]["body"]="newer unrelated version"
        with self.assertRaisesRegex(RuntimeError,"Unrelated Preview transaction"):
            self.g.rollback(self.s)
        self.assertEqual(self.api.writes,[])

    def test_missing_transaction_marker_refused(self):
        self.api.add_asset(1,m.NAMES[0],(self.g.bundle/"candidate"/m.NAMES[0]).read_bytes())
        with self.assertRaisesRegex(RuntimeError,"Missing transaction marker"):
            self.g.rollback(self.s)
        self.assertEqual(self.api.writes,[])

    def test_foreign_bytes_refused_even_inside_transaction(self):
        self.api.request("/releases/1","PATCH",self.g.pending_meta(self.s))
        self.api.add_asset(1,m.NAMES[0],b"other unseen exe")
        before=len(self.api.writes)
        with self.assertRaisesRegex(RuntimeError,"Unrelated Preview asset"):
            self.g.rollback(self.s)
        self.assertEqual(len(self.api.writes),before)

    def test_stable_changed_blocks_publication(self):
        self.api.add_asset(2,m.NAMES[0],b"other stable")
        with self.assertRaisesRegex(RuntimeError,"Stable changed"):
            self.g.check_unchanged(self.s)
        self.assertEqual(self.api.writes,[])

    def test_already_restored_no_mutation(self):
        self.g.rollback(self.s)
        self.assert_restored()
        self.assertEqual(self.api.writes,[])

    def mock_publish(self):
        return patch.multiple(self.g,owner=lambda:None,candidate_inputs=lambda:self.c,
                              provenance=lambda c:("4"*40,"artifact"),live_main=lambda s:None,
                              bundle_artifact=lambda *args:({},{}),download_bundle=lambda *args:None)

    def test_durable_backup_required_before_mutation(self):
        with self.mock_publish(), patch.object(self.g,"bundle_artifact",side_effect=RuntimeError("Backup not durable")):
            with self.assertRaisesRegex(RuntimeError,"Backup not durable"):
                self.g.publish(1,"a"*64)
        self.assertEqual(self.api.writes,[])

    def test_network_e2e_failure_rolls_back(self):
        with self.mock_publish(), patch.object(self.g,"e2e",side_effect=RuntimeError("E2E failed")):
            with self.assertRaisesRegex(RuntimeError,"E2E failed"):
                self.g.publish(1,"a"*64)
        self.assert_restored()
        self.assertFalse(self.g.marker.exists())

    def test_successful_publish_preserves_stable(self):
        with self.mock_publish(),patch.object(self.g,"e2e",return_value=None):
            self.g.publish(1,"a"*64)
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(1)),self.new)
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(2)),self.stable)
        self.assertFalse(self.g.marker.exists())

    def test_plan_cannot_publish(self):
        self.g.env["INPUT_OPERATION"]="plan"
        with patch.object(self.g,"owner"),self.assertRaisesRegex(RuntimeError,"Explicit publish"):
            self.g.publish(1,"a"*64)
        self.assertEqual(self.api.writes,[])

    def test_non_owner_and_non_main_rejected(self):
        for env in (dict(ENV,GITHUB_ACTOR="other"),dict(ENV,GITHUB_REF="refs/heads/release/test"),dict(ENV,GITHUB_TRIGGERING_ACTOR="other")):
            g=m.Gate(self.api,self.root,env)
            with self.assertRaises(RuntimeError):
                g.owner()
        self.assertEqual(self.api.writes,[])

    def test_archive_digest_and_identity_pinned(self):
        a={"id":200,"name":m.BUNDLE_NAME,"expired":False,"size_in_bytes":100,"workflow_run":{"id":88},"digest":"sha256:"+"a"*64}
        with patch.object(self.g,"call",return_value=a):
            self.assertEqual(self.g.artifact(200,88,m.BUNDLE_NAME,"a"*64),a)
            with self.assertRaisesRegex(RuntimeError,"digest mismatch"):
                self.g.artifact(200,88,m.BUNDLE_NAME,"b"*64)
            with self.assertRaisesRegex(RuntimeError,"run mismatch"):
                self.g.artifact(200,89,m.BUNDLE_NAME,"a"*64)

    def test_exact_zip_bytes_and_safe_entries(self):
        def archive(extra=False):
            b=io.BytesIO()
            with zipfile.ZipFile(b,"w") as z:
                for p in self.g.bundle.rglob("*"):
                    if p.is_file():
                        z.write(p,p.relative_to(self.g.bundle).as_posix())
                if extra:
                    z.writestr("../escape.exe",b"unsafe")
            return b.getvalue()
        good,bad=archive(),archive(True)
        (self.root/"download").mkdir()
        dest=m.Gate(self.api,self.root/"download",dict(ENV))
        with patch.object(dest,"call",return_value=good):
            with self.assertRaisesRegex(RuntimeError,"archive SHA-256 mismatch"):
                dest.download_bundle({"id":200,"size_in_bytes":len(good)},"0"*64)
            self.assertFalse(dest.bundle.exists())
        with patch.object(dest,"call",return_value=bad):
            with self.assertRaisesRegex(RuntimeError,"Unexpected recovery archive entries"):
                dest.download_bundle({"id":200,"size_in_bytes":len(bad)},m.digest(bad))
            self.assertFalse(dest.bundle.exists())
        with patch.object(dest,"call",return_value=good):
            dest.download_bundle({"id":200,"size_in_bytes":len(good)},m.digest(good))
        dest.verify_bundle(dest.load_bundle())


    def test_recovery_requires_failed_run(self):
        r={"status":"completed","conclusion":"success","event":"workflow_dispatch","head_branch":"main","actor":{"login":"dreamkinRU"}}
        with patch.object(self.g,"artifact",return_value={}),patch.object(self.g,"run",return_value=r):
            with self.assertRaisesRegex(RuntimeError,"failed/interrupted"):
                self.g.bundle_artifact(1,"a"*64,2,require_failed=True)


if __name__=="__main__":
    unittest.main()
