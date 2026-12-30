"""Offline, version-neutral receipt validation for protected-preview.yml.

Only verifies independently pinned evidence bytes. No GitHub writes, no release
authority and no physical acceptance. The calling preflight must check live
owner/run/artifact provenance and channel CAS before and after this check.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import stat
import zipfile

from protected_delivery_receipt import FILES, RECEIPTS, hashes, require, unique_object

PATHS = {
    'drmbuildmanager.exe': 'drmbuildmanager.exe',
    'profile-drmbuildmanager.json': 'profiles/drmbuildmanager/profile.json',
    'profile-drmllmstudio.json': 'profiles/drmllmstudio/profile.json',
}
CANDIDATE_KEYS = {'sourceSha', 'version', 'fastRun', 'mainFastRun', 'artifactId',
                  'exeSha', 'previousManifest'}
REQUEST_KEYS = {'candidate', 'baselineVersion', 'deliveryRun', 'deliveryAttempt',
                'deliveryArchiveSha256', 'backupArtifactId', 'backupArchiveSha256',
                'previewId', 'stableId', 'candidateHashes', 'stableHashes',
                'previousHashes'}
BACKUP_FILES = {'state.json'} | {f'{d}/{n}' for d in ('candidate', 'previous', 'stable') for n in FILES}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def valid_sha(v, length=64):
    return isinstance(v, str) and re.fullmatch(r'[0-9a-f]{%d}' % length, v) is not None


def positive(v):
    return type(v) is int and v > 0


def version(v):
    require(isinstance(v, str) and re.fullmatch(r'(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)', v), 'Invalid version')
    return tuple(map(int, v.split('.')))


def same(actual, expected):
    return json.dumps(actual, sort_keys=True) == json.dumps(expected, sort_keys=True)


def read_json(data):
    def invalid_constant(value):
        raise ValueError(f'Invalid JSON constant: {value}')
    result = json.loads(data.decode('utf-8-sig'), object_pairs_hook=unique_object,
                        parse_constant=invalid_constant)
    require(isinstance(result, dict), 'Expected JSON object')
    return result


def checked_zip(path, expected_digest, names, max_archive, limit):
    path = Path(path)
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= max_archive,
            'Invalid archive size/type')
    payload = path.read_bytes()
    require(sha(payload) == expected_digest, 'Archive SHA-256 mismatch')
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        entries = z.infolist()
        require(len(entries) == len(names) and {e.filename for e in entries} == names,
                'Unexpected or duplicate archive entries')
        require(all(not e.is_dir() and not stat.S_ISLNK(e.external_attr >> 16)
                    and 0 < e.file_size <= limit(e.filename) for e in entries), 'Unsafe ZIP entry')
        return {e.filename: z.read(e) for e in entries}


def verify_manifest(payload, expected_hashes, expected_version=None, source_sha=None):
    require({n: sha(b) for n, b in payload.items()} == expected_hashes, 'Bundle payload SHA-256 mismatch')
    m = read_json(payload['update.json'])
    require(type(m.get('schemaVersion')) is int and m['schemaVersion'] == 1, 'Manifest schema')
    version(m.get('version'))
    require(valid_sha(m.get('sourceSha'), 40), 'Manifest source SHA')
    if expected_version is not None:
        require(m.get('version') == expected_version, 'Manifest version mismatch')
    if source_sha is not None:
        require(m.get('sourceSha') == source_sha, 'Manifest source mismatch')
    files = m.get('files')
    require(isinstance(files, list) and len(files) == len(PATHS)
            and all(isinstance(row, dict) for row in files)
            and {row.get('asset') for row in files} == set(PATHS), 'Manifest file set mismatch')
    for row in files:
        name = row['asset']
        require(row.get('path') == PATHS[name] and type(row.get('bytes')) is int
                and row['bytes'] == len(payload[name]) and row.get('sha256') == expected_hashes[name],
                'Manifest file identity mismatch: ' + name)


def channel_meta(meta, rid, tag, is_preview, version_name):
    require(isinstance(meta, dict) and same(meta.get('id'), rid)
            and meta.get('tag_name') == tag and meta.get('draft') is False
            and meta.get('prerelease') is is_preview
            and meta.get('name') == f'drmBuildManager {"Preview" if is_preview else "Stable"} v{version_name}',
            'Backup channel identity mismatch')


def verify(receipt, backup, q):
    require(isinstance(q, dict) and set(q) == REQUEST_KEYS, 'Request must pin all evidence roles')
    c = q['candidate']
    require(isinstance(c, dict) and set(c) == CANDIDATE_KEYS, 'Candidate keys')
    require(valid_sha(c['sourceSha'], 40) and valid_sha(c['exeSha']) and valid_sha(c['previousManifest']),
            'Candidate SHA')
    require(version(c['version']) > version(q['baselineVersion']), 'Non-increasing promotion version')
    for k in ('fastRun', 'mainFastRun', 'artifactId'):
        require(positive(c[k]), 'Candidate ID: ' + k)
    for k in ('deliveryRun', 'deliveryAttempt', 'backupArtifactId', 'previewId', 'stableId'):
        require(positive(q[k]), 'Request ID: ' + k)
    require(q['deliveryAttempt'] == 1 and len({c['fastRun'], c['mainFastRun'], q['deliveryRun']}) == 3,
            'Distinct first-attempt evidence roles required')
    require(q['previewId'] != q['stableId'] and c['artifactId'] != q['backupArtifactId'], 'Distinct artifact/channel IDs')
    for k in ('deliveryArchiveSha256', 'backupArchiveSha256'):
        require(valid_sha(q[k]), 'Request SHA: ' + k)
    candidate = hashes(q['candidateHashes'], 'Candidate')
    stable = hashes(q['stableHashes'], 'Stable')
    previous = hashes(q['previousHashes'], 'Previous Preview')
    require(candidate['drmbuildmanager.exe'] == c['exeSha'] and previous['update.json'] == c['previousManifest'],
            'Pinned candidate/previous CAS mismatch')
    require(candidate != previous, 'Previous Preview must differ')
    receipt_docs = checked_zip(receipt, q['deliveryArchiveSha256'], RECEIPTS, 1024*1024, lambda _: 65536)
    docs = {name: read_json(data) for name, data in receipt_docs.items()}
    files = checked_zip(backup, q['backupArchiveSha256'], BACKUP_FILES, 64*1024*1024,
                        lambda p: 32*1024*1024 if p.endswith('.exe') else 256*1024)
    state = read_json(files['state.json'])
    require(same(state.get('schema'), 1) and state.get('operation') == 'publish'
            and same(state.get('producerRun'), q['deliveryRun'])
            and same(state.get('producerAttempt'), q['deliveryAttempt'])
            and same(state.get('candidate'), c) and state.get('dispatchSha') == c['sourceSha'],
            'Recovery bundle provenance mismatch')
    require(hashes(state.get('candidateHashes'), 'Bundle candidate') == candidate, 'Backup candidate mismatch')
    for key, expected in [('previewAssets', previous), ('stableAssets', stable)]:
        assets = state.get(key)
        require(isinstance(assets, dict) and set(assets) == FILES
                and all(isinstance(x, dict) and positive(x.get('id')) for x in assets.values())
                and len({x['id'] for x in assets.values()}) == len(FILES), 'Backup asset identities')
        require({n: a.get('sha256') for n,a in assets.items()} == expected, 'Backup asset CAS')
    channel_meta(state.get('stable'), q['stableId'], 'latest', False, q['baselineVersion'])
    previous_manifest = read_json(files['previous/update.json'])
    previous_version = previous_manifest.get('version')
    require(version(c['version']) > version(previous_version), 'Preview did not advance')
    channel_meta(state.get('preview'), q['previewId'], 'preview', True, previous_version)
    for folder, expected, v, s in [('candidate', candidate, c['version'], c['sourceSha']),
                                   ('stable', stable, q['baselineVersion'], None),
                                   ('previous', previous, previous_version, None)]:
        verify_manifest({n: files[f'{folder}/{n}'] for n in FILES}, expected, v, s)
    g = docs['release-gate.json']
    require(g.get('pass') is True and same(g.get('candidate'), c)
            and hashes(g.get('sha256'), 'Gate candidate') == candidate
            and hashes(g.get('stableSha256'), 'Gate Stable') == stable
            and same(g.get('backupArtifactId'), q['backupArtifactId'])
            and g.get('backupArtifactDigest') == q['backupArchiveSha256'], 'Release Gate mismatch')
    for k in ('builderCompilations', 'studioCompilations'):
        require(same(g.get(k), 0), 'Zero rebuild required: ' + k)
    rollback = docs['rollback-probe.json']
    require(rollback.get('pass') is True and positive(rollback.get('draftReleaseId'))
            and rollback['draftReleaseId'] not in (q['stableId'], q['previewId'])
            and hashes(rollback.get('sha256'), 'Rollback restored') == previous, 'Draft rollback mismatch')
    changed = {n for n in PATHS if candidate[n] != stable[n]}
    require('drmbuildmanager.exe' in changed, 'Expected EXE update')
    for name,mode in [('preview-update-evidence.json', 'stable-current-discovers-preview'),
                       ('preview-helper-evidence.json','published-payload-real-helper')]:
        r = docs[name]
        for k, expected in [('sourceSha', c['sourceSha']), ('from', q['baselineVersion']), ('to',c['version']),
                            ('platform','win32'),('mode',mode)]:
            require(r.get(k) == expected, f'{name}: {k}')
        for k in ('pass','publicPreview','allSha256','restartHealthAck','unchangedMtime',
                  'settingsPreserved','projectsPreserved','logsPreserved'):
            require(r.get(k) is True, f'{name}: {k}')
        names = r.get('changed')
        require(isinstance(names,list) and len(names)==len(changed) and set(names)==changed, 'Changed payload mismatch')
        if name == 'preview-update-evidence.json':
            for k in ('realButton','stableDiscovery','explicitPreviewConsent','explicitPreviewCancellation','stableFallback','noFurtherUpdate'):
                require(r.get(k) is True, f'{name}: {k}')
            consent = r.get('consentEvidence')
            require(isinstance(consent,dict) and consent.get('expectedVersion') == c['version']
                    and all(consent.get(k) is True for k in ('attempted','exactText','ownedWindow','controlledDom'))
                    and positive(consent.get('cancelCount')), 'Network consent evidence')
        else:
            require(r.get('realButton') is False, 'Helper evidence role mismatch')
    return {'pass': True, 'publicationAllowed': False, 'sourceSha': c['sourceSha'],
            'version': c['version'], 'changed': sorted(changed), 'candidateHashes': candidate,
            'stableHashes': stable, 'previousHashes': previous}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--request', type=Path, required=True)
    parser.add_argument('--receipt', type=Path, required=True)
    parser.add_argument('--backup', type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(verify(args.receipt, args.backup, read_json(args.request.read_bytes()))))


if __name__ == '__main__':
    main()

