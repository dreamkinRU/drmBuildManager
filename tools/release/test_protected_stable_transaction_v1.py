"""Fault injection for the inert version-neutral Stable transaction core."""
import copy
from pathlib import Path
import tempfile
import unittest

import test_protected_stable_preflight_v1 as fixture_module
from protected_stable_transaction_v1 import Transaction, plan_digest, sha, asset_rows
from protected_stable_preflight_v1 import BRANCH, PATHS, release_snapshot


class Remote:
    def __init__(self,fixture):
        self.data=copy.deepcopy(fixture.api_data)
        self.bytes=copy.deepcopy(fixture.blobs)
        self.writes=[]
        self.next_id=90000
        self.fail_upload=None

    def get(self,path):
        return copy.deepcopy(self.data[path])

    def download(self,row):
        return self.bytes[f'releases/assets/{row["id"]}']

    def patch(self,rid,old,name,body):
        r=self.data["releases/tags/latest"]
        assert r["id"]==rid and r==old
        r["name"],r["body"],r["updated_at"]=name,body,"new"
        self.writes.append(("patch",name))

    def delete_asset(self,rid,row):
        r=self.data["releases/tags/latest"]
        assert r["id"]==rid and row in r["assets"]
        r["assets"].remove(row)
        self.writes.append(("delete",row["name"]))

    def upload(self,rid,name,content):
        r=self.data["releases/tags/latest"]
        assert r["id"]==rid and name not in asset_rows(r)
        if self.fail_upload==name:
            self.fail_upload=None
            raise OSError("injected upload failure")
        self.next_id+=1
        self.bytes[f"releases/assets/{self.next_id}"]=content
        r["assets"].append(dict(id=self.next_id,name=name,state="uploaded",size=len(content),
            digest="sha256:"+sha(content),created_at="new",updated_at="new"))
        self.writes.append(("upload",name))


