"""Offline production transport gates and fault injection, never real GitHub writes."""
import copy
from urllib.error import HTTPError
import unittest

from protected_stable_live_v1 import Remote, bind_activation, bind_remote_recovery, document_digest, REQUEST, WORKFLOW
from protected_stable_transaction_v1 import plan_digest, sha, asset_rows
from protected_stable_preflight_v1 import REPO, OWNER, BRANCH
import test_protected_stable_transaction_v1 as fixture_module

class FakeTransport(Remote):
    def __init__(self,fixture):
        super().__init__("not-a-real-token",fixture.plan,fixture.env,write=True)
        self.store=copy.deepcopy(fixture.r.data)
        self.content=copy.deepcopy(fixture.r.bytes)
        self.ops=[];self.draft_row=None;self.next_id=98765
    def request(self,path,method="GET",body=None,raw=False,limit=0):
        self.ops.append((method,path))
        if path.startswith("releases/assets/"):
            aid=int(path.split("/")[-1])
            if method=="GET":return self.content[path]
            for r in (self.store["releases/tags/latest"],self.draft_row):
                if r:
                    r["assets"]=[a for a in r["assets"] if a["id"]!=aid]
            return None
        if path.startswith("https://uploads.github.com"):
            rid=int(path.split("/")[-2]);name=path.split("?name=")[-1]
            r=self.draft_row if self.draft_row and self.draft_row["id"]==rid else self.store["releases/tags/latest"]
            self.next_id+=1
            a=dict(id=self.next_id,name=name,state="uploaded",size=len(body),digest="sha256:"+sha(body),created_at="t",updated_at="t")
            r["assets"].append(a);self.content[f'releases/assets/{a["id"]}']=body
            return copy.deepcopy(a)
        if path=="releases" and method=="POST":
            self.draft_row={**body,"id":777,"assets":[]}
            return copy.deepcopy(self.draft_row)
        if path=="releases/777":
            if method=="DELETE":self.draft_row=None;return None
            if self.draft_row is None:raise HTTPError(path,404,"Not found",{},None)
            return copy.deepcopy(self.draft_row)
        if path==f"releases/{self.stable}" and method=="PATCH":
            self.store["releases/tags/latest"].update(body)
            return copy.deepcopy(self.store["releases/tags/latest"])
        return copy.deepcopy(self.store[path])

