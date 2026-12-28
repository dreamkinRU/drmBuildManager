"""Изолированная регрессия Stable transaction; все remote-операции фиктивные."""
import base64
import copy
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

sys.path.insert(0,str(Path(__file__).resolve().parents[2]/'tools/release'))
import protected_stable_publish as pub
import protected_stable_preflight as p


class FakeRemote:
    def __init__(self):
        self.old={n:('old:'+n).encode() for n in pub.NAMES}
        self.new={**self.old,**{n:('new:'+n).encode() for n in pub.CHANGED}}
        self.files=dict(self.old);self.preview_files=dict(self.new)
        self.next_id=100
        self.stable={'id':pub.STABLE,'tag_name':'latest','name':'drmBuildManager Stable v0.1.27','body':'previous release','draft':False,'prerelease':False,'target_commitish':'b'*40,'created_at':'start','published_at':'start','updated_at':'start','assets':[self.asset(n,b,i) for i,(n,b) in enumerate(self.old.items(),1)]}
        self.preview={'id':pub.PREVIEW,'tag_name':'preview','name':'drmBuildManager Preview v0.1.29','body':'Preview','draft':False,'prerelease':True,'target_commitish':'a'*40,'created_at':'start','published_at':'start','updated_at':'start','assets':[self.asset(n,b,i) for i,(n,b) in enumerate(self.new.items(),20)]}
        self.main=p.MAIN;self.branch='c'*40;self.ops=[];self.fail=None
    def asset(self,n,b,i):return {'id':i,'name':n,'digest':'sha256:'+pub.digest(b),'size':len(b),'created_at':'now','updated_at':'now','state':'uploaded'}
    def get(self,path):
        if path in ('releases/tags/latest','releases/latest'):return copy.deepcopy(self.stable)
        if path=='releases/tags/preview':return copy.deepcopy(self.preview)
        if path=='git/ref/heads/main':return {'object':{'sha':self.main}}
        if path=='git/ref/heads/'+pub.BRANCH:return {'object':{'sha':self.branch}}
        raise AssertionError(path)
    def download(self,a):
        assert a['id'] in [s['id'] for s in self.stable['assets']]
        return self.files[a['name']]
    def after(self,op):
        self.ops.append(op)
        if self.fail==op:
            self.fail=None
            raise IOError('Injected failure after remote mutation')
    def metadata(self,name,body):
        self.stable.update(name=name,body=body,updated_at='changed')
        self.after(('metadata',name,body))
    def delete(self,a):
        n=a['name'];assert n in pub.CHANGED and a in self.stable['assets']
        self.stable['assets'].remove(a);del self.files[n]
        self.after(('delete',n))
    def upload(self,n,data):
        assert n in pub.CHANGED and n not in self.files
        self.files[n]=data;self.next_id+=1
        self.stable['assets'].append(self.asset(n,data,self.next_id))
        self.after(('upload',n))


class TransactionTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name)
        self.r=FakeRemote();self.old=p.snapshot_identity(self.r.stable);self.prev=p.snapshot_identity(self.r.preview)
        self.env={'GITHUB_RUN_ID':'123','GITHUB_RUN_ATTEMPT':'1','GITHUB_SHA':self.r.branch}
        with patch.object(pub,'candidate_check'):
            self.t=pub.Transaction(self.r,self.env,self.old,self.r.old,self.prev,self.r.new,self.root)
    def assert_restored(self):
        self.assertEqual(self.r.files,self.r.old);self.assertEqual(self.r.stable['name'],self.old['name']);self.assertEqual(self.r.stable['body'],self.old['body'])
        self.assertEqual(p.snapshot_identity(self.r.preview),self.prev)
        self.assertEqual(self.t.state()[0],'old')
        for n in set(pub.NAMES)-set(pub.CHANGED):
            self.assertEqual(pub.file_identity(pub.rows(self.r.stable)[n]),pub.file_identity(pub.rows(self.old)[n]))
        self.assertFalse(self.t.journal.exists());self.assertFalse((self.root/'publication.json').exists())
    def test_success_only_changed_assets_manifest_last(self):
        def e2e():self.assertEqual(self.r.files,self.r.new);self.assertEqual(self.t.state()[0],'final')
        self.t.publish(e2e)
        self.assertEqual([x for x in self.r.ops if x[0]!='metadata'],[('delete','drmbuildmanager.exe'),('upload','drmbuildmanager.exe'),('delete','update.json'),('upload','update.json')])
        self.assertEqual(self.r.files,self.r.new);self.assertFalse(self.t.journal.exists());self.assertTrue((self.root/'publication.json').exists())
        self.assertEqual(p.snapshot_identity(self.r.preview),self.prev)
    def test_failure_after_pending_marker(self):
        self.r.fail=('metadata',*self.t.pending)
        with self.assertRaises(IOError):self.t.publish(lambda:None)
        self.assert_restored()
    def test_failure_after_every_asset_mutation(self):
        for op in ('delete','upload'):
            for n in pub.CHANGED:
                with self.subTest(op=op,n=n):
                    # Each fault case starts with a fresh identical transaction.
                    self.setUp();self.r.fail=(op,n)
                    with self.assertRaises(IOError):self.t.publish(lambda:None)
                    self.assert_restored()
    def test_failure_after_final_metadata(self):
        self.r.fail=('metadata',*self.t.final)
        with self.assertRaises(IOError):self.t.publish(lambda:None)
        self.assert_restored()
    def test_failed_real_update_rollback(self):
        def e2e():raise RuntimeError('UI acceptance failed')
        with self.assertRaisesRegex(RuntimeError,'UI acceptance'):self.t.publish(e2e)
        self.assert_restored()
    def test_cas_drift_before_mutation(self):
        for what in ('main','branch','preview','stable'):
            with self.subTest(what=what):
                self.setUp()
                if what=='main':self.r.main='0'*40
                elif what=='branch':self.r.branch='0'*40
                elif what=='preview':self.r.preview['body']='foreign'
                else:self.r.stable['body']='foreign'
                with self.assertRaises(ValueError):self.t.publish(lambda:None)
                self.assertEqual(self.r.ops,[])
    def test_main_drift_after_mutation_restores_own_stable(self):
        def e2e():self.r.main='0'*40
        with self.assertRaisesRegex(ValueError,'Main moved'):self.t.publish(e2e)
        self.assert_restored()
    def test_foreign_marker_or_digest_not_overwritten(self):
        for foreign in ('marker','digest','profile'):
            with self.subTest(foreign=foreign):
                self.setUp();self.r.metadata(*self.t.pending)
                if foreign=='marker':self.r.stable['body']='foreign transaction'
                elif foreign=='digest':pub.rows(self.r.stable)['drmbuildmanager.exe']['digest']='sha256:'+'0'*64
                else:pub.rows(self.r.stable)['profile-drmbuildmanager.json']['id']=987
                count=len(self.r.ops)
                with self.assertRaises(ValueError):self.t.rollback()
                self.assertEqual(len(self.r.ops),count)
    def test_recover_interrupted_after_delete_and_starter(self):
        for starter in (False,True):
            with self.subTest(starter=starter):
                self.setUp();self.r.metadata(*self.t.pending);self.r.delete(pub.rows(self.r.stable)['drmbuildmanager.exe'])
                if starter:
                    self.r.files['drmbuildmanager.exe']=b''
                    a=self.r.asset('drmbuildmanager.exe',b'',999);a.update(state='starter',digest=None)
                    self.r.stable['assets'].append(a)
                self.t.rollback();self.assert_restored()
    def test_recovery_only_cannot_publish(self):
        t=pub.Transaction(self.r,self.env,self.old,self.r.old,{},None,self.root)
        with self.assertRaisesRegex(ValueError,'cannot publish'):
            t.publish(lambda:None)
        self.assertEqual(self.r.ops,[])
    def test_old_state_no_write(self):
        self.t.rollback();self.assertEqual(self.r.ops,[]);self.assert_restored()


