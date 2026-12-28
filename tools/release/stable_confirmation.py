"""Release-only Stable confirmation overlay; never modify the accepted source."""
import hashlib
import json
from pathlib import Path
import subprocess

from protected_delivery_receipt import require, unique_object
from protected_stable_preflight import SOURCE

E2E_PATH = 'tests/native/stable-update-e2e.mjs'
ENV_PATH = 'tests/native/update-e2e-env.mjs'
UIA_PATH = 'tests/native/preview-uia.ps1'
BLOBS = {E2E_PATH: 'bceaed24298e39c86f87b08406a45c3c9e8f8378',
         ENV_PATH: 'd5a917bec6666d93ad6ba1961720a19fb5885557',
         UIA_PATH: '487f3de53363963b6afc4897d6e7414035e73236'}
VERSION = '0.1.29'
MESSAGE = (f'Канал Stable. Скачать и установить drmBuildManager {VERSION} ({SOURCE[:12]})? '
           'Приложение перезапустится. Настройки, проекты и журналы сохранятся. ZIP не требуется.')
ROOT = Path(__file__).resolve().parents[2]


def git_blob(data):
    return hashlib.sha1(f'blob {len(data)}\0'.encode() + data).hexdigest()


def exact_source(source, path):
    require(path in BLOBS, 'Unexpected acceptance test path')
    data = subprocess.check_output(['git', '-C', str(source), 'show', f'{SOURCE}:{path}'])
    require(git_blob(data) == BLOBS[path], 'Accepted test blob mismatch: '+path)
    return data


def prepare(source, root, read=exact_source):
    """Use the unmodified accepted JS and original snapshot/click handler.

    Only the adjacent UIA confirm handler is replaced, in a private local overlay.
    No file in the accepted checkout is edited.
    """
    root = Path(root).resolve()
    overlay = root / 'acceptance' / 'tests' / 'native'
    overlay.mkdir(parents=True, exist_ok=True)
    for path, target in ((E2E_PATH, 'stable-update-e2e.mjs'),
                         (ENV_PATH, 'update-e2e-env.mjs'),
                         (UIA_PATH, 'preview-uia-original.ps1')):
        data = read(source, path)
        require(git_blob(data) == BLOBS[path], 'Accepted test blob mismatch: '+path)
        (overlay/target).write_bytes(data)
    for source_name, target_name in (('stable-confirmation-uia.ps1','preview-uia.ps1'),
                                     ('stable-confirmation-contract.ps1','stable-confirmation-contract.ps1')):
        (overlay/target_name).write_bytes((ROOT/'tests/native'/source_name).read_bytes())
    receipt = root/'stable-confirmation.json'
    require(not receipt.exists(), 'Stale Stable confirmation receipt')
    return overlay/'stable-update-e2e.mjs', {
        'DBM_STABLE_CONFIRM_VERSION': VERSION,
        'DBM_STABLE_CONFIRM_SOURCE': SOURCE,
        'DBM_STABLE_CONFIRM_RECEIPT': str(receipt),
    }


def verify_receipt(path):
    r=json.loads(Path(path).read_bytes(),object_pairs_hook=unique_object)
    expected={'expectedVersion':VERSION,'expectedSource':SOURCE,'channel':'Stable',
              'dialog':'Подтверждение обновления приложения','message':MESSAGE,
              'button':'Установить обновление','cancelButton':'Отмена обновления'}
    require(all(r.get(k)==v for k,v in expected.items()),'Stable dialog receipt identity mismatch')
    require(all(r.get(k) is True for k in ('attempted','ownedWindow','exactText','controlledDom')),'Missing exact Stable consent proof')
    require(type(r.get('appPid')) is int and r['appPid']>0 and r.get('dialogPid')==r['appPid']
            and type(r.get('cancelCount')) is int and r['cancelCount']==1,'Stable dialog owner/uniqueness mismatch')
    return r


def check_contract():
    # Runs before every authorized publication, with the same Windows runner, no build.
    subprocess.run(['pwsh','-NoProfile','-NonInteractive','-File',str(ROOT/'tests/packaging/test-stable-confirmation.ps1')],check=True,timeout=30)