class TransactionTests(unittest.TestCase):
    def setUp(self):
        f=fixture_module.LivePreflightTests("test_correct_read_only_contract")
        f.setUp()
        self.addCleanup(f.doCleanups)
        self.r=Remote(f)
        self.plan=copy.deepcopy(f.plan)
        self.q,self.c=self.plan["receipt"],self.plan["receipt"]["candidate"]
        self.old,self.new=({a["name"]:self.r.download(a) for a in self.plan[tag]["assets"]} for tag in ("stable","preview"))
        self.approval={"publish":True,"version":self.c["version"],"sourceSha":self.c["sourceSha"],
                       "planSha256":plan_digest(self.plan),"physicalAcceptance":True}
        self.env=dict(GITHUB_REPOSITORY="dreamkinRU/drmBuildManager",GITHUB_ACTOR="dreamkinRU",
                      GITHUB_TRIGGERING_ACTOR="dreamkinRU",GITHUB_REF="refs/heads/"+BRANCH,
                      GITHUB_SHA=self.plan["branchSha"],GITHUB_RUN_ATTEMPT="1",GITHUB_RUN_ID="123",
                      GITHUB_EVENT_NAME="push")
        temp=tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root=Path(temp.name)/"tx"

    def transaction(self):
        return Transaction(self.r,self.plan,self.old,self.new,self.approval,self.env,self.root)

    def backup(self):
        return dict(stableHashes=self.q["stableHashes"],backupArtifactId=self.q["backupArtifactId"],
                    backupArchiveSha256=self.q["backupArchiveSha256"],baseline=self.old)

    def probe(self,marker,baseline,candidate):
        return dict(pass_=True,**{"pass":True},draftReleaseId=777,deleted=True,
                    transaction=marker,sha256=self.q["stableHashes"])

    def e2e(self):
        e={"from":self.q["baselineVersion"],"to":self.c["version"],"sourceSha":self.c["sourceSha"],
           "mode":"actual-button","platform":"win32","changed":[PATHS[n] for n in self.plan["changed"]]}
        e.update({k:True for k in ("pass","realButton","publicStable","allSha256","restartHealthAck","unchangedMtime",
              "settingsPreserved","projectsPreserved","logsPreserved","noFurtherUpdate")})
        co=dict(expectedVersion=self.c["version"],expectedSource=self.c["sourceSha"],channel="Stable",
                dialog="Подтверждение обновления приложения", button="Установить обновление",
                cancelButton="Отмена обновления",attempted=True,ownedWindow=True,exactText=True,controlledDom=True,
                appPid=2,dialogPid=2,cancelCount=1)
        co["message"]=f'Канал Stable. Скачать и установить drmBuildManager {self.c["version"]} ({self.c["sourceSha"][:12]})? Приложение перезапустится. Настройки, проекты и журналы сохранятся. ZIP не требуется.'
        return e,co

    def publish(self,tx=None,backup=None,probe=None,e2e=None):
        (tx or self.transaction()).publish(backup or self.backup,probe or self.probe,e2e or self.e2e)

    def test_exact_promotion_manifest_last_and_unchanged_profiles(self):
        self.publish()
        uploads=[n for op,n in self.r.writes if op=="upload"]
        self.assertEqual(uploads,["drmbuildmanager.exe","update.json"])
        r=self.r.get("releases/tags/latest")
        self.assertEqual({a["name"]:self.r.download(a) for a in r["assets"]},self.new)
        self.assertEqual(self.r.get("releases/tags/preview"),self.r.data["releases/tags/preview"])
        self.assertTrue((self.root/"publication.json").is_file())
        self.assertFalse((self.root/"transaction.json").exists())

    def test_owner_and_attempt(self):
        self.env["GITHUB_RUN_ATTEMPT"]="2"
        with self.assertRaisesRegex(ValueError,"one-shot"):
            self.transaction()
        self.assertEqual(self.r.writes,[])

    def test_approval_is_bound_to_exact_plan(self):
        self.approval["planSha256"]="0"*64
        with self.assertRaisesRegex(ValueError,"exact owner"):
            self.transaction()
        self.assertEqual(self.r.writes,[])

    def test_refuse_missing_backup(self):
        with self.assertRaisesRegex(ValueError,"Durable backup"):
            self.publish(backup=lambda:{})
        self.assertEqual(self.r.writes,[])

    def test_refuse_missing_probe(self):
        with self.assertRaisesRegex(ValueError,"rollback probe"):
            self.publish(probe=lambda *args:{"pass":False})
        self.assertEqual(self.r.writes,[])

    def test_upload_error_restores_old_payload(self):
        self.r.fail_upload="update.json"
        with self.assertRaisesRegex(OSError,"injected"):
            self.publish()
        tx=self.transaction()
        self.assertEqual(tx.state()[0],"old")
        tx.bytes_exact(tx.state()[1],self.old)
        self.assertTrue((self.root/"rollback.json").is_file())

    def test_e2e_failure_rolls_back(self):
        def e2e():
            e,c=self.e2e(); e["realButton"]=False
            return e,c
        with self.assertRaisesRegex(ValueError,"realButton"):
            self.publish(e2e=e2e)
        tx=self.transaction()
        self.assertEqual(tx.state()[0],"old")
        tx.bytes_exact(tx.state()[1],self.old)

    def test_foreign_stable_metadata_is_never_overwritten(self):
        def e2e():
            self.r.data["releases/tags/latest"]["body"]="foreign change"
            raise OSError("failed")
        with self.assertRaisesRegex(ValueError,"Foreign Stable transaction"):
            self.publish(e2e=e2e)
        self.assertEqual(self.r.get("releases/tags/latest")["body"],"foreign change")
        self.assertTrue((self.root/"transaction.json").is_file())

    def test_moved_preview_aborts_before_mutation(self):
        def probe(*args):
            self.r.data["releases/tags/preview"]["updated_at"]="foreign"
            return self.probe(*args)
        with self.assertRaisesRegex(ValueError,"Channel CAS"):
            self.publish(probe=probe)
        self.assertEqual(self.r.writes,[])

    def test_pending_journal_refuses_second_attempt(self):
        self.root.mkdir()
        (self.root/"transaction.json").write_text("{}")
        with self.assertRaisesRegex(ValueError,"Unresolved"):
            self.publish()
        self.assertEqual(self.r.writes,[])


if __name__=="__main__":
    unittest.main()
