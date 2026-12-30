"""Run the accepted source's real Stable update test with an exact owned-dialog overlay."""
import hashlib
import json
import os
from pathlib import Path
import subprocess

from protected_preview_receipt_v1 import require, read_json, same, positive
from protected_stable_transaction_v1 import check_acceptance

ROOT=Path(__file__).resolve().parents[2]
FILES={"tests/native/stable-update-e2e.mjs":"stable-update-e2e.mjs",
       "tests/native/update-e2e-env.mjs":"update-e2e-env.mjs",
       "tests/native/preview-uia.ps1":"preview-uia-original.ps1"}

def git_blob(data):
    return hashlib.sha1(f"blob {len(data)}\0".encode()+data).hexdigest()

def git(source,*args):
    return subprocess.check_output(["git","-C",str(source),*args],timeout=30)

def prepare(source,root,plan,api):
    source,root=Path(source).resolve(),Path(root).resolve()
    c=plan["receipt"]["candidate"]; head=c["sourceSha"]
    require(git(source,"rev-parse","HEAD").decode().strip()==head,"Wrong acceptance checkout")
    commit=api("git/commits/"+head)
    require(commit.get("sha")==head,"Acceptance commit identity")
    tree=api("git/trees/"+commit["tree"]["sha"]+"?recursive=1")
    require(tree.get("truncated") is False and tree.get("sha")==commit["tree"]["sha"],"Incomplete acceptance tree")
    entries={t["path"]:t for t in tree["tree"]}
    overlay=root/"acceptance"/"tests"/"native"
    overlay.mkdir(parents=True,exist_ok=False)
    for path,target in FILES.items():
        data=git(source,"show",head+":"+path)
        require(entries[path]["type"]=="blob" and git_blob(data)==entries[path]["sha"],"Acceptance blob mismatch: "+path)
        (overlay/target).write_bytes(data)
    for name in ("stable-confirmation-v1-uia.ps1","stable-confirmation-contract.ps1"):
        target="preview-uia.ps1" if name.endswith("v1-uia.ps1") else name
        (overlay/target).write_bytes((ROOT/"tests/native"/name).read_bytes())
    # The source JS filters DBM_* variables. A local file with pinned inputs is
    # used instead; no environment-derived version or permissive fallback.
    (overlay/"stable-confirmation-input.json").write_text(json.dumps({"version":c["version"],"sourceSha":head}),encoding="utf-8")
    require(not (root/"stable-confirmation.json").exists(),"Stale consent receipt")
    return overlay/"stable-update-e2e.mjs"

def run_e2e(script,root,baseline,candidate):
    root=Path(root).resolve()
    require(os.name=="nt","Real Windows acceptance only")
    for folder,files in (("baseline",baseline),("candidate",candidate)):
        dest=root/folder;dest.mkdir(exist_ok=False)
        for n,b in files.items():(dest/n).write_bytes(b)
    env={k:v for k,v in os.environ.items() if k.upper() not in ("GH_TOKEN","GITHUB_TOKEN","GITHUB_PAT","ACTIONS_RUNTIME_TOKEN","ACTIONS_ID_TOKEN_REQUEST_TOKEN")}
    evidence=root/"stable-update-evidence.json"
    subprocess.run(["node",str(script),str(root/"baseline"),str(root/"candidate"),str(evidence)],
                   env=env,check=True,timeout=900)
    return read_json(evidence.read_bytes()),read_json((root/"stable-confirmation.json").read_bytes())
