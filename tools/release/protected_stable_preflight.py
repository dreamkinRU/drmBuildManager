"""Read-only preflight for the specifically accepted protected Preview 0.1.29.

No release writes, no compilation, no generic bypass for later candidates.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

from protected_delivery_receipt import FILES, require, unique_object, validate_receipt

REPO = 'dreamkinRU/drmBuildManager'
REPO_ID = 1497293812
SOURCE = 'd70c12f704375a051e7c41ffad03bc6a6e75d248'
MAIN = 'dbcf8f464552edbda4ff4a0e0d365970f96145e0'
DELIVERY = '152d5c781c7b1dbcf072175e17849629ed08e3c2'
PRODUCER = 52238688635
MAIN_FAST = 52248908967
DELIVERY_RUN = 52251048405
PRODUCER_ARTIFACT = 18027391566
DELIVERY_ARTIFACT = 18030124771
EXE = '08b9e803945b7e20455e51cec56d73e381e51597c2b6cdd75682b98103472a7c'
PRODUCER_ZIP = '55cd5189deed8192b7ea173d1cd5faeb6472ba780eb03daaecfb5d2fa585db15'
DELIVERY_ZIP = 'ef2d458db4cbc4333b8c0b84ab93e8eaab7fe6313c28522f0f32629fb76f26c2'
PRODUCER_NAME = 'builder-release-exe-243304a0889cb3963f29345f59ceb03375988ad6'
DELIVERY_NAME = 'protected-preview-0129-evidence'
MODE = 'protected-preview-0129'
TREES = {SOURCE: 'd978a7b1001bca34ed6a983d7aaef48bcf98edfb',
         MAIN: 'ed734f59d2f240b310209d06ee2b9d247d3fa399',
         DELIVERY: '5ffec830bc7d63e1ca2dd0d4318498f56bb092cf'}


def blob(sha):
    return ('100644', 'blob', sha)


DELTAS = {
    MAIN: {
        '.github/workflows/studio-production.yml': (blob('1d12f881dbccb003388e94e2843c1fc8177c5c71'), blob('fa87e7768bdc2c5b4f8ddfe43883f8400275bc60')),
        '.github/workflows/protected-preview.yml': (None, blob('fb276819f08bfb55f5e0d9c8b72779f4f9459f0b')),
        'docs/protected-preview-delivery.md': (None, blob('dab8c8e5a3bebb01e0ab9cf13c9c5eb4e0f8f3c1')),
        'tests/packaging/test_protected_preview.py': (None, blob('8cb91efdbd42f796b11566b13f4131c778c92991')),
        'tools/release/protected_preview.py': (None, blob('88f2aa939030cd450c688a7e9ba1cf082516bce2')),
    },
    DELIVERY: {
        '.github/workflows/preview-0129-protected.yml': (None, blob('806e46d4554645aaf9cb50f825a6323d3560f27d')),
        'tools/release/preview-0129-deliver.py': (None, blob('57afef87f99651e80354dcfc25d6d3a89a0d9029')),
    },
}
REQUEST = {
    'version': '0.1.29', 'sourceSha': SOURCE, 'mainSha': MAIN,
    'stableId': 489324751, 'baselineVersion': '0.1.27',
    'baselineManifestSha256': '042c494d711420ac0677af86944b96264ebefa6679406ba02e33a2f00b667e88',
    'exeSha256': EXE, 'runs': [PRODUCER, MAIN_FAST, DELIVERY_RUN], 'publish': False,
    'previewManifestSha256': '37e26dfb1cd66443be8294fe0b86b1151eb89118908cf34907d315eae4313528',
    'previewId': 491240609,
    'evidence': {'mode': MODE, 'candidateFast': PRODUCER, 'mainFast': MAIN_FAST,
                 'delivery': DELIVERY_RUN, 'deliverySha': DELIVERY,
                 'changedFiles': ['drmbuildmanager.exe']},
}
FAST_STEPS = ('Test deterministic One Click Update and fixture isolation',
              'Test native build engine and process supervisor',
              'Test direct app update channel and helper contracts',
              'Verify Builder before packaging')
DELIVERY_STEPS = ('Require owner and pinned branch', 'Run actions/download-artifact@v7',
                  'Stage exact accepted EXE without compilation',
                  'Release Gate, remote draft rollback, publish and real network acceptance',
                  'Restore interrupted public mutation if needed', 'Run actions/upload-artifact@v6')
RUNS = {
    PRODUCER: (SOURCE, 'fix/local-first-pinned-build', 'pull_request', '.github/workflows/portable-next.yml', 456777921, 161542916556, 'fast', FAST_STEPS),
    MAIN_FAST: (SOURCE, 'main', 'push', '.github/workflows/portable-next.yml', 456777921, 161575322708, 'fast', FAST_STEPS),
    DELIVERY_RUN: (DELIVERY, 'release/preview-0129-protected', 'push', '.github/workflows/preview-0129-protected.yml', 471253912, 161582167930, 'release-only', DELIVERY_STEPS),
}
ARTIFACTS = {
    PRODUCER_ARTIFACT: (PRODUCER, PRODUCER_NAME, PRODUCER_ZIP, 2991828),
    DELIVERY_ARTIFACT: (DELIVERY_RUN, DELIVERY_NAME, DELIVERY_ZIP, 2570),
}


def same(got, expected):
    # JSON serialization preserves bool vs int, unlike Python's equality.
    return json.dumps(got, sort_keys=True) == json.dumps(expected, sort_keys=True)


def validate_request(q):
    require(same(q, REQUEST), 'Protected plan request does not match the pinned accepted candidate; publication forbidden')


def main_cas(api):
    require(api('git/ref/heads/main')['object']['sha'] == MAIN, 'Main moved')


def tree(api, commit):
    entry = api(f'git/commits/{commit}')
    require(entry.get('sha') == commit and entry.get('tree', {}).get('sha') == TREES[commit], 'Pinned commit/tree mismatch')
    data = api(f'git/trees/{TREES[commit]}?recursive=1')
    require(data.get('sha') == TREES[commit] and data.get('truncated') is False and data.get('tree'), 'Incomplete recursive tree')
    result = {}
    seen = set()
    for e in data['tree']:
        path = e['path']
        require(path not in seen, 'Duplicate tree path')
        seen.add(path)
        if e['type'] != 'tree':
            result[path] = (e['mode'], e['type'], e['sha'])
    return result


def check_ancestry(api):
    source = tree(api, SOURCE)
    for head, count in ((MAIN, 3), (DELIVERY, 1)):
        compare = api(f'compare/{SOURCE}...{head}')
        require(compare.get('status') == 'ahead' and compare.get('behind_by') == 0
                and compare.get('ahead_by') == count and compare.get('total_commits') == count
                and compare.get('merge_base_commit', {}).get('sha') == SOURCE
                and compare.get('base_commit', {}).get('sha') == SOURCE, 'Candidate is not exact ancestor')
        target = tree(api, head)
        delta = {p: (source.get(p), target.get(p)) for p in source.keys() | target.keys() if source.get(p) != target.get(p)}
        require(delta == DELTAS[head], 'Unexpected product/delivery tree change')


def check_run(api, run_id):
    sha, branch, event, path, workflow_id, job_id, job_name, steps = RUNS[run_id]
    run = api(f'actions/runs/{run_id}')
    actual = [run.get(k) for k in ('id', 'head_sha', 'head_branch', 'event', 'path', 'workflow_id', 'run_attempt', 'status', 'conclusion')]
    require(same(actual, [run_id, sha, branch, event, path, workflow_id, 1, 'completed', 'success']), 'Run provenance mismatch')
    for k in ('repository', 'head_repository'):
        require(run.get(k, {}).get('id') == REPO_ID and run[k].get('full_name') == REPO, 'Run repository mismatch')
    for k in ('actor', 'triggering_actor'):
        require(run.get(k, {}).get('login') == 'dreamkinRU', 'Run actor mismatch')
    data = api(f'actions/runs/{run_id}/jobs?per_page=100')
    jobs = data.get('jobs', [])
    require(data.get('total_count') == len(jobs) == 1, 'Unexpected or incomplete jobs')
    job = jobs[0]
    require(same([job.get(k) for k in ('id', 'run_id', 'run_attempt', 'head_sha', 'name', 'status', 'conclusion')],
                 [job_id, run_id, 1, sha, job_name, 'completed', 'success']), 'Job provenance mismatch')
    for step in steps:
        matches = [s for s in job.get('steps', []) if s.get('name') == step]
        require(len(matches) == 1 and matches[0].get('status') == 'completed' and matches[0].get('conclusion') == 'success', f'Required step: {step}')


def check_artifact(api, art_id):
    run_id, name, digest, size = ARTIFACTS[art_id]
    data = api(f'actions/runs/{run_id}/artifacts?per_page=100')
    artifacts = data.get('artifacts', [])
    require(data.get('total_count') == len(artifacts), 'Incomplete artifact list')
    matches = [a for a in artifacts if a.get('name') == name or a.get('id') == art_id]
    require(len(matches) == 1, 'Ambiguous or missing artifact')
    a = matches[0]
    require(same([a.get(k) for k in ('id', 'name', 'digest', 'size_in_bytes', 'expired')],
                 [art_id, name, 'sha256:' + digest, size, False]), 'Artifact identity/digest mismatch')
    sha, branch = RUNS[run_id][:2]
    require(same(a.get('workflow_run'), {'id': run_id, 'repository_id': REPO_ID,
                 'head_repository_id': REPO_ID, 'head_branch': branch, 'head_sha': sha}), 'Artifact provenance mismatch')
    return digest, size


def verify_producer(payload):
    require(len(payload) == ARTIFACTS[PRODUCER_ARTIFACT][3] and hashlib.sha256(payload).hexdigest() == PRODUCER_ZIP, 'Producer ZIP mismatch')
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        require(len(z.infolist()) == 2 and set(z.namelist()) == {'drmbuildmanager.exe', 'sha256.txt'}, 'Producer ZIP file set')
        require(z.getinfo('drmbuildmanager.exe').file_size == 8987136 and z.getinfo('sha256.txt').file_size <= 256, 'Producer ZIP size')
        require(hashlib.sha256(z.read('drmbuildmanager.exe')).hexdigest() == EXE and z.read('sha256.txt').decode('utf-8-sig').strip().lower() == EXE, 'Producer EXE mismatch')


def snapshot_identity(r):
    keys = ('id', 'tag_name', 'name', 'body', 'draft', 'prerelease', 'target_commitish',
            'created_at', 'published_at', 'updated_at')
    result = {k: r.get(k) for k in keys}
    result['assets'] = sorted(({k: a.get(k) for k in ('id', 'name', 'size', 'digest', 'created_at', 'updated_at')}
                               for a in r.get('assets', [])), key=lambda a: a['name'])
    return result


def channel(api, tag, directory, q):
    preview = tag == 'preview'
    r = api(f'releases/tags/{tag}')
    version = q['version'] if preview else q['baselineVersion']
    require(same([r.get(k) for k in ('id', 'tag_name', 'name', 'draft', 'prerelease')],
                 [q['previewId'] if preview else q['stableId'], tag,
                  f'drmBuildManager {"Preview" if preview else "Stable"} v{version}', False, preview]), 'Channel identity mismatch')
    names = [a.get('name') for a in r.get('assets', [])]
    require(len(names) == len(FILES) and set(names) == FILES, 'Channel asset set mismatch')
    directory = Path(directory)
    require({f.name for f in directory.iterdir()} == FILES, 'Local channel file set mismatch')
    hashes = {}
    for a in r['assets']:
        name = a['name']
        path = directory / name
        require(path.is_file() and not path.is_symlink() and path.stat().st_size == a.get('size'), 'Channel byte size mismatch')
        hashes[name] = hashlib.sha256(path.read_bytes()).hexdigest()
        require(a.get('digest') == 'sha256:' + hashes[name], 'Channel SHA-256 mismatch')
    require(hashes['update.json'] == q['previewManifestSha256' if preview else 'baselineManifestSha256'], 'Pinned manifest mismatch')
    if preview:
        require(hashes['drmbuildmanager.exe'] == EXE, 'Pinned Preview EXE mismatch')
    # Existing packaging verification independently validates manifest entries.
    return snapshot_identity(r), hashes


def verify(api, archive, q, candidate_dir, baseline_dir):
    validate_request(q)
    main_cas(api)
    check_ancestry(api)
    for run_id in RUNS:
        check_run(api, run_id)
    for art_id in ARTIFACTS:
        check_artifact(api, art_id)
    preview, preview_hashes = channel(api, 'preview', candidate_dir, q)
    stable, stable_hashes = channel(api, 'latest', baseline_dir, q)
    verify_producer(archive(PRODUCER_ARTIFACT))
    payload = archive(DELIVERY_ARTIFACT)
    require(len(payload) == ARTIFACTS[DELIVERY_ARTIFACT][3], 'Delivery ZIP size mismatch')
    with tempfile.TemporaryDirectory() as td:
        p = Path(td) / 'delivery.zip'
        p.write_bytes(payload)
        result = validate_receipt(p, archive_sha256=DELIVERY_ZIP, source_sha=SOURCE,
                                  baseline=q['baselineVersion'], version=q['version'],
                                  producer_run=PRODUCER, producer_artifact=PRODUCER_ARTIFACT,
                                  main_fast=MAIN_FAST, candidate_hashes=preview_hashes, stable_hashes=stable_hashes)
    require(snapshot_identity(api('releases/tags/preview')) == preview
            and snapshot_identity(api('releases/tags/latest')) == stable, 'Channel CAS changed during verification')
    main_cas(api)
    return result


def gh_get(path):
    # Exact GET paths generated by this module; binary stdout is never decoded.
    result = subprocess.run(['gh', 'api', '--method', 'GET', f'repos/{REPO}/{path}'],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=90, check=False)
    require(result.returncode == 0, 'GitHub GET failed: ' + path)
    return result.stdout


def api(path):
    return json.loads(gh_get(path), object_pairs_hook=unique_object)


def archive(art_id):
    require(art_id in ARTIFACTS, 'Unapproved artifact ID')
    return gh_get(f'actions/artifacts/{art_id}/zip')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--request', required=True, type=Path)
    parser.add_argument('--candidate-dir', required=True, type=Path)
    parser.add_argument('--baseline-dir', required=True, type=Path)
    args = parser.parse_args()
    q = json.loads(args.request.read_text(encoding='utf-8-sig'), object_pairs_hook=unique_object)
    result = verify(api, archive, q, args.candidate_dir, args.baseline_dir)
    print(json.dumps({'pass': True, 'mode': MODE, 'publicationAllowed': False, **result}))


if __name__ == '__main__':
    main()
