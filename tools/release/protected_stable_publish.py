"""Owner-authorized, zero-rebuild publication of the accepted Stable 0.1.29.

The default request is idle. No public mutations occur without an exact publish
request, the prior successful plan, and a live compare-and-swap check.
"""
import argparse
import base64
import hashlib
import io
import json
import os
import re
import subprocess
import zipfile
from pathlib import Path
from urllib.parse import quote, urlsplit
from urllib.request import build_opener, HTTPRedirectHandler, Request

import protected_stable_preflight as p
import stable_confirmation as confirmation
from protected_delivery_receipt import require, unique_object

MODE = 'protected-stable-0129-publish'
RECOVERY_MODE = 'protected-stable-0129-recover'
PLAN_RUN = 52269132379
PLAN_SHA = '882caa37ce1e2a3165c8e98eeca0311f1404ca1a'
BACKUP_ID = 18040125335
BACKUP_SHA = '71706b6bb1c8bbbb22233dfce22f878bb89b1a4784be0408b47cf2381564cb7d'
BACKUP_SIZE = 2962823
BACKUP_NAME = 'stable-backup-52269132379-1'
RESTORE_RUN = 52304184263
RESTORE_HEAD = '3b9ea3b4dde53a61954ec6f0673f4714c1f04e62'
RESTORE_JOB = 161758370652
RESTORE_ARTIFACT = 18055130140
RESTORE_SHA = '1dee7508016a706936ac63c31af3c8fdee328049078f20386d617d0d13f4bd1c'
RESTORE_SIZE = 1450
RESTORE_NAME = 'protected-stable-publication-evidence-52304184263-1'
RESTORE_ARTIFACT_FILES = {'rollback.json','stable-update-evidence.json'}
RESTORE_LOG_SHA = 'cf4c33287d66caa283fc1e1d89c432bd611647d23684e79b6f0a17235af64fa6'
RESTORE_LOG_SIZE = 98661
RESTORE_LOG_SIGNATURES = ('Stable confirmation contract PASS: 1 exact logged dialog, 8 rejected variants',
                          'Missing absolute Stable confirmation receipt path',
                          'actual update confirmation or process exit timed out')
RESTORE_ERROR_SIGNATURES = ('actual update confirmation or process exit timed out',
                            'Missing absolute Stable confirmation receipt path')
RESTORED_SNAPSHOT_SHA = '8441e0dc4ca39e328a8d5b96d67290232948cfc1f8a37aca76a8b32f27dd99d5'
FIRST_RESTORE_RUN = 52271923949
PREVIOUS_RESTORE_RUN = 52280667336
PREVIOUS_RESTORE_ARTIFACT = 18043283908
PREVIOUS_RESTORE_SHA = '07f3227ef6d85c3c54dc9673643f7d28460ad91b5c38ca4bc7d6dc6ff8916d75'
PREVIOUS_RESTORE_LOG_SHA = '8860df947c49be93d28d939369894a37d18c848c37de1c177764f47f94b60add'
PREVIOUS_RESTORED_SNAPSHOT_SHA = '970fa31655376013672473c53d4ad3bf4197c06f5bbc9037c52cbf2dde997b44'
STABLE = p.REQUEST['stableId']
PREVIEW = p.REQUEST['previewId']
CHANGED = ('drmbuildmanager.exe', 'update.json')  # manifest LAST
NAMES = ('drmbuildmanager.exe', 'profile-drmbuildmanager.json', 'profile-drmllmstudio.json', 'update.json')
LIMITS = dict(zip(NAMES, (20_000_000, 1_000_000, 1_000_000, 1_000_000)))
API = f'https://api.github.com/repos/{p.REPO}'
UPLOAD = f'https://uploads.github.com/repos/{p.REPO}/releases/{STABLE}/assets'
BRANCH = 'release/stable-promotion'
ORIGINAL_PUBLISH_REQUEST = {**p.REQUEST, 'publish': True, 'evidence': {**p.REQUEST['evidence'], 'mode': MODE,
                   'preflightRun': PLAN_RUN, 'backupArtifact': BACKUP_ID, 'backupSha256': BACKUP_SHA}}