class LiveTests(unittest.TestCase):
    def setUp(self):
        f=fixture_module.TransactionTests("test_owner_and_attempt")
        f.setUp();self.addCleanup(f.doCleanups)
        self.f=f;self.r=FakeTransport(f)
        self.plan=f.plan; self.audit={"test":1}
        self.head="a"*40;self.parent="b"*40
        self.env={**f.env,"GITHUB_SHA":self.head,"APPROVED_PUSH_BEFORE":self.parent,
                  "GITHUB_WORKFLOW_REF":f"{REPO}/{WORKFLOW}@refs/heads/{BRANCH}"}
        self.req={"publish":True,"physicalAcceptance":True,"reviewedHead":self.parent,
                  "planSha256":plan_digest(self.plan),"auditSha256":document_digest(self.audit),
                  "sourceSha":f.c["sourceSha"],"version":f.c["version"]}
    def bind(self):
        return bind_activation(self.plan,self.audit,self.req,self.env,self.head,[self.parent],[REQUEST])
    def test_exact_approval_rebinds_only_branch_sha(self):
        p,a=self.bind()
        self.assertEqual(p,{**self.plan,"branchSha":self.head})
        self.assertEqual(a["planSha256"],plan_digest(p))
    def test_inactive_or_missing_owner_approval(self):
        self.req={"publish":False}
        with self.assertRaisesRegex(ValueError,"IDLE"):self.bind()
    def test_reject_attempt_actor_workflow_plan_and_parent_mismatch(self):
        for k,v in (("GITHUB_RUN_ATTEMPT","2"),("GITHUB_TRIGGERING_ACTOR","other"),("GITHUB_WORKFLOW_REF","wrong"),("APPROVED_PUSH_BEFORE","0"*40)):
            prev=self.env[k];self.env[k]=v
            with self.assertRaises(ValueError):self.bind()
            self.env[k]=prev
        self.req["planSha256"]="0"*64
        with self.assertRaisesRegex(ValueError,"pins"):self.bind()
    def test_reject_activation_changes_beyond_approval(self):
        with self.assertRaisesRegex(ValueError,"one-file"):
            bind_activation(self.plan,self.audit,self.req,self.env,self.head,[self.parent],[REQUEST,"tools/release/protected_stable_live_v1.py"])
    def test_remote_recovery_only_failed_exact_publication(self):
        failed=self.head; recovery="c"*40
        req={"publish":False,"recover":True,"failedRun":111,"failedHead":failed,
             "planSha256":plan_digest(self.plan),"auditSha256":document_digest(self.audit),
             "sourceSha":self.f.c["sourceSha"],"version":self.f.c["version"]}
        env={**self.env,"GITHUB_SHA":recovery,"APPROVED_PUSH_BEFORE":failed,"GITHUB_RUN_ID":"222"}
        repo={"full_name":REPO};owner={"login":OWNER}
        run={"id":111,"head_sha":failed,"head_branch":BRANCH,"path":WORKFLOW,"event":"push",
             "run_attempt":1,"status":"completed","conclusion":"failure","actor":owner,
             "triggering_actor":owner,"repository":repo,"head_repository":repo}
        job={"name":"publish","run_id":111,"run_attempt":1,"head_sha":failed,"status":"completed","conclusion":"failure"}
        metadata={"actions/runs/111":run,"actions/runs/111/jobs?per_page=100":{"total_count":1,"jobs":[job]}}
        def check():return bind_remote_recovery(self.plan,self.audit,req,self.req,env,recovery,[failed],[REQUEST],metadata.__getitem__)
        bound,approval,oldenv=check()
        self.assertEqual(bound["branchSha"],failed)
        self.assertEqual(oldenv["GITHUB_RUN_ID"],"111")
        self.assertEqual(approval["planSha256"],plan_digest(bound))
        run["conclusion"]="success"
        with self.assertRaisesRegex(ValueError,"failed owner"):check()
        run["conclusion"]="failure";job["conclusion"]="success"
        with self.assertRaisesRegex(ValueError,"No failed publication"):check()

    def test_draft_rehearsal_real_transport_contract(self):
        proof=self.r.probe(self.r.marker,self.f.old,self.f.new)
        self.assertTrue(proof["pass"] and proof["deleted"])
        self.assertEqual(self.r.store["releases/tags/latest"],self.f.r.data["releases/tags/latest"])
        self.assertEqual(self.r.store["releases/tags/preview"],self.f.r.data["releases/tags/preview"])
        self.assertIsNone(self.r.draft_row)
    def test_foreign_and_unchanged_asset_write_refused(self):
        name="profile-drmbuildmanager.json"
        row=asset_rows(self.r.get("releases/tags/latest"))[name]
        with self.assertRaisesRegex(ValueError,"Unchanged"):self.r.delete_asset(self.r.stable,row)
        with self.assertRaisesRegex(ValueError,"Unknown draft"):self.r.upload(self.r.preview,"drmbuildmanager.exe",b"bad")
        self.assertFalse(any(m!="GET" for m,_ in self.r.ops))
    def test_metadata_cas_refuses_foreign_change(self):
        old=self.r.get("releases/tags/latest")
        self.r.store["releases/tags/latest"]["body"]="foreign change"
        with self.assertRaisesRegex(ValueError,"CAS"):self.r.patch(self.r.stable,old,old["name"],self.r.marker)
        self.assertFalse(any(m!="GET" for m,_ in self.r.ops))
    def test_end_to_end_transaction_using_actual_remote_methods(self):
        from protected_stable_transaction_v1 import Transaction
        tx=Transaction(self.r,self.plan,self.f.old,self.f.new,self.f.approval,self.f.env,self.f.root)
        tx.publish(self.f.backup,self.r.probe,self.f.e2e)
        tx.bytes_exact(tx.state()[1],self.f.new)
        self.assertEqual(tx.state()[0],"final")
        self.assertIsNone(self.r.draft_row)
    def test_e2e_failed_actual_remote_methods_restore(self):
        from protected_stable_transaction_v1 import Transaction
        tx=Transaction(self.r,self.plan,self.f.old,self.f.new,self.f.approval,self.f.env,self.f.root)
        def fail():raise OSError("network or UI failure")
        with self.assertRaisesRegex(OSError,"network"):tx.publish(self.f.backup,self.r.probe,fail)
        tx.bytes_exact(tx.state()[1],self.f.old)
        self.assertEqual(tx.state()[0],"old")
        self.assertTrue((self.f.root/"rollback.json").is_file())
if __name__=="__main__":unittest.main()
