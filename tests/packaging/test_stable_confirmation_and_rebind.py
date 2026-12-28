"""Узкие тесты исправления подтверждения и подтверждённого CAS после отката."""
import base64
import copy
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

sys.path.insert(0,str(Path(__file__).resolve().parents[2]/'tools/release'))
import stable_confirmation as c
import protected_stable_publish as pub
import protected_stable_preflight as p
from test_protected_stable_publish import FakeRemote


class ConfirmationTests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        self.scripts={c.E2E_PATH:b'// exact E2E\n',c.ENV_PATH:b'// exact accepted environment\n',c.UIA_PATH:b'// exact accepted UIA\n'}
        self.blobs={n:c.git_blob(b) for n,b in self.scripts.items()}
        self.receipt={'attempted':True,'ownedWindow':True,'exactText':True,'controlledDom':True,
                      'appPid':6684,'dialogPid':6684,'cancelCount':1,'expectedVersion':c.VERSION,
                      'expectedSource':c.SOURCE,'channel':'Stable','dialog':'Подтверждение обновления приложения',
                      'message':c.MESSAGE,'button':'Установить обновление','cancelButton':'Отмена обновления'}
    def test_exact_overlay_copies_unchanged_accepted_files(self):
        with patch.object(c,'BLOBS',self.blobs):
            script,env=c.prepare(Path('accepted-source'),self.root,read=lambda _,n:self.scripts[n])
        self.assertEqual(script.read_bytes(),self.scripts[c.E2E_PATH]);self.assertEqual(script.with_name('update-e2e-env.mjs').read_bytes(),self.scripts[c.ENV_PATH]);self.assertEqual(script.with_name('preview-uia-original.ps1').read_bytes(),self.scripts[c.UIA_PATH])
        self.assertEqual(script.with_name('preview-uia.ps1').read_bytes(),(c.ROOT/'tests/native/stable-confirmation-uia.ps1').read_bytes())
        self.assertEqual(env,{})
    def test_confirmation_uses_script_relative_receipt_without_filtered_env(self):
        with patch.object(c,'BLOBS',self.blobs):
            script,_=c.prepare(Path('accepted-source'),self.root,read=lambda _,n:self.scripts[n])
        uia=script.with_name('preview-uia.ps1').read_text(encoding='utf-8-sig')
        self.assertNotIn('DBM_STABLE_CONFIRM_',uia)
        self.assertIn('../../../stable-confirmation.json',uia)
        self.assertIn(f"$version='{c.VERSION}'; $source='{p.SOURCE}'",uia)
        self.assertEqual((script.parent/'../../../stable-confirmation.json').resolve(),self.root/'stable-confirmation.json')
    def test_tampered_accepted_harness_is_refused(self):
        for path in self.scripts:
            with self.subTest(path=path),patch.object(c,'BLOBS',self.blobs),self.assertRaisesRegex(ValueError,'blob mismatch'):
                c.prepare(Path('accepted-source'),self.root,read=lambda _,n,p=path:b'changed' if n==p else self.scripts[n])
    @unittest.skipUnless(shutil.which('node'),'Node.js is required')
    def test_overlay_resolves_e2e_imports(self):
        scripts={**self.scripts,
                 c.E2E_PATH:b'import {updateTestEnvironment} from "./update-e2e-env.mjs";\nif (!updateTestEnvironment()) process.exit(1);\n',
                 c.ENV_PATH:b'export function updateTestEnvironment() { return true; }\n'}
        blobs={n:c.git_blob(b) for n,b in scripts.items()}
        with patch.object(c,'BLOBS',blobs):
            script,_=c.prepare(Path('accepted-source'),self.root,read=lambda _,n:scripts[n])
        subprocess.run(['node',str(script)],check=True,timeout=10)
    def test_valid_receipt(self):
        f=self.root/'stable-confirmation.json';f.write_text(json.dumps(self.receipt),encoding='utf-8')
        self.assertEqual(c.verify_receipt(f),self.receipt)
    def test_receipt_rejects_wrong_channel_pid_and_labels(self):
        f=self.root/'stable-confirmation.json'
        for k,v in [('channel','Preview'),('dialogPid',1),('appPid',True),('cancelCount',True),('cancelCount',2),('button','Установить'),('cancelButton','Отмена'),('expectedVersion','0.1.28'),('expectedSource','0'*40),('message','wrong'),('exactText',False),('attempted',False)]:
            with self.subTest(field=k),self.assertRaises(ValueError):
                f.write_text(json.dumps({**self.receipt,k:v}),encoding='utf-8');c.verify_receipt(f)
    def test_preexisting_receipt_refused(self):
        (self.root/'stable-confirmation.json').write_text('{}')
        with patch.object(c,'BLOBS',self.blobs),self.assertRaisesRegex(ValueError,'Stale'):
            c.prepare(Path('.'),self.root,lambda _,n:self.scripts[n])


