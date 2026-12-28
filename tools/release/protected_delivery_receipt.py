"""Read-only validation of protected Preview delivery evidence.

This validates evidence bytes and content against independently verified inputs.
It does not authenticate GitHub run metadata, perform CAS, or authorize release.
"""
import hashlib
import io
import json
import re
import zipfile
from pathlib import Path

FILES = frozenset({'drmbuildmanager.exe', 'profile-drmbuildmanager.json',
                   'profile-drmllmstudio.json', 'update.json'})
RECEIPTS = frozenset({'preview-update-evidence.json', 'preview-helper-evidence.json',
                      'release-gate.json', 'rollback-probe.json'})


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique_object(items):
    obj = {}
    for key, value in items:
        require(key not in obj, f'Duplicate JSON key: {key}')
        obj[key] = value
    return obj


def hashes(values, label):
    require(isinstance(values, dict) and set(values) == FILES, f'{label}: file set')
    require(all(isinstance(v, str) and re.fullmatch(r'[0-9a-f]{64}', v)
                for v in values.values()), f'{label}: invalid SHA-256')
    return values


def validate_receipt(archive, *, archive_sha256, source_sha, baseline, version,
                     producer_run, producer_artifact, main_fast, candidate_hashes,
                     stable_hashes):
    """Return verified digests; fail closed on missing or contradictory evidence."""
    archive = Path(archive)
    require(archive.stat().st_size <= 1024 * 1024, 'Evidence archive too large')
    payload = archive.read_bytes()
    require(hashlib.sha256(payload).hexdigest() == archive_sha256, 'Evidence ZIP SHA-256')
    candidate = hashes(candidate_hashes, 'Candidate')
    stable = hashes(stable_hashes, 'Stable')
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        entries = z.infolist()
        require(len(entries) == len(RECEIPTS) and {e.filename for e in entries} == RECEIPTS,
                'Invalid delivery evidence file set (plan is not delivery)')
        require(all(0 < e.file_size <= 65536 for e in entries), 'Invalid receipt size')
        docs = {e.filename: json.loads(z.read(e).decode('utf-8-sig'),
                                      object_pairs_hook=unique_object) for e in entries}
    require(all(isinstance(doc, dict) for doc in docs.values()), 'Invalid receipt object')
    gate = docs['release-gate.json']
    require(gate.get('pass') is True and gate.get('sourceSha') == source_sha, 'Release gate identity')
    for key, expected in [('producerRun', producer_run), ('producerArtifact', producer_artifact), ('mainFast', main_fast)]:
        require(type(gate.get(key)) is int and gate[key] == expected, f'Release gate: {key}')
    for key in ('builderCompilations', 'studioCompilations'):
        require(type(gate.get(key)) is int and gate[key] == 0, f'Release gate: {key}')
    require(gate.get('rollbackProbe') == 'PASS', 'Rollback gate')
    require(hashes(gate.get('sha256'), 'Published Preview') == candidate, 'Preview byte identity')
    require(hashes(gate.get('stableSha256'), 'Published Stable') == stable, 'Stable byte identity')
    changed = {f for f in FILES - {'update.json'} if candidate[f] != stable[f]}
    require('drmbuildmanager.exe' in changed, 'Expected Builder update absent')
    for filename, mode in [('preview-update-evidence.json', 'stable-current-discovers-preview'),
                           ('preview-helper-evidence.json', 'published-payload-real-helper')]:
        r = docs[filename]
        for k, expected in [('sourceSha', source_sha), ('from', baseline), ('to', version),
                            ('platform', 'win32'), ('mode', mode)]:
            require(r.get(k) == expected, f'{filename}: {k}')
        for k in ('pass', 'publicPreview', 'allSha256', 'restartHealthAck', 'unchangedMtime',
                  'settingsPreserved', 'projectsPreserved', 'logsPreserved'):
            require(r.get(k) is True, f'{filename}: {k}')
        names = r.get('changed')
        require(isinstance(names, list) and len(names) == len(changed) and set(names) == changed,
                f'{filename}: changed files')
        if filename == 'preview-update-evidence.json':
            for k in ('realButton', 'stableDiscovery', 'explicitPreviewConsent',
                      'explicitPreviewCancellation', 'stableFallback', 'noFurtherUpdate'):
                require(r.get(k) is True, f'{filename}: {k}')
            consent = r.get('consentEvidence')
            require(isinstance(consent, dict) and consent.get('attempted') is True
                    and consent.get('expectedVersion') == version and consent.get('exactText') is True
                    and consent.get('ownedWindow') is True and consent.get('controlledDom') is True
                    and type(consent.get('cancelCount')) is int and consent['cancelCount'] >= 1,
                    'Network consent evidence')
        else:
            require(r.get('realButton') is False, 'Helper evidence role mismatch')
    rollback = docs['rollback-probe.json']
    require(rollback.get('pass') is True and type(rollback.get('draftReleaseId')) is int
            and rollback['draftReleaseId'] > 0, 'Draft rollback identity')
    require(hashes(rollback.get('candidate'), 'Rollback candidate') == candidate,
            'Rollback candidate byte identity')
    require(hashes(rollback.get('sha256'), 'Restored draft') != candidate,
            'Rollback must restore distinct prior payload')
    return {'sourceSha': source_sha, 'candidateHashes': candidate, 'stableHashes': stable,
            'changed': sorted(changed), 'archiveSha256': archive_sha256}