class RequestTests(unittest.TestCase):
    def test_no_default_or_plan_publication(self):
        for q in (p.REQUEST,{**pub.PUBLISH_REQUEST,'publish':False},{**pub.PUBLISH_REQUEST,'publish':1}):
            with self.assertRaises(ValueError):pub.validate_request(q)
        pub.validate_request(pub.PUBLISH_REQUEST)
    def test_prepared_request_is_inactive(self):
        path=Path(__file__).resolve().parents[2]/'release/stable-protected-publish.example.json'
        q=pub.json_read(path.read_bytes())
        self.assertEqual(q,{**pub.PUBLISH_REQUEST,'publish':False})
        with self.assertRaises(ValueError):pub.validate_request(q)
        active=pub.json_read((path.parent/'stable-request.json').read_bytes())
        self.assertIs(active['publish'],False);self.assertNotEqual(active,q)
    def test_owner_guard(self):
        env={'GITHUB_REPOSITORY':p.REPO,'GITHUB_ACTOR':'dreamkinRU','GITHUB_TRIGGERING_ACTOR':'dreamkinRU','GITHUB_REF':'refs/heads/'+pub.BRANCH,'GITHUB_EVENT_NAME':'push','GITHUB_RUN_ATTEMPT':'1','GITHUB_SHA':'a'*40,'GITHUB_RUN_ID':'123'}
        pub.owner(env)
        for key in env:
            with self.subTest(key=key),self.assertRaises(ValueError):pub.owner({**env,key:'invalid'})
    def test_recovery_requires_specific_failed_run(self):
        q={**pub.PUBLISH_REQUEST,'publish':False,'evidence':{**pub.PUBLISH_REQUEST['evidence'],'mode':pub.RECOVERY_MODE,'failedRun':123}}
        self.assertEqual(pub.recovery_request(q),123)
        for run in (pub.PLAN_RUN,pub.FIRST_RESTORE_RUN,pub.PREVIOUS_RESTORE_RUN,pub.RESTORE_RUN,0,True,'123'):
            with self.assertRaises(ValueError):pub.recovery_request({**q,'evidence':{**q['evidence'],'failedRun':run}})
        with self.assertRaises(ValueError):pub.recovery_request({**q,'publish':True})
    def test_failed_run_validation(self):
        repo={'id':p.REPO_ID,'full_name':p.REPO};who={'login':'dreamkinRU'};sha='a'*40
        run={'id':123,'head_sha':sha,'head_branch':pub.BRANCH,'event':'push','path':'.github/workflows/stable-promotion.yml','workflow_id':467389486,'run_attempt':1,'status':'completed','conclusion':'cancelled','repository':repo,'head_repository':repo,'actor':who,'triggering_actor':who}
        raw=json.dumps(pub.PUBLISH_REQUEST).encode();request={'encoding':'base64','size':len(raw),'content':base64.b64encode(raw).decode()}
        job={'total_count':1,'jobs':[{'name':'protected-publish','run_id':123,'run_attempt':1,'head_sha':sha,'conclusion':'cancelled','steps':[{'name':'Publish exact accepted Stable bytes and verify real update','conclusion':'cancelled'}]}]}
        data={'actions/runs/123':run,f'contents/release/stable-request.json?ref={sha}':request,'actions/runs/123/jobs?per_page=100':job}
        self.assertEqual(pub.verify_failed_run(data.__getitem__,123),sha)
        completed=copy.deepcopy(data);completed['actions/runs/123/jobs?per_page=100']['jobs'][0]['steps'][0]['conclusion']='success'
        with self.assertRaisesRegex(ValueError,'Publication step did not fail'):pub.verify_failed_run(completed.__getitem__,123)
        for result in ('success','skipped','neutral'):
            with self.subTest(result=result),self.assertRaises(ValueError):pub.verify_failed_run(lambda path:{**run,'conclusion':result} if path=='actions/runs/123' else data[path],123)
    def test_restore_run_requires_historical_request(self):
        repo={'id':p.REPO_ID,'full_name':p.REPO};who={'login':'dreamkinRU'}
        run={'id':pub.RESTORE_RUN,'head_sha':pub.RESTORE_HEAD,'head_branch':pub.BRANCH,'event':'push','path':'.github/workflows/stable-promotion.yml','workflow_id':467389486,'run_attempt':1,'status':'completed','conclusion':'failure','repository':repo,'head_repository':repo,'actor':who,'triggering_actor':who}
        job={'total_count':1,'jobs':[{'name':'protected-publish','run_id':pub.RESTORE_RUN,'run_attempt':1,'head_sha':pub.RESTORE_HEAD,'conclusion':'failure','steps':[{'name':'Publish exact accepted Stable bytes and verify real update','conclusion':'failure'}]}]}
        def data(request):
            raw=json.dumps(request).encode();content={'encoding':'base64','size':len(raw),'content':base64.b64encode(raw).decode()}
            return {f'actions/runs/{pub.RESTORE_RUN}':run,f'contents/release/stable-request.json?ref={pub.RESTORE_HEAD}':content,f'actions/runs/{pub.RESTORE_RUN}/jobs?per_page=100':job}
        self.assertEqual(pub.verify_failed_run(data(pub.RESTORE_REQUEST).__getitem__,pub.RESTORE_RUN),pub.RESTORE_HEAD)
        with self.assertRaisesRegex(ValueError,'Wrong original publication request'):
            pub.verify_failed_run(data(pub.PUBLISH_REQUEST).__getitem__,pub.RESTORE_RUN)
    def test_plan_provenance(self):
        repo={'id':p.REPO_ID,'full_name':p.REPO};who={'login':'dreamkinRU'}
        run={'id':pub.PLAN_RUN,'head_sha':pub.PLAN_SHA,'head_branch':pub.BRANCH,'event':'push','path':'.github/workflows/stable-promotion.yml','workflow_id':467389486,'run_attempt':1,'status':'completed','conclusion':'success','repository':repo,'head_repository':repo,'actor':who,'triggering_actor':who}
        jobs={'total_count':4,'jobs':[{'id':i,'name':name,'run_id':pub.PLAN_RUN,'head_sha':pub.PLAN_SHA,'run_attempt':1,'status':'completed','conclusion':result,'steps':[{'name':s,'status':'completed','conclusion':'success'} for s in steps]} for name,(i,result,steps) in pub.PLAN_JOBS.items()]}
        artifacts={'total_count':1,'artifacts':[{'id':pub.BACKUP_ID,'name':pub.BACKUP_NAME,'digest':'sha256:'+pub.BACKUP_SHA,'size_in_bytes':pub.BACKUP_SIZE,'expired':False,'workflow_run':{'id':pub.PLAN_RUN,'repository_id':p.REPO_ID,'head_repository_id':p.REPO_ID,'head_branch':pub.BRANCH,'head_sha':pub.PLAN_SHA}}]}
        data={f'actions/runs/{pub.PLAN_RUN}':run,f'actions/runs/{pub.PLAN_RUN}/jobs?per_page=100':jobs,f'actions/runs/{pub.PLAN_RUN}/artifacts?per_page=100':artifacts}
        with patch.object(pub,'read_backup',return_value='OK') as reader:
            self.assertEqual(pub.verify_plan(data.__getitem__,lambda i:b'zip'),'OK')
            reader.assert_called_once_with(b'zip')
            for key,mutator in ((f'actions/runs/{pub.PLAN_RUN}',lambda x:x.update(conclusion='failure')),(f'actions/runs/{pub.PLAN_RUN}/jobs?per_page=100',lambda x:x['jobs'][3].update(conclusion='success')),(f'actions/runs/{pub.PLAN_RUN}/artifacts?per_page=100',lambda x:x['artifacts'][0].update(expired=True))):
                bad=copy.deepcopy(data);mutator(bad[key])
                with self.assertRaises(ValueError):pub.verify_plan(bad.__getitem__,lambda i:b'zip')
    def test_transport_refuses_foreign_asset_and_profile(self):
        fake=FakeRemote();remote=pub.Remote('test-token')
        with self.assertRaisesRegex(ValueError,'Unapproved job log'):remote.job_logs(123)
        with patch.object(remote,'get',side_effect=fake.get),patch.object(remote,'_request') as request:
            foreign=pub.rows(fake.preview)['drmbuildmanager.exe']
            with self.assertRaisesRegex(ValueError,'CAS'):remote.delete(foreign)
            with self.assertRaisesRegex(ValueError,'Only changed'):remote.delete(pub.rows(fake.stable)['profile-drmbuildmanager.json'])
            with self.assertRaisesRegex(ValueError,'already exists'):remote.upload('update.json',b'x')
            request.assert_not_called()
    def test_backup_rejects_bad_hash_and_extra_member(self):
        with self.assertRaisesRegex(ValueError,'ZIP bytes'):pub.read_backup(b'wrong')
        buffer=io.BytesIO()
        with zipfile.ZipFile(buffer,'w') as z:z.writestr('../wrong','x')
        payload=buffer.getvalue()
        with patch.object(pub,'BACKUP_SIZE',len(payload)),patch.object(pub,'BACKUP_SHA',pub.digest(payload)),self.assertRaisesRegex(ValueError,'file set'):
            pub.read_backup(payload)


if __name__=='__main__':unittest.main()