class RebindTests(unittest.TestCase):
    def setUp(self):
        fake=FakeRemote();self.old=p.snapshot_identity(fake.stable);self.baseline=fake.old;self.restored=copy.deepcopy(self.old);self.restored['updated_at']='rollback'
        for n in pub.CHANGED:
            a=pub.rows(self.restored)[n];a['id']+=100;a['created_at']='rollback';a['updated_at']='rollback'
        marker=f'protected-stable-run:{pub.RESTORE_RUN}:1;plan:{pub.PLAN_RUN};source:{p.SOURCE}'
        self.rollback={'pass':True,'planRun':pub.PLAN_RUN,'backupArtifact':pub.BACKUP_ID,'transaction':marker,'sha256':{n:pub.digest(b) for n,b in self.baseline.items()}}
        self.failure={'pass':False,'mode':'actual-button','sourceSha':p.SOURCE,'from':'0.1.27','to':'0.1.29',
                      'error':'actual update confirmation or process exit timed out: Missing absolute Stable confirmation receipt path'}
        self.log=('Stable confirmation contract PASS: 1 exact logged dialog, 8 rejected variants\n'
                  'Missing absolute Stable confirmation receipt path\n'
                  'actual update confirmation or process exit timed out\n').encode()
        self.steps=[{'name':n,'status':'completed','conclusion':'success'} for n in ('Restore interrupted transaction if runner remains available','Run actions/upload-artifact@v4')]
        self.job={'name':'protected-publish','id':pub.RESTORE_JOB,'steps':self.steps}
    def evidence(self,extra=False):
        b=io.BytesIO()
        with zipfile.ZipFile(b,'w') as z:
            z.writestr('rollback.json',json.dumps(self.rollback));z.writestr('stable-update-evidence.json',json.dumps(self.failure))
            if extra:z.writestr('transaction.json','{}')
        return b.getvalue()
    def verify(self,*,check_live=True,live=None,extra=False,pinned=None,run_snapshot=None,artifact_change=None):
        payload=self.evidence(extra)
        a={'id':pub.RESTORE_ARTIFACT,'name':pub.RESTORE_NAME,'digest':'sha256:'+pub.digest(payload),'size_in_bytes':len(payload),'expired':False,
           'workflow_run':{'id':pub.RESTORE_RUN,'repository_id':p.REPO_ID,'head_repository_id':p.REPO_ID,'head_branch':pub.BRANCH,'head_sha':pub.RESTORE_HEAD}}
        a.update(artifact_change or {})
        d={f'actions/runs/{pub.RESTORE_RUN}/jobs?per_page=100':{'total_count':1,'jobs':[self.job]},f'actions/runs/{pub.RESTORE_RUN}/artifacts?per_page=100':{'total_count':1,'artifacts':[a]}}
        if live is not None:d['releases/tags/latest']=live
        elif check_live:d['releases/tags/latest']=self.restored
        snap=self.restored if run_snapshot is None else run_snapshot
        with patch.object(pub,'verify_failed_run',return_value=pub.RESTORE_HEAD),patch.object(pub,'read_restored_snapshot',return_value=snap),patch.object(pub,'RESTORE_SHA',pub.digest(payload)),patch.object(pub,'RESTORE_SIZE',len(payload)),patch.object(pub,'RESTORE_LOG_SHA',pub.digest(self.log)),patch.object(pub,'RESTORE_LOG_SIZE',len(self.log)),patch.object(pub,'RESTORED_SNAPSHOT_SHA',pinned or pub.snapshot_sha(snap)):
            return pub.verify_restored_baseline(d.__getitem__,lambda _:payload,lambda _:self.log,self.old,self.baseline,check_live=check_live)
    def test_rebind_exact_and_rollback_without_live_baseline(self):
        self.assertEqual(self.verify(),self.restored)
        # Mid-transaction recovery must bind the same original proof, not current mixed assets.
        self.assertEqual(self.verify(check_live=False),self.restored)
    def test_live_cas_moved(self):
        moved=copy.deepcopy(self.restored);pub.rows(moved)['update.json']['id']+=1
        with self.assertRaisesRegex(ValueError,'Restored Stable CAS'):self.verify(live=moved)
    def test_snapshot_pin_mismatch(self):
        with self.assertRaisesRegex(ValueError,'fingerprint pin'):self.verify(pinned='0'*64)
    def test_unchanged_profile_identity_not_rebindable(self):
        moved=copy.deepcopy(self.restored);pub.rows(moved)['profile-drmbuildmanager.json']['id']+=999
        with self.assertRaisesRegex(ValueError,'profile identity'):self.verify(run_snapshot=moved)
    def test_changed_bytes_not_rebindable(self):
        moved=copy.deepcopy(self.restored);pub.rows(moved)['update.json']['digest']='sha256:'+'0'*64
        with self.assertRaisesRegex(ValueError,'asset bytes'):self.verify(run_snapshot=moved)
    def test_foreign_metadata_not_rebindable(self):
        with self.assertRaisesRegex(ValueError,'metadata differs'):self.verify(run_snapshot={**self.restored,'body':'foreign'})
    def test_failed_or_wrong_rollback_proof_rejected(self):
        for k,v in [('pass',False),('transaction','another'),('backupArtifact',1),('sha256',{})]:
            with self.subTest(field=k):
                old=self.rollback[k];self.rollback[k]=v
                with self.assertRaisesRegex(ValueError,'Rollback proof'):self.verify()
                self.rollback[k]=old
    def test_unresolved_or_expired_artifact_rejected(self):
        with self.assertRaisesRegex(ValueError,'unresolved'):self.verify(extra=True)
        with self.assertRaisesRegex(ValueError,'Wrong rollback artifact'):self.verify(artifact_change={'expired':True})
    def test_missing_successful_restore_step_rejected(self):
        self.steps[0]['conclusion']='failure'
        with self.assertRaisesRegex(ValueError,'Missing rollback step'):self.verify()
    def test_failed_receipt_log_required(self):
        self.log=b'Stable confirmation contract PASS; different failure'
        with self.assertRaisesRegex(ValueError,'Unexpected rollback failure log'):self.verify()
    def test_failed_acceptance_signature_required(self):
        self.failure['error']='different failure'
        with self.assertRaisesRegex(ValueError,'Unexpected failed acceptance evidence'):self.verify()
    def test_original_request_cannot_publish_again(self):
        for q in (pub.ORIGINAL_PUBLISH_REQUEST,pub.RESTORE_REQUEST):
            with self.subTest(request=q['evidence'].get('restoredRun')),self.assertRaises(ValueError):pub.validate_request(q)
        pub.validate_request(pub.PUBLISH_REQUEST)
        q={**pub.PUBLISH_REQUEST,'publish':False,'evidence':{**pub.PUBLISH_REQUEST['evidence'],'mode':pub.RECOVERY_MODE,'failedRun':pub.RESTORE_RUN}}
        with self.assertRaises(ValueError):pub.recovery_request(q)


if __name__=='__main__':unittest.main()
