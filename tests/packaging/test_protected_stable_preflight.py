"""Изолированные проверки provenance и CAS; без сети и сборки."""
import copy
import hashlib
import tempfile
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'tools/release'))
import protected_stable_preflight as p


class ProvenanceTests(unittest.TestCase):
    def setUp(self):
        self.data = {'git/ref/heads/main': {'object': {'sha': p.MAIN}}}
        repo = {'id': p.REPO_ID, 'full_name': p.REPO}
        owner = {'login': 'dreamkinRU'}
        common = {'status': 'completed', 'conclusion': 'success', 'run_attempt': 1}
        for n, (sha, branch, event, path, workflow_id, job_id, job_name, steps) in p.RUNS.items():
            self.data[f'actions/runs/{n}'] = dict(common, id=n, head_sha=sha, head_branch=branch,
                  event=event, path=path, workflow_id=workflow_id, repository=repo, head_repository=repo,
                  actor=owner, triggering_actor=owner)
            self.data[f'actions/runs/{n}/jobs?per_page=100'] = {'total_count': 1, 'jobs': [dict(common,
                  id=job_id, run_id=n, head_sha=sha, name=job_name,
                  steps=[dict(name=s, status='completed', conclusion='success') for s in steps])]}
        for n, (run, name, digest, size) in p.ARTIFACTS.items():
            sha, branch = p.RUNS[run][:2]
            self.data[f'actions/runs/{run}/artifacts?per_page=100'] = {'total_count': 1, 'artifacts': [dict(
                  id=n, name=name, digest='sha256:'+digest, size_in_bytes=size, expired=False,
                  workflow_run=dict(id=run, repository_id=p.REPO_ID, head_repository_id=p.REPO_ID,
                                    head_branch=branch, head_sha=sha))]}
        source = {'src/main.rs': ('100644', 'blob', 'a'*40)}
        for delta in p.DELTAS.values():
            for k, (old, _) in delta.items():
                if old is not None:
                    source[k] = old
        trees = {p.SOURCE: source}
        for head, count in ((p.MAIN, 3), (p.DELIVERY, 1)):
            self.data[f'compare/{p.SOURCE}...{head}'] = dict(status='ahead', behind_by=0,
                ahead_by=count, total_commits=count, merge_base_commit={'sha': p.SOURCE}, base_commit={'sha': p.SOURCE})
            trees[head] = {**source, **{k: new for k, (_, new) in p.DELTAS[head].items()}}
        for sha, entries in trees.items():
            tree_sha = p.TREES[sha]
            self.data[f'git/commits/{sha}'] = dict(sha=sha, tree={'sha': tree_sha})
            self.data[f'git/trees/{tree_sha}?recursive=1'] = dict(sha=tree_sha, truncated=False,
                tree=[dict(path=k, mode=m, type=t, sha=s) for k,(m,t,s) in entries.items()])

    def api(self, path):
        return copy.deepcopy(self.data[path])

    def test_exact_pins(self):
        p.validate_request(p.REQUEST)
        p.main_cas(self.api)
        p.check_ancestry(self.api)
        for n in p.RUNS:
            p.check_run(self.api, n)
        for n in p.ARTIFACTS:
            p.check_artifact(self.api, n)

    def test_request_publish_or_tamper(self):
        for field, value in [('publish', True), ('publish', 0), ('mainSha','e'*40),
                            ('previewId', 1), ('baselineVersion','0.1.25'), ('runs',[1,2,3]),
                            ('evidence', {**p.REQUEST['evidence'], 'mode':'anything'})]:
            with self.subTest(field=field), self.assertRaises(ValueError):
                p.validate_request({**p.REQUEST, field:value})

    def test_main_moved(self):
        self.data['git/ref/heads/main']['object']['sha'] = '0'*40
        with self.assertRaisesRegex(ValueError, 'Main moved'):
            p.main_cas(self.api)

    def test_ancestry_diverged(self):
        self.data[f'compare/{p.SOURCE}...{p.MAIN}']['behind_by'] = 1
        with self.assertRaisesRegex(ValueError, 'ancestor'):
            p.check_ancestry(self.api)

    def test_truncated_or_duplicate_tree(self):
        key=f'git/trees/{p.TREES[p.MAIN]}?recursive=1'
        self.data[key]['truncated'] = True
        with self.assertRaisesRegex(ValueError, 'Incomplete'):
            p.check_ancestry(self.api)
        self.data[key]['truncated'] = False
        self.data[key]['tree'].append(copy.deepcopy(self.data[key]['tree'][0]))
        with self.assertRaisesRegex(ValueError, 'Duplicate'):
            p.check_ancestry(self.api)

    def test_every_unexpected_path_or_blob_rejected(self):
        for sha in (p.MAIN, p.DELIVERY):
            key=f'git/trees/{p.TREES[sha]}?recursive=1'
            original=copy.deepcopy(self.data[key])
            for path in ('src/main.rs', *p.DELTAS[sha]):
                self.data[key]=copy.deepcopy(original)
                next(e for e in self.data[key]['tree'] if e['path']==path)['sha']='e'*40
                with self.subTest(sha=sha,path=path), self.assertRaisesRegex(ValueError,'Unexpected'):
                    p.check_ancestry(self.api)
            self.data[key]=copy.deepcopy(original)
            self.data[key]['tree'].append(dict(path='tools/release/unreviewed.py',mode='100644',type='blob',sha='f'*40))
            with self.assertRaisesRegex(ValueError,'Unexpected'):
                p.check_ancestry(self.api)
            self.data[key]=original

    def test_bad_run_metadata(self):
        key=f'actions/runs/{p.DELIVERY_RUN}'
        original=copy.deepcopy(self.data[key])
        for field,value in [('event','workflow_dispatch'),('head_sha',p.MAIN),('run_attempt',2),
                            ('actor',{'login':'another'}),('conclusion','failure'),('repository',{}),
                            ('path','.github/workflows/protected-preview.yml')]:
            self.data[key]={**copy.deepcopy(original),field:value}
            with self.subTest(field=field), self.assertRaises(ValueError):
                p.check_run(self.api,p.DELIVERY_RUN)
        self.data[key]=original

    def test_missing_failed_or_ambiguous_job_step(self):
        key=f'actions/runs/{p.DELIVERY_RUN}/jobs?per_page=100'
        original=copy.deepcopy(self.data[key])
        for action in ('missing','failed','duplicate'):
            self.data[key]=copy.deepcopy(original)
            steps=self.data[key]['jobs'][0]['steps']
            if action=='missing': steps.pop()
            elif action=='failed': steps[0]['conclusion']='failure'
            else: steps.append(copy.deepcopy(steps[0]))
            with self.subTest(action=action), self.assertRaisesRegex(ValueError,'Required step'):
                p.check_run(self.api,p.DELIVERY_RUN)

    def test_artifact_rejected(self):
        key=f'actions/runs/{p.DELIVERY_RUN}/artifacts?per_page=100'
        original=copy.deepcopy(self.data[key])
        for field,value in [('expired',True),('digest','sha256:'+'0'*64),('id',18038170635),
                            ('workflow_run',{}),('name','preflight'),('size_in_bytes',1)]:
            self.data[key]=copy.deepcopy(original)
            self.data[key]['artifacts'][0][field]=value
            with self.subTest(field=field), self.assertRaises(ValueError):
                p.check_artifact(self.api,p.DELIVERY_ARTIFACT)
        self.data[key]=copy.deepcopy(original)
        self.data[key]['artifacts'].append(copy.deepcopy(self.data[key]['artifacts'][0]))
        self.data[key]['total_count']=2
        with self.assertRaisesRegex(ValueError,'Ambiguous'):
            p.check_artifact(self.api,p.DELIVERY_ARTIFACT)

    def test_cas_after_checks_and_ignore_download_counter(self):
        preview={'id':1,'assets':[{'id':2,'name':'file','download_count':0}]}
        stable={'id':3,'assets':[]}
        self.assertEqual(p.snapshot_identity(preview),p.snapshot_identity({**preview,'assets':[{'id':2,'name':'file','download_count':1}]}))
        for mutation in ('preview','stable','main'):
            def api(path):
                if path=='releases/tags/preview': return {**preview,'name':'changed'} if mutation=='preview' else preview
                if path=='releases/tags/latest': return {**stable,'name':'changed'} if mutation=='stable' else stable
                return self.api(path)
            calls=[p.MAIN]
            def cas(_):
                if calls: calls.pop()
                elif mutation=='main': raise ValueError('Main moved')
            with self.subTest(mutation=mutation), patch.object(p,'main_cas',side_effect=cas), \
                    patch.object(p,'channel',side_effect=[(p.snapshot_identity(preview),{}),(p.snapshot_identity(stable),{})]), \
                    patch.object(p,'check_ancestry'),patch.object(p,'check_run'),patch.object(p,'check_artifact'), \
                    patch.object(p,'verify_producer'),patch.object(p,'validate_receipt',return_value={}):
                with self.assertRaisesRegex(ValueError,'CAS|Main moved'):
                    p.verify(api,lambda _: b'x'*p.ARTIFACTS[p.DELIVERY_ARTIFACT][3],p.REQUEST,Path('.'),Path('.'))

    def test_channel_bytes_identity_and_set(self):
        with tempfile.TemporaryDirectory() as td:
            directory=Path(td)
            for f in p.FILES:
                (directory/f).write_bytes(f.encode())
            assets=[{'id':i,'name':f,'size':len(f.encode()),'digest':'sha256:'+hashlib.sha256(f.encode()).hexdigest()} for i,f in enumerate(sorted(p.FILES),1)]
            release={'id':p.REQUEST['stableId'],'tag_name':'latest','name':'drmBuildManager Stable v0.1.27',
                     'draft':False,'prerelease':False,'assets':assets}
            q={**p.REQUEST,'baselineManifestSha256':hashlib.sha256(b'update.json').hexdigest()}
            snapshot, hashes=p.channel(lambda _:release,'latest',directory,q)
            self.assertEqual(hashes['update.json'],q['baselineManifestSha256'])
            for bad in ({**release,'id':1},{**release,'draft':True},{**release,'assets':assets+assets[:1]}):
                with self.assertRaises(ValueError):
                    p.channel(lambda _:bad,'latest',directory,q)
            (directory/'update.json').write_bytes(b'x'*len('update.json'))
            with self.assertRaisesRegex(ValueError,'SHA-256'):
                p.channel(lambda _:release,'latest',directory,q)
            (directory/'update.json').write_bytes(b'wrong size')
            with self.assertRaisesRegex(ValueError,'size'):
                p.channel(lambda _:release,'latest',directory,q)

    def test_producer_wrong_bytes(self):
        with self.assertRaisesRegex(ValueError,'Producer ZIP mismatch'):
            p.verify_producer(b'invalid')

    def test_gh_is_get_only(self):
        with patch.object(p.subprocess,'run') as call:
            call.return_value.returncode=0;call.return_value.stdout=b'hello'
            self.assertEqual(p.archive(p.DELIVERY_ARTIFACT),b'hello')
            self.assertEqual(call.call_args.args[0][:4],['gh','api','--method','GET'])
        with self.assertRaisesRegex(ValueError,'Unapproved'):
            p.archive(18038170635)


if __name__ == '__main__':
    unittest.main()
