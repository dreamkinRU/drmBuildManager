"""Offline regression fixtures for the new Protected Preview receipt contract."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

from protected_preview_receipt_v1 import PATHS, sha, verify

def pack(path, entries):
    with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_DEFLATED) as z:
        for name, value in entries.items():
            z.writestr(name, value if isinstance(value, bytes) else json.dumps(value))
    return sha(path.read_bytes())

def payload(v, exe, source):
    files = {name: (exe if name.endswith('.exe') else name.encode()) for name in PATHS}
    files['update.json'] = json.dumps({'schemaVersion': 1, 'sourceSha': source, 'version': v,
        'files': [{'asset': n, 'path': PATHS[n], 'bytes': len(b), 'sha256': sha(b)}
                  for n, b in files.items()]}).encode()
    return files

def hashes(files):
    return {n: sha(b) for n,b in files.items()}

class ReceiptTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        root = Path(self.temp.name)
        self.receipt, self.backup = root/'receipt.zip', root/'backup.zip'
        source = 'a'*40
        candidate, stable, previous = (payload('1.2.3', b'new', source),
            payload('1.2.0', b'stable', 'b'*40), payload('1.2.2', b'previous', 'c'*40))
        c,s,p = map(hashes, (candidate,stable,previous))
        info = {'sourceSha':source, 'version':'1.2.3', 'fastRun':1, 'mainFastRun':2, 'artifactId':3,
                'exeSha':c['drmbuildmanager.exe'], 'previousManifest':p['update.json']}
        def channel(i, tag, v):
            return {'id':i,'tag_name':tag,'name':f'drmBuildManager {"Preview" if tag == "preview" else "Stable"} v{v}',
                    'draft':False,'prerelease':tag=='preview'}
        def assets(h):
            return {n:{'id':i+1,'sha256':v} for i,(n,v) in enumerate(h.items())}
        state = {'schema':1,'producerRun':4,'producerAttempt':1,'operation':'publish','candidate':info,
                 'dispatchSha':source,'candidateHashes':c,'stableAssets':assets(s),'previewAssets':assets(p),
                 'preview':channel(10,'preview','1.2.2'),'stable':channel(11,'latest','1.2.0')}
        self.bundle = {'state.json':state} | {f'{d}/{n}':v for d,files in [('candidate',candidate),('stable',stable),('previous',previous)] for n,v in files.items()}
        backup_hash = pack(self.backup,self.bundle)
        common = dict(pass_=True, sourceSha=source, **{'from':'1.2.0','to':'1.2.3'}, platform='win32',
                      changed=['drmbuildmanager.exe'], publicPreview=True, allSha256=True,
                      restartHealthAck=True, unchangedMtime=True, settingsPreserved=True,
                      projectsPreserved=True, logsPreserved=True)
        common['pass'] = common.pop('pass_')
        self.docs = {
            'release-gate.json': {'pass':True,'candidate':info,'sha256':c,'stableSha256':s,
                                  'backupArtifactId':5,'backupArtifactDigest':backup_hash,
                                  'builderCompilations':0,'studioCompilations':0},
            'rollback-probe.json': {'pass':True,'draftReleaseId':99,'sha256':p},
            'preview-helper-evidence.json': common | {'mode':'published-payload-real-helper','realButton':False},
            'preview-update-evidence.json': common | {'mode':'stable-current-discovers-preview','realButton':True,
               'stableDiscovery':True,'explicitPreviewConsent':True,'explicitPreviewCancellation':True,
               'stableFallback':True,'noFurtherUpdate':True,
               'consentEvidence':{'attempted':True,'expectedVersion':'1.2.3','exactText':True,
                                 'controlledDom':True,'ownedWindow':True,'cancelCount':1}}}
        self.q = copy.deepcopy({'candidate':info,'baselineVersion':'1.2.0','deliveryRun':4,'deliveryAttempt':1,
            'deliveryArchiveSha256':pack(self.receipt,self.docs),'backupArtifactId':5,'backupArchiveSha256':backup_hash,
            'previewId':10,'stableId':11,'candidateHashes':c,'stableHashes':s,'previousHashes':p})
    def repack_receipt(self):
        self.q['deliveryArchiveSha256'] = pack(self.receipt,self.docs)
    def repack_backup(self):
        self.q['backupArchiveSha256'] = pack(self.backup,self.bundle)
        self.docs['release-gate.json']['backupArtifactDigest'] = self.q['backupArchiveSha256']
        self.repack_receipt()
    def check(self):
        return verify(self.receipt,self.backup,self.q)
    def test_correct_new_schema_read_only(self):
        r=self.check()
        self.assertTrue(r['pass'])
        self.assertFalse(r['publicationAllowed'])
        self.assertEqual(r['version'],'1.2.3')
    def test_archive_digest(self):
        self.q['deliveryArchiveSha256']='0'*64
        with self.assertRaisesRegex(ValueError,'Archive SHA-256'):
            self.check()
    def test_zero_bool_not_integer(self):
        self.docs['release-gate.json']['builderCompilations']=False
        self.repack_receipt()
        with self.assertRaisesRegex(ValueError,'Zero rebuild'):
            self.check()
    def test_rollback_wrong_restored_bytes(self):
        self.docs['rollback-probe.json']['sha256']=self.q['stableHashes']
        self.repack_receipt()
        with self.assertRaisesRegex(ValueError,'rollback'):
            self.check()
    def test_invalid_consent(self):
        self.docs['preview-update-evidence.json']['consentEvidence']['ownedWindow']=False
        self.repack_receipt()
        with self.assertRaisesRegex(ValueError,'consent'):
            self.check()
    def test_bundle_byte_tamper_despite_fresh_archive_digest(self):
        self.bundle['candidate/drmbuildmanager.exe']=b'tampered'
        self.repack_backup()
        with self.assertRaisesRegex(ValueError,'payload SHA-256'):
            self.check()
    def test_bundle_run_provenance(self):
        self.bundle['state.json']['producerRun']=1234
        self.repack_backup()
        with self.assertRaisesRegex(ValueError,'provenance'):
            self.check()
    def test_wrong_live_hash(self):
        self.q['candidateHashes']['profile-drmllmstudio.json']='0'*64
        with self.assertRaisesRegex(ValueError,'Backup candidate'):
            self.check()
    def test_no_downgrade(self):
        self.q['baselineVersion']='2.0.0'
        with self.assertRaisesRegex(ValueError,'Non-increasing'):
            self.check()
    def test_missing_evidence(self):
        del self.docs['preview-helper-evidence.json']
        self.repack_receipt()
        with self.assertRaisesRegex(ValueError,'Unexpected'):
            self.check()
    def test_no_duplicate_receipt(self):
        with zipfile.ZipFile(self.receipt,'a') as z:
            z.writestr('release-gate.json','{}')
        self.q['deliveryArchiveSha256']=sha(self.receipt.read_bytes())
        with self.assertRaisesRegex(ValueError,'duplicate'):
            self.check()

if __name__ == '__main__':
    unittest.main()
