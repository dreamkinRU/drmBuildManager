"""Изолированные регрессии формата доказательств, без сети и сборки."""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import zipfile
import warnings

# Путь относительно дерева репозитория.
module_path = Path(__file__).resolve().parents[2] / 'tools/release/protected_delivery_receipt.py'
spec = importlib.util.spec_from_file_location('protected_delivery_receipt', module_path)
receipt = importlib.util.module_from_spec(spec)
spec.loader.exec_module(receipt)


class ProtectedReceiptTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name) / 'receipt.zip'
        self.candidate = {f: 'a'*64 for f in receipt.FILES}
        self.stable = {**self.candidate, 'drmbuildmanager.exe': 'b'*64, 'update.json': 'c'*64}
        self.source = 'd'*40
        self.kw = dict(source_sha=self.source, baseline='0.1.1', version='0.1.2',
                       producer_run=123, producer_artifact=456, main_fast=789,
                       candidate_hashes=self.candidate, stable_hashes=self.stable)
        network = dict(pass_=True, sourceSha=self.source, **{'from': '0.1.1', 'to': '0.1.2'},
                       platform='win32', mode='stable-current-discovers-preview',
                       publicPreview=True, allSha256=True, restartHealthAck=True,
                       unchangedMtime=True, settingsPreserved=True, projectsPreserved=True,
                       logsPreserved=True, changed=['drmbuildmanager.exe'], realButton=True,
                       stableDiscovery=True, explicitPreviewConsent=True, explicitPreviewCancellation=True,
                       stableFallback=True, noFurtherUpdate=True,
                       consentEvidence=dict(attempted=True, expectedVersion='0.1.2', exactText=True,
                                            ownedWindow=True, controlledDom=True, cancelCount=1))
        network['pass'] = network.pop('pass_')
        helper = {**network, 'mode': 'published-payload-real-helper', 'realButton': False}
        self.docs = {
            'release-gate.json': {'pass': True, 'sourceSha': self.source, 'producerRun': 123,
                                  'producerArtifact': 456, 'mainFast': 789, 'builderCompilations': 0,
                                  'studioCompilations': 0, 'rollbackProbe': 'PASS',
                                  'sha256': self.candidate, 'stableSha256': self.stable},
            'preview-update-evidence.json': network,
            'preview-helper-evidence.json': helper,
            'rollback-probe.json': {'pass': True, 'draftReleaseId': 100, 'sha256': self.stable,
                                    'candidate': self.candidate},
        }

    def write(self, docs=None, *, extra=None):
        with zipfile.ZipFile(self.path, 'w') as z:
            for k, v in (self.docs if docs is None else docs).items():
                z.writestr(k, json.dumps(v))
            if extra:
                with warnings.catch_warnings():
                    warnings.simplefilter('ignore', UserWarning)
                    z.writestr(*extra)
        return hashlib.sha256(self.path.read_bytes()).hexdigest()

    def verify(self, docs=None, **changes):
        digest = self.write(docs)
        return receipt.validate_receipt(self.path, **{**self.kw, 'archive_sha256': digest, **changes})

    def test_valid(self):
        self.assertEqual(self.verify()['changed'], ['drmbuildmanager.exe'])

    def test_missing_receipts_and_plan_only(self):
        for docs in ({'preflight.json': {'pass': True, 'mode': 'plan'}},
                     {k: v for k, v in self.docs.items() if k != 'rollback-probe.json'}):
            with self.subTest(docs=list(docs)), self.assertRaisesRegex(ValueError, 'file set'):
                self.verify(docs)

    def test_unexpected_and_duplicate_zip_members(self):
        for member in ('../receipt.json', 'release-gate.json'):
            with self.subTest(member=member), self.assertRaisesRegex(ValueError, 'file set'):
                digest = self.write(extra=(member, '{}'))
                receipt.validate_receipt(self.path, archive_sha256=digest, **self.kw)

    def test_wrong_digest(self):
        with self.assertRaisesRegex(ValueError, 'ZIP SHA-256'):
            self.verify(archive_sha256='0'*64)

    def test_wrong_source_run_or_versions(self):
        for k, v in [('source_sha','e'*40), ('producer_run', 1), ('producer_artifact', 2),
                     ('main_fast', 3), ('baseline','0.0.1'), ('version','0.0.2')]:
            with self.subTest(key=k), self.assertRaises(ValueError):
                self.verify(**{k:v})

    def test_changed_release_bytes(self):
        for channel in ('candidate_hashes','stable_hashes'):
            for file in receipt.FILES:
                with self.subTest(channel=channel, file=file), self.assertRaisesRegex(ValueError,'byte identity'):
                    self.verify(**{channel: {**self.kw[channel], file:'0'*64}})

    def test_failed_release_checks(self):
        for file, key, value in [
            ('release-gate.json','builderCompilations',1), ('release-gate.json','studioCompilations',1),
            ('release-gate.json','rollbackProbe','FAIL'), ('release-gate.json','builderCompilations',False),
            ('preview-update-evidence.json','explicitPreviewCancellation',False),
            ('preview-update-evidence.json','allSha256',False), ('preview-update-evidence.json','realButton',False),
            ('preview-update-evidence.json','changed',['profile-drmllmstudio.json']),
            ('preview-helper-evidence.json','restartHealthAck',False), ('preview-helper-evidence.json','realButton',True),
            ('rollback-probe.json','pass',False), ('rollback-probe.json','sha256',self.candidate),
        ]:
            docs = copy.deepcopy(self.docs)
            docs[file][key] = value
            with self.subTest(file=file,key=key), self.assertRaises(ValueError):
                self.verify(docs)

    def test_duplicate_json_key(self):
        with self.assertRaisesRegex(ValueError, 'Duplicate JSON key'):
            receipt.unique_object([('pass', False), ('pass', True)])


if __name__ == '__main__':
    unittest.main()