RESTORE_REQUEST = {**ORIGINAL_PUBLISH_REQUEST, 'evidence': {**ORIGINAL_PUBLISH_REQUEST['evidence'],
                   'restoredRun': PREVIOUS_RESTORE_RUN, 'rollbackArtifact': PREVIOUS_RESTORE_ARTIFACT,
                   'rollbackSha256': PREVIOUS_RESTORE_SHA, 'rollbackLogSha256': PREVIOUS_RESTORE_LOG_SHA,
                   'restoredSnapshotSha256': PREVIOUS_RESTORED_SNAPSHOT_SHA}}
PUBLISH_REQUEST = {**RESTORE_REQUEST, 'evidence': {**RESTORE_REQUEST['evidence'],
                   'restoredRun': RESTORE_RUN, 'rollbackArtifact': RESTORE_ARTIFACT, 'rollbackSha256': RESTORE_SHA,
                   'rollbackLogSha256': RESTORE_LOG_SHA, 'restoredSnapshotSha256': RESTORED_SNAPSHOT_SHA}}
PLAN_JOBS = {
    'preflight': (161641444867, 'success', ('Parse promotion script before any remote release access', 'Run ./tools/release/promote-stable.ps1', 'Run actions/upload-artifact@v4')),
    'verify-backup': (161641753066, 'success', ('Run actions/download-artifact@v4', 'Run ./tests/packaging/verify-update-manifest.ps1 -Destination durable-backup/baseline-channel', 'Isolated rollback regression')),
    'contract': (161641447828, 'skipped', ()),
    'publish': (161641891258, 'skipped', ()),
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def json_read(data):
    return json.loads(data, object_pairs_hook=unique_object)


def validate_request(q):
    require(p.same(q, PUBLISH_REQUEST), 'Exact owner publication request required')


def owner(env):
    require(env.get('GITHUB_REPOSITORY') == p.REPO and env.get('GITHUB_ACTOR') == 'dreamkinRU'
            and env.get('GITHUB_TRIGGERING_ACTOR') == 'dreamkinRU' and env.get('GITHUB_REF') == 'refs/heads/'+BRANCH
            and env.get('GITHUB_EVENT_NAME') == 'push' and env.get('GITHUB_RUN_ATTEMPT') == '1', 'Unauthorized publication context')
    require(re.fullmatch(r'[0-9a-f]{40}', env.get('GITHUB_SHA','')) and re.fullmatch(r'[1-9][0-9]*',env.get('GITHUB_RUN_ID','')), 'Invalid workflow identity')


def verify_plan(api, archive):
    r = api(f'actions/runs/{PLAN_RUN}')
    require(p.same([r.get(k) for k in ('id','head_sha','head_branch','event','path','workflow_id','run_attempt','status','conclusion')],
                   [PLAN_RUN,PLAN_SHA,BRANCH,'push','.github/workflows/stable-promotion.yml',467389486,1,'completed','success']), 'Wrong completed plan')
    for key in ('repository','head_repository'):
        require(r.get(key,{}).get('id') == p.REPO_ID and r[key].get('full_name') == p.REPO, 'Plan repository mismatch')
    for key in ('actor','triggering_actor'):
        require(r.get(key,{}).get('login') == 'dreamkinRU', 'Plan owner mismatch')
    d=api(f'actions/runs/{PLAN_RUN}/jobs?per_page=100')
    jobs={j['name']:j for j in d.get('jobs',[])}
    require(d.get('total_count')==len(d.get('jobs',[]))==len(jobs)==len(PLAN_JOBS) and set(jobs)==set(PLAN_JOBS),'Wrong plan job set')
    for name,(jid,result,steps) in PLAN_JOBS.items():
        j=jobs[name]
        require(p.same([j.get(k) for k in ('id','run_id','head_sha','run_attempt','status','conclusion')],
                       [jid,PLAN_RUN,PLAN_SHA,1,'completed',result]),'Wrong plan job '+name)
        for step in steps:
            matches=[s for s in j.get('steps',[]) if s.get('name')==step]
            require(len(matches)==1 and matches[0].get('conclusion')=='success' and matches[0].get('status')=='completed','Missing plan step '+step)
    d=api(f'actions/runs/{PLAN_RUN}/artifacts?per_page=100')
    arts=d.get('artifacts',[])
    require(d.get('total_count')==len(arts)==1,'Ambiguous plan backup')
    a=arts[0]
    require(p.same([a.get(k) for k in ('id','name','digest','size_in_bytes','expired')],
                   [BACKUP_ID,BACKUP_NAME,'sha256:'+BACKUP_SHA,BACKUP_SIZE,False]),'Wrong durable backup')
    require(p.same(a.get('workflow_run'),{'id':PLAN_RUN,'repository_id':p.REPO_ID,'head_repository_id':p.REPO_ID,'head_branch':BRANCH,'head_sha':PLAN_SHA}),'Backup provenance mismatch')
    return read_backup(archive(BACKUP_ID))


def rows(release):
    assets=release.get('assets',[])
    result={a['name']:a for a in assets}
    require(len(assets)==len(result) and set(result)<=set(NAMES),'Unknown or duplicate asset')
    require(len({a['id'] for a in assets})==len(assets) and all(type(a['id']) is int and a['id']>0 for a in assets),'Invalid asset ID')
    return result


def file_identity(a):
    return {k:a.get(k) for k in ('id','name','size','digest','created_at','updated_at')}


def bytes_match(data,a):
    return a.get('size')==len(data) and a.get('digest')=='sha256:'+digest(data)


def read_backup(payload):
    require(len(payload)==BACKUP_SIZE and digest(payload)==BACKUP_SHA,'Durable ZIP bytes mismatch')
    names={'baseline-channel/'+n for n in NAMES}|{'stable-backup.json'}
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        entries=z.infolist()
        require(len(entries)==len(names) and set(z.namelist())==names,'Durable ZIP file set')
        for e in entries:
            require(0<e.file_size<=(LIMITS[e.filename.split('/')[-1]] if e.filename.startswith('baseline-channel/') else 65536),'Durable ZIP data size')
        meta=json_read(z.read('stable-backup.json'))
        files={n:z.read('baseline-channel/'+n) for n in NAMES}
    require(meta['id']==STABLE and meta['tag_name']=='latest' and meta['name']=='drmBuildManager Stable v0.1.27'
            and meta['draft'] is False and meta['prerelease'] is False,'Backup release identity')
    assets=rows(meta)
    require(set(assets)==set(NAMES) and all(bytes_match(files[n],assets[n]) for n in NAMES),'Backup bytes do not match metadata')
    verify_manifest(files,'0.1.27','e2b09bab9088652eb4bd564cb64941ec91a543ca',p.REQUEST['baselineManifestSha256'])
    return meta,files


def verify_manifest(files,version,source,manifest_sha):
    require(set(files)==set(NAMES) and all(0<len(files[n])<=LIMITS[n] for n in NAMES),'Payload set/size')
    require(digest(files['update.json'])==manifest_sha,'Manifest SHA mismatch')
    m=json_read(files['update.json'])
    require(m.get('schemaVersion')==1 and m.get('version')==version and m.get('sourceSha')==source,'Manifest identity')
    expected={'drmbuildmanager.exe':'drmbuildmanager.exe','profile-drmbuildmanager.json':'profiles/drmbuildmanager/profile.json','profile-drmllmstudio.json':'profiles/drmllmstudio/profile.json'}
    a={r['asset']:r for r in m['files']}
    require(len(m['files'])==len(a)==3 and set(a)==set(expected),'Manifest file set')
    for n,path in expected.items():
        require(a[n]['path']==path and a[n]['bytes']==len(files[n]) and a[n]['sha256']==digest(files[n]),'Manifest payload mismatch '+n)


def candidate_check(candidate,baseline):
    verify_manifest(candidate,'0.1.29',p.SOURCE,p.REQUEST['previewManifestSha256'])
    require(digest(candidate['drmbuildmanager.exe'])==p.EXE,'Candidate EXE mismatch')
    require({n for n in NAMES if baseline[n]!=candidate[n]}==set(CHANGED),'Unexpected changed payload set')


class SecureRedirect(HTTPRedirectHandler):
    def redirect_request(self,req,fp,code,msg,headers,newurl):
        u=urlsplit(newurl)
        require(req.get_method()=='GET' and u.scheme=='https' and u.hostname and not u.username and not u.password,'Unsafe redirect')
        return super().redirect_request(req,fp,code,msg,headers,newurl)


class Remote:
    def __init__(self, token):
        require(bool(token),'Missing token')
        self.token=token

    def _request(self,url,method,body=None,raw=False,limit=20_000_000):
        data=body if isinstance(body,bytes) else json.dumps(body).encode() if body is not None else None
        req=Request(url,data=data,method=method)
        req.add_unredirected_header('Authorization','Bearer '+self.token)
        req.add_header('Accept','application/octet-stream' if raw else 'application/vnd.github+json')
        req.add_header('X-GitHub-Api-Version','2022-11-28')
        req.add_header('User-Agent','drmBuildManager-protected-stable')
        if data is not None:req.add_header('Content-Type','application/octet-stream' if isinstance(body,bytes) else 'application/json')
        with build_opener(SecureRedirect()).open(req,timeout=90) as r:
            require(not raw or r.status==200,'Incomplete asset download')
            length=r.headers.get('Content-Length')
            require(length is None or (length.isdigit() and int(length)<=limit),'Invalid response length')
            data=r.read(limit+1)
            require(len(data)<=limit and (length is None or int(length)==len(data)),'Incomplete/oversized response')
        return data if raw else json_read(data) if data else None

    def get(self,path):
        return p.api(path)

    def artifact(self,aid):
        require(aid in (BACKUP_ID,p.PRODUCER_ARTIFACT,p.DELIVERY_ARTIFACT,RESTORE_ARTIFACT),'Unapproved archive')
        return p.gh_get(f'actions/artifacts/{aid}/zip')

    def job_logs(self,jid):
        require(jid==RESTORE_JOB,'Unapproved job log')
        result=subprocess.run(['gh','api','--allow-escape-sequences','--method','GET',f'repos/{p.REPO}/actions/jobs/{jid}/logs'],
                              stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=90,check=False)
        require(result.returncode==0,'GitHub GET failed: job logs')
        return result.stdout

    def download(self,a):
        require(a['name'] in NAMES and type(a['id']) is int and a['id']>0,'Invalid download')
        return self._request(API+'/releases/assets/'+str(a['id']),'GET',raw=True,limit=LIMITS[a['name']])

    def stable_assets(self):
        r=self.get('releases/tags/latest')
        require(r.get('id')==STABLE and r.get('tag_name')=='latest' and r.get('draft') is False and r.get('prerelease') is False,'Remote Stable identity changed')
        return rows(r)

    def metadata(self,name,body):
        self.stable_assets()
        return self._request(API+'/releases/'+str(STABLE),'PATCH',{'name':name,'body':body,'draft':False,'prerelease':False,'make_latest':'true'})

    def delete(self,a):
        require(a['name'] in CHANGED and type(a['id']) is int and a['id']>0,'Only changed Stable assets may be removed')
        current=self.stable_assets().get(a['name'])
        require(current is not None and file_identity(current)==file_identity(a) and current.get('state')==a.get('state'),'Stable asset CAS before DELETE')
        return self._request(API+'/releases/assets/'+str(a['id']),'DELETE')

    def upload(self,n,data):
        require(n in CHANGED and 0<len(data)<=LIMITS[n],'Only changed Stable assets may be uploaded')
        require(n not in self.stable_assets(),'Stable asset already exists before POST')
        a=self._request(UPLOAD+'?name='+quote(n),'POST',data)
        require(a.get('name')==n and bytes_match(data,a),'Upload digest mismatch')
        return a


def write_files(directory,files):
    directory.mkdir(parents=True,exist_ok=True)
    for n,data in files.items():(directory/n).write_bytes(data)


def download_payload(remote,release):
    rr=rows(release)
    require(set(rr)==set(NAMES),'Incomplete release payload')
    data={n:remote.download(rr[n]) for n in NAMES}
    require(all(bytes_match(data[n],rr[n]) for n in NAMES),'Downloaded asset bytes differ')
    return data


class Transaction:
    def __init__(self,remote,env,old,baseline,preview,candidate,root):
        self.r,self.env,self.old,self.baseline,self.preview,self.candidate=remote,env,old,baseline,preview,candidate
        self.root=Path(root)
        self.journal=self.root/'transaction.json'
        self.marker=f'protected-stable-run:{env["GITHUB_RUN_ID"]}:{env["GITHUB_RUN_ATTEMPT"]};plan:{PLAN_RUN};source:{p.SOURCE}'
        self.pending=(old['name'],old['body']+'\n\nPending Stable promotion: '+self.marker)
        self.final=('drmBuildManager Stable v0.1.29',f'Accepted source: {p.SOURCE}. Zero rebuild. CI: {p.PRODUCER}, {p.MAIN_FAST}, {p.DELIVERY_RUN}. Verified plan: {PLAN_RUN}. '+self.marker)
        if candidate is not None:
            candidate_check(candidate,baseline)
            self.new_identity={n:{'size':len(b),'digest':'sha256:'+digest(b)} for n,b in candidate.items()}
        else:
            # Remote recovery only: exact accepted payload fingerprints are enough to
            # identify our interrupted assets; never download/overwrite a newer Preview.
            self.new_identity={n:{'size':len(b),'digest':'sha256:'+digest(b)} for n,b in baseline.items()}
            self.new_identity['drmbuildmanager.exe']={'size':8987136,'digest':'sha256:'+p.EXE}
            self.new_identity['update.json']={'size':773,'digest':'sha256:'+p.REQUEST['previewManifestSha256']}

    def cas(self):
        p.main_cas(self.r.get)
        require(self.r.get('git/ref/heads/'+BRANCH)['object']['sha']==self.env['GITHUB_SHA'],'Release branch moved')
        require(p.snapshot_identity(self.r.get('releases/tags/preview'))==self.preview,'Preview moved')

    def current(self):
        r=self.r.get('releases/tags/latest')
        for k in ('id','tag_name','draft','prerelease','target_commitish','created_at','published_at'):
            require(p.same(r.get(k),self.old.get(k)),'Stable identity changed: '+k)
        require(self.r.get('releases/latest')['id']==STABLE,'Latest release identity changed')
        return r

    def state(self):
        r=self.current(); meta=(r['name'],r['body']); a=rows(r); prior=rows(self.old)
        require(meta in ((self.old['name'],self.old['body']),self.pending,self.final),'Foreign Stable transaction')
        for n in set(NAMES)-set(CHANGED):
            require(n in a and file_identity(a[n])==file_identity(prior[n]),'Unchanged profile drift: '+n)
        for n in CHANGED:
            if n not in a:continue
            v=a[n]
            starter=(v.get('state')=='starter' and v.get('size')==0 and not v.get('digest'))
            require(starter or bytes_match(self.baseline[n],v) or all(v.get(k)==x for k,x in self.new_identity[n].items()),'Foreign Stable asset: '+n)
        if meta==(self.old['name'],self.old['body']):
            require(set(a)==set(NAMES) and all(bytes_match(self.baseline[n],a[n]) for n in NAMES),'Old metadata without old payload')
            return 'old',a
        return ('pending' if meta==self.pending else 'final'),a

    def replace(self,n,data,rollback=False):
        if not rollback:self.cas()
        state,a=self.state();require(state in ('pending','final') if rollback else state=='pending','Missing transaction marker')
        if n in a and bytes_match(data,a[n]):return
        if n in a:
            self.r.delete(a[n])
        if not rollback:self.cas()
        state,a=self.state();require(state in ('pending','final') if rollback else state=='pending','Marker lost after delete')
        require(n not in a,'Asset appeared during replacement')
        self.r.upload(n,data)
        state,a=self.state();require(n in a and bytes_match(data,a[n]),'Replacement readback mismatch')

    def exact_bytes(self,expected):
        actual=download_payload(self.r,self.current())
        require(actual==expected,'Public byte set mismatch')
        return actual

    def rollback(self):
        state,_=self.state()
        if state!='old':
            for n in CHANGED:self.replace(n,self.baseline[n],rollback=True)
            self.exact_bytes(self.baseline)
            state,_=self.state();require(state in ('pending','final'),'Marker lost before restore')
            self.r.metadata(self.old['name'],self.old['body'])
        self.exact_bytes(self.baseline)
        require(self.state()[0]=='old','Rollback metadata mismatch')
        (self.root/'publication.json').unlink(missing_ok=True)
        (self.root/'rollback.json').write_text(json.dumps({'pass':True,'planRun':PLAN_RUN,'backupArtifact':BACKUP_ID,'transaction':self.marker,'sha256':{n:digest(b) for n,b in self.baseline.items()}}))
        self.journal.unlink(missing_ok=True)

    def publish(self,e2e):
        require(self.candidate is not None,'Recovery-only transaction cannot publish')
        self.cas();require(p.snapshot_identity(self.current())==self.old,'Baseline CAS mismatch')
        self.exact_bytes(self.baseline)
        self.root.mkdir(parents=True,exist_ok=True)
        write_files(self.root/'baseline',self.baseline);write_files(self.root/'candidate',self.candidate)
        self.journal.write_text(json.dumps({'old':self.old,'preview':self.preview,'marker':self.marker,'head':self.env['GITHUB_SHA']}))
        try:
            self.cas();require(p.snapshot_identity(self.current())==self.old,'Baseline CAS before mutation')
            self.r.metadata(*self.pending)
            require(self.state()[0]=='pending','Pending marker not installed')
            for n in CHANGED:self.replace(n,self.candidate[n])
            self.cas();self.exact_bytes(self.candidate)
            self.cas();state,a=self.state()
            require(state=='pending' and set(a)==set(NAMES) and all(bytes_match(self.candidate[n],a[n]) for n in NAMES),'Payload or pending marker changed before commit')
            self.r.metadata(*self.final)
            require(self.state()[0]=='final','Publication metadata mismatch')
            self.exact_bytes(self.candidate)
            e2e()
            self.cas();require(self.state()[0]=='final','Publication marker lost after acceptance')
            self.exact_bytes(self.candidate)
            (self.root/'publication.json').write_text(json.dumps({'pass':True,'sourceSha':p.SOURCE,'planRun':PLAN_RUN,'backupArtifact':BACKUP_ID,'transaction':self.marker,'builderCompilations':0,'studioCompilations':0,'sha256':{n:digest(b) for n,b in self.candidate.items()}}))
            self.journal.unlink()
        except BaseException:
            # Never restore unrelated changes: state() requires our marker and known bytes.
            self.rollback()
            raise


def load_transaction(remote,env,root):
    j=json_read((root/'transaction.json').read_bytes())
    old,baseline=verify_plan(remote.get,remote.artifact)
    old=verify_restored_baseline(remote.get,remote.artifact,remote.job_logs,old,baseline,check_live=False)
    candidate={n:(root/'candidate'/n).read_bytes() for n in NAMES}
    t=Transaction(remote,env,old,baseline,j['preview'],candidate,root)
    require(j['head']==env['GITHUB_SHA'] and j['marker']==t.marker and j['old']==old,'Recovery journal identity mismatch')
    return t


def recovery_request(q):
    failed=q.get('evidence',{}).get('failedRun')
    require(type(failed) is int and failed>0 and failed not in (PLAN_RUN,FIRST_RESTORE_RUN,PREVIOUS_RESTORE_RUN,RESTORE_RUN),'Explicit new failed publication run required')
    expected={**PUBLISH_REQUEST,'publish':False,'evidence':{**PUBLISH_REQUEST['evidence'],'mode':RECOVERY_MODE,'failedRun':failed}}
    require(p.same(q,expected),'Exact owner recovery request required')
    return failed


def verify_failed_run(api,run_id):
    run=api(f'actions/runs/{run_id}')
    sha=run.get('head_sha','')
    require(re.fullmatch(r'[0-9a-f]{40}',sha) and p.same([run.get(k) for k in ('id','head_branch','event','path','workflow_id','run_attempt','status')],
                   [run_id,BRANCH,'push','.github/workflows/stable-promotion.yml',467389486,1,'completed'])
            and run.get('conclusion') in ('failure','cancelled','timed_out'),'Not an interrupted publication')
    for key in ('repository','head_repository'):
        require(run.get(key,{}).get('id')==p.REPO_ID and run[key].get('full_name')==p.REPO,'Failed run repository mismatch')
    for key in ('actor','triggering_actor'):
        require(run.get(key,{}).get('login')=='dreamkinRU','Failed run owner mismatch')
    req=api(f'contents/release/stable-request.json?ref={sha}')
    require(req.get('encoding')=='base64' and 0<req.get('size',0)<=65536,'Missing failed publication request')
    request=json_read(base64.b64decode(req['content']))
    if run_id==RESTORE_RUN:
        require(sha==RESTORE_HEAD and p.same(request,RESTORE_REQUEST),'Wrong original publication request')
    else:
        validate_request(request)
    d=api(f'actions/runs/{run_id}/jobs?per_page=100')
    jobs=d.get('jobs',[]);matches=[j for j in jobs if j.get('name')=='protected-publish']
    require(d.get('total_count')==len(jobs) and len(matches)==1,'Ambiguous failed publication job')
    j=matches[0]
    require(j.get('run_id')==run_id and j.get('run_attempt')==1 and j.get('head_sha')==sha and j.get('conclusion') in ('failure','cancelled','timed_out'),'Wrong failed publication job')
    steps=[s for s in j.get('steps',[]) if s.get('name')=='Publish exact accepted Stable bytes and verify real update']
    require(len(steps)==1 and steps[0].get('conclusion') in ('failure','cancelled','timed_out'),'Publication step did not fail; recovery not permitted')
    return sha


def snapshot_sha(snapshot):
    return digest(json.dumps(snapshot,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode())


def read_restored_snapshot():
    return json_read(Path(__file__).with_name('stable-restored-baseline.json').read_bytes())


def verify_restored_baseline(api,archive,logs,old,baseline,*,check_live):
    """Treat only the proven rollback as a rebind, not as evidence of a new build.

    Original durable backup remains the source of restore bytes. The two asset
    identities were recreated by the rollback; the next CAS uses the exact
    live restored fingerprint pinned in this commit and request.
    """
    require(verify_failed_run(api,RESTORE_RUN)==RESTORE_HEAD,'Wrong rollback producer')
    jobs=api(f'actions/runs/{RESTORE_RUN}/jobs?per_page=100')
    found=[j for j in jobs.get('jobs',[]) if j.get('name')=='protected-publish']
    require(jobs.get('total_count')==len(jobs.get('jobs',[])) and len(found)==1 and found[0].get('id')==RESTORE_JOB,'Rollback job identity mismatch')
    for name in ('Restore interrupted transaction if runner remains available','Run actions/upload-artifact@v4'):
        steps=[s for s in found[0].get('steps',[]) if s.get('name')==name]
        require(len(steps)==1 and steps[0].get('status')=='completed' and steps[0].get('conclusion')=='success','Missing rollback step '+name)
    listing=api(f'actions/runs/{RESTORE_RUN}/artifacts?per_page=100')
    arts=listing.get('artifacts',[])
    require(listing.get('total_count')==len(arts)==1,'Ambiguous rollback artifact')
    a=arts[0]
    require(p.same([a.get(k) for k in ('id','name','digest','size_in_bytes','expired')],
                   [RESTORE_ARTIFACT,RESTORE_NAME,'sha256:'+RESTORE_SHA,RESTORE_SIZE,False]),'Wrong rollback artifact')
    require(p.same(a.get('workflow_run'),{'id':RESTORE_RUN,'repository_id':p.REPO_ID,'head_repository_id':p.REPO_ID,'head_branch':BRANCH,'head_sha':RESTORE_HEAD}),'Rollback artifact provenance mismatch')
    payload=archive(RESTORE_ARTIFACT)
    require(len(payload)==RESTORE_SIZE and digest(payload)==RESTORE_SHA,'Rollback ZIP bytes mismatch')
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        entries=z.infolist()
        require(len(entries)==len(RESTORE_ARTIFACT_FILES) and set(z.namelist())==RESTORE_ARTIFACT_FILES and all(0<e.file_size<=65536 for e in entries),'Incomplete or unresolved rollback evidence')
        rollback=json_read(z.read('rollback.json'));e=json_read(z.read('stable-update-evidence.json'))
    marker=f'protected-stable-run:{RESTORE_RUN}:1;plan:{PLAN_RUN};source:{p.SOURCE}'
    require(rollback.get('pass') is True and p.same([rollback.get(k) for k in ('planRun','backupArtifact','transaction','sha256')],
            [PLAN_RUN,BACKUP_ID,marker,{n:digest(b) for n,b in baseline.items()}]),'Rollback proof mismatch')
    require(e.get('pass') is False and p.same([e.get(k) for k in ('mode','sourceSha','from','to')],
            ['actual-button',p.SOURCE,'0.1.27','0.1.29'])
            and all(signature in e.get('error','') for signature in RESTORE_ERROR_SIGNATURES),'Unexpected failed acceptance evidence')
    log=logs(RESTORE_JOB)
    require(len(log)==RESTORE_LOG_SIZE and digest(log)==RESTORE_LOG_SHA,'Rollback log bytes mismatch')
    text=log.decode('utf-8-sig')
    require(all(signature in text for signature in RESTORE_LOG_SIGNATURES),'Unexpected rollback failure log')
    restored=read_restored_snapshot()
    require(snapshot_sha(restored)==RESTORED_SNAPSHOT_SHA,'Restored fingerprint pin mismatch')
    require({k:v for k,v in restored.items() if k not in ('assets','updated_at')}=={k:v for k,v in old.items() if k not in ('assets','updated_at')},'Restored release metadata differs')
    previous=rows(old);current=rows(restored)
    require(set(previous)==set(current)==set(NAMES),'Restored asset set mismatch')
    for n in NAMES:
        require(bytes_match(baseline[n],previous[n]) and bytes_match(baseline[n],current[n]),'Restored asset bytes mismatch '+n)
        if n not in CHANGED:
            require(file_identity(previous[n])==file_identity(current[n]),'Unchanged profile identity differs '+n)
        else:
            require(previous[n]['id']!=current[n]['id'],'Expected recreated asset identity '+n)
    if check_live:
        require(p.snapshot_identity(api('releases/tags/latest'))==restored,'Restored Stable CAS mismatch')
    return restored


def recover_remote(r,env,q,root):
    failed=recovery_request(q)
    sha=verify_failed_run(r.get,failed)
    require(r.get('git/ref/heads/'+BRANCH)['object']['sha']==env['GITHUB_SHA'],'Recovery branch moved')
    old,baseline=verify_plan(r.get,r.artifact)
    old=verify_restored_baseline(r.get,r.artifact,r.job_logs,old,baseline,check_live=False)
    # Recovery uses the signed-off candidate fingerprints only to identify the
    # failed Stable transaction; neither reads nor writes the public Preview.
    failed_env={**env,'GITHUB_RUN_ID':str(failed),'GITHUB_RUN_ATTEMPT':'1','GITHUB_SHA':sha}
    root.mkdir(parents=True,exist_ok=True)
    Transaction(r,failed_env,old,baseline,{},None,root).rollback()


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('operation',choices=('publish','recover-local','recover-remote'))
    ap.add_argument('--request',type=Path,required=True)
    ap.add_argument('--source',type=Path,required=True)
    ap.add_argument('--root',type=Path,required=True)
    args=ap.parse_args();env=os.environ
    owner(env);q=json_read(args.request.read_bytes())
    r=Remote(env.get('GH_TOKEN'))
    if args.operation=='recover-remote':
        recover_remote(r,env,q,args.root)
        return
    validate_request(q)
    if args.operation=='recover-local':
        if (args.root/'transaction.json').exists():load_transaction(r,env,args.root).rollback()
        return
    require(not (args.root/'transaction.json').exists(),'Unresolved transaction')
    confirmation.check_contract()
    old,baseline=verify_plan(r.get,r.artifact)
    old=verify_restored_baseline(r.get,r.artifact,r.job_logs,old,baseline,check_live=True)
    prev=r.get('releases/tags/preview');candidate=download_payload(r,prev)
    candidate_check(candidate,baseline)
    require(subprocess.check_output(['git','-C',str(args.source),'rev-parse','HEAD'],text=True).strip()==p.SOURCE,'Wrong acceptance source')
    args.root.mkdir(parents=True,exist_ok=True)
    write_files(args.root/'baseline',baseline);write_files(args.root/'candidate',candidate)
    # Revalidate historical producer and live channel bytes without launching a CI or compilation.
    p.verify(r.get,r.artifact,p.REQUEST,args.root/'candidate',args.root/'baseline')
    e2e_script,confirm_env=confirmation.prepare(args.source,args.root)
    t=Transaction(r,env,old,baseline,p.snapshot_identity(prev),candidate,args.root)
    def e2e():
        dest=args.root/'stable-update-evidence.json'
        subprocess.run(['node',str(e2e_script),str(args.root/'baseline'),str(args.root/'candidate'),str(dest)],
                       env={**env,**confirm_env},check=True,timeout=900)
        confirmation.verify_receipt(args.root/'stable-confirmation.json')
        e=json_read(dest.read_bytes())
        require(e.get('pass') is True and e.get('sourceSha')==p.SOURCE and e.get('from')=='0.1.27' and e.get('to')=='0.1.29' and e.get('mode')=='actual-button' and e.get('platform')=='win32' and e.get('changed')==['drmbuildmanager.exe'],'Stable real update evidence mismatch')
        for k in ('realButton','publicStable','allSha256','restartHealthAck','unchangedMtime','settingsPreserved','projectsPreserved','logsPreserved','noFurtherUpdate'):
            require(e.get(k) is True,'Missing network acceptance '+k)
    t.publish(e2e)


if __name__=='__main__':main()
