"""Offline regression fixtures: live preflight must fail closed on provenance/CAS drift."""
import copy
import unittest
from pathlib import Path
from test_protected_preview_receipt_v1 import ReceiptTests, pack
from protected_stable_preflight_v1 import (
    preflight, FAST, FAST_ID, FAST_STEPS, DELIVERY, DELIVERY_ID, DELIVERY_JOBS,
    REPO, REPO_ID, OWNER, BRANCH, sha, release_snapshot,
)


class LivePreflightTests(unittest.TestCase):
    def setUp(self):
        fixture = ReceiptTests("test_correct_new_schema_read_only")
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        q = copy.deepcopy(fixture.q)
        c = q["candidate"]
        source = c["sourceSha"]
        root = Path(fixture.temp.name)
        fast_path = root / "fast.zip"
        exe = fixture.bundle["candidate/drmbuildmanager.exe"]
        pack(fast_path, {"drmbuildmanager.exe":exe,"sha256.txt":sha(exe).encode()})
        self.plan = {"publish":False,"branchSha":"d"*40,"prNumber":95,"receipt":q,
                     "changed":["drmbuildmanager.exe"]}
        self.api_data = {}
        self.blobs = {}
        repo = {"id":REPO_ID,"full_name":REPO}
        owner = {"login":OWNER}
        branch = "fix/preview"
        tree = "e"*40
        builder = "f"*40
        self.api_data.update({
            "git/ref/heads/main":{"object":{"sha":source}},
            "git/ref/heads/"+BRANCH:{"object":{"sha":self.plan["branchSha"]}},
            "pulls/95":{"merged":True,"state":"closed","merge_commit_sha":source,
                        "user":owner,"base":{"ref":"main","repo":repo},
                        "head":{"sha":source,"ref":branch,"repo":repo}},
            "git/commits/"+source:{"sha":source,"tree":{"sha":tree}},
            "git/trees/"+tree:{"sha":tree,"truncated":False,"tree":[{"path":"portable-next","type":"tree","sha":builder}]},
        })
        def receipt_run(rid,path,wid,event,ref,jobs,skipped=()):
            self.api_data[f"actions/runs/{rid}"] = dict(id=rid,head_sha=source,path=path,
                workflow_id=wid,event=event,head_branch=ref,run_attempt=1,status="completed",
                conclusion="success",repository=repo,head_repository=repo,actor=owner.copy(),
                triggering_actor=owner.copy())
            rows = []
            for name in set(jobs) | set(skipped):
                rows.append(dict(name=name,run_id=rid,run_attempt=1,head_sha=source,status="completed",
                    conclusion="skipped" if name in skipped else "success",
                    steps=[dict(name=s,status="completed",conclusion="success") for s in jobs.get(name,())]))
            self.api_data[f"actions/runs/{rid}/jobs?per_page=100"] = {"total_count":len(rows),"jobs":rows}
        receipt_run(c["fastRun"],FAST,FAST_ID,"pull_request",branch,{"fast":FAST_STEPS})
        receipt_run(c["mainFastRun"],FAST,FAST_ID,"push","main",{"fast":FAST_STEPS})
        receipt_run(q["deliveryRun"],DELIVERY,DELIVERY_ID,"workflow_dispatch","main",DELIVERY_JOBS,
                    ("Recover failed protected Preview delivery",))
        def archive(role,rid,aid,name,ref,path):
            data = path.read_bytes()
            pin = {"id":aid,"name":name,"size":len(data),"sha256":sha(data)}
            self.plan[role]=pin
            a = dict(id=aid,name=name,size_in_bytes=len(data),digest="sha256:"+sha(data),expired=False,
                     workflow_run=dict(id=rid,repository_id=REPO_ID,head_repository_id=REPO_ID,head_branch=ref,head_sha=source))
            key=f"actions/runs/{rid}/artifacts?per_page=100"
            rows=self.api_data.setdefault(key,{"total_count":0,"artifacts":[]})
            rows["artifacts"].append(a); rows["total_count"]+=1
            self.blobs[f"actions/artifacts/{aid}/zip"]=data
        archive("fastArchive",c["fastRun"],c["artifactId"],"builder-release-exe-"+builder,branch,fast_path)
        archive("deliveryArchive",q["deliveryRun"],6,"protected-preview-delivery-evidence","main",fixture.receipt)
        archive("backupArchive",q["deliveryRun"],q["backupArtifactId"],"protected-preview-recovery-bundle","main",fixture.backup)
        for tag,ref,prefix,rid,v in (("preview","preview","candidate",q["previewId"],c["version"]),
                                      ("stable","latest","stable",q["stableId"],q["baselineVersion"])):
            snapshot={"id":rid,"tag_name":ref,"name":f'drmBuildManager {"Preview" if tag=="preview" else "Stable"} v{v}',
                      "body":"pinned","draft":False,"prerelease":tag=="preview","target_commitish":"a"*40,
                      "created_at":"t1","published_at":"t2","updated_at":"t3","assets":[]}
            for i,n in enumerate(sorted(q["candidateHashes"]),1):
                data=fixture.bundle[f"{prefix}/{n}"]; aid=rid*100+i
                snapshot["assets"].append(dict(id=aid,name=n,state="uploaded",size=len(data),
                    digest="sha256:"+sha(data),created_at="t1",updated_at="t2"))
                self.blobs[f"releases/assets/{aid}"]=data
            self.plan[tag]=release_snapshot(snapshot)
            self.api_data["releases/tags/"+ref]=copy.deepcopy(snapshot)
            if tag=="stable": self.api_data["releases/latest"]={"id":rid}
        self.fast_run=f'actions/runs/{c["fastRun"]}'

    def api(self,path):
        return copy.deepcopy(self.api_data[path])

    def download(self,path,size):
        return self.blobs[path]

    def check(self):
        return preflight(self.api,self.download,self.plan)

    def test_correct_read_only_contract(self):
        r=self.check()
        self.assertTrue(r["pass"])
        self.assertFalse(r["publicationAllowed"])

    def test_publish_flag_rejected_before_io(self):
        self.plan["publish"]=True
        with self.assertRaisesRegex(ValueError,"Read-only"):
            preflight(lambda p:self.fail("API called"),self.download,self.plan)

    def test_main_cas(self):
        self.api_data["git/ref/heads/main"]["object"]["sha"]="0"*40
        with self.assertRaisesRegex(ValueError,"Main CAS"):
            self.check()

    def test_branch_cas(self):
        self.api_data["git/ref/heads/"+BRANCH]["object"]["sha"]="0"*40
        with self.assertRaisesRegex(ValueError,"branch CAS"):
            self.check()

    def test_wrong_owner(self):
        self.api_data[self.fast_run]["triggering_actor"]["login"]="other"
        with self.assertRaisesRegex(ValueError,"owner"):
            self.check()

    def test_rerun_rejected(self):
        self.api_data[self.fast_run]["run_attempt"]=2
        with self.assertRaisesRegex(ValueError,"Run provenance"):
            self.check()

    def test_wrong_required_step(self):
        job=self.api_data[self.fast_run+"/jobs?per_page=100"]["jobs"][0]
        job["steps"][0]["conclusion"]="skipped"
        with self.assertRaisesRegex(ValueError,"Missing successful step"):
            self.check()

    def test_expired_artifact(self):
        self.api_data[self.fast_run+"/artifacts?per_page=100"]["artifacts"][0]["expired"]=True
        with self.assertRaisesRegex(ValueError,"Artifact pin"):
            self.check()

    def test_same_size_public_tamper(self):
        aid=self.plan["preview"]["assets"][0]["id"]
        key=f"releases/assets/{aid}"
        self.blobs[key]=b"x"*len(self.blobs[key])
        with self.assertRaisesRegex(ValueError,"Public asset bytes"):
            self.check()

    def test_branch_move_during_reads(self):
        def download(path,size):
            self.api_data["git/ref/heads/"+BRANCH]["object"]["sha"]="0"*40
            return self.blobs[path]
        with self.assertRaisesRegex(ValueError,"branch CAS"):
            preflight(self.api,download,self.plan)

    def test_release_metadata_move(self):
        self.api_data["releases/tags/preview"]["updated_at"]="foreign"
        with self.assertRaisesRegex(ValueError,"Channel CAS"):
            self.check()

    def test_fast_archive_tamper(self):
        aid=self.plan["fastArchive"]["id"]
        key=f"actions/artifacts/{aid}/zip"
        self.blobs[key]=b"x"*len(self.blobs[key])
        with self.assertRaisesRegex(ValueError,"archive pin"):
            self.check()


if __name__=="__main__":
    unittest.main()
