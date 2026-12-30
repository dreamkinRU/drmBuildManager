"""Verify fresh read-only Protected Preview audit as Stable channel byte evidence."""
import json
from pathlib import Path
import tempfile

from protected_preview_receipt_v1 import (
    FILES, require, same, sha, read_json, checked_zip, verify_manifest, positive, valid_sha,
)
from protected_stable_preflight_v1 import (
    DELIVERY, DELIVERY_ID, DELIVERY_JOBS, check_plan, cas, run, artifact, get_archive,
)
AUDIT_KEYS={"runId","attempt","backup","evidence"}
BUNDLE_FILES={"state.json"}|{f"{f}/{n}" for f in ("candidate","previous","stable") for n in FILES}


def fingerprint(snapshot):
    return {a["name"]:{"id":a["id"],"sha256":a["digest"][7:]} for a in snapshot["assets"]}


def verify_audit(api,download,plan,audit):
    """Return exact audited bytes; never return authorization to publish."""
    check_plan(plan)
    require(isinstance(audit,dict) and set(audit)==AUDIT_KEYS
            and positive(audit["runId"]) and type(audit["attempt"]) is int and audit["attempt"]==1,
            "Audit pin identity")
    q=plan["receipt"]; c=q["candidate"]
    require(audit["runId"] not in (c["fastRun"],c["mainFastRun"],q["deliveryRun"]),"Distinct audit run")
    for role in ("backup","evidence"):
        pin=audit[role]
        require(isinstance(pin,dict) and set(pin)=={"id","name","size","sha256"}
                and positive(pin["id"]) and positive(pin["size"])
                and pin["size"]<=64*1024*1024 and valid_sha(pin["sha256"]),"Audit artifact pin")
    require(audit["backup"]["id"]!=audit["evidence"]["id"],"Distinct audit artifacts")
    source=c["sourceSha"]; rid=audit["runId"]
    cas(api,plan)
    def provenance():
        run(api,rid,source,DELIVERY,DELIVERY_ID,"workflow_dispatch","main",
            {"Read-only release preflight":DELIVERY_JOBS["Read-only release preflight"]},
            ("Publish verified Preview","Recover failed protected Preview delivery"))
        artifact(api,rid,"main",source,audit["backup"],"protected-preview-recovery-bundle")
        artifact(api,rid,"main",source,audit["evidence"],"protected-preview-preflight-evidence")
    provenance()
    with tempfile.TemporaryDirectory() as td:
        root=Path(td)
        for role in ("backup","evidence"):get_archive(download,audit[role],root/role)
        files=checked_zip(root/"backup",audit["backup"]["sha256"],BUNDLE_FILES,64*1024*1024,
                          lambda n:32*1024*1024 if n.endswith(".exe") else 256*1024)
        evidence=checked_zip(root/"evidence",audit["evidence"]["sha256"],{"preflight.json"},1024*1024,lambda _:65536)
    s=read_json(files["state.json"]); e=read_json(evidence["preflight.json"])
    current_candidate={**c,"previousManifest":q["candidateHashes"]["update.json"]}
    require(s.get("schema")==1 and same(s.get("producerRun"),rid) and same(s.get("producerAttempt"),1)
            and s.get("operation")=="plan" and s.get("auditExisting") is True
            and s.get("dispatchSha")==source and same(s.get("candidate"),current_candidate)
            and same(s.get("candidateHashes"),q["candidateHashes"]),"Audit state binding")
    for tag in ("preview","stable"):
        row=s.get(tag)
        require(isinstance(row,dict) and set(row)=={"id","tag_name","target_commitish","name","body","updated_at","draft","prerelease"}
                and all(same(v,plan[tag][k]) for k,v in row.items()),"Audit channel snapshot: "+tag)
        require(same(s.get(tag+"Assets"),fingerprint(plan[tag])),"Audit asset identities: "+tag)
    require(e.get("pass") is True and e.get("mode")=="plan" and e.get("auditExisting") is True
            and e.get("dispatchSha")==source and same(e.get("candidate"),current_candidate)
            and e.get("fastArchiveDigest")=="sha256:"+plan["fastArchive"]["sha256"]
            and valid_sha(e.get("stagedManifestSha256"))
            and same(e.get("candidateHashes"),q["candidateHashes"])
            and same(e.get("previewAssets"),fingerprint(plan["preview"]))
            and same(e.get("stableAssets"),fingerprint(plan["stable"])),"Audit receipt identity")
    for k in ("builderCompilations","studioCompilations"):
        require(same(e.get(k),0),"Audit zero rebuild: "+k)
    candidate={n:files["candidate/"+n] for n in FILES}
    public={n:files["previous/"+n] for n in FILES}
    stable={n:files["stable/"+n] for n in FILES}
    require(candidate==public,"Staged candidate differs from fresh published Preview")
    verify_manifest(public,q["candidateHashes"],c["version"],source)
    verify_manifest(stable,q["stableHashes"],q["baselineVersion"])
    provenance();cas(api,plan)
    return candidate,stable,{"pass":True,"auditRun":rid,"backupArtifact":audit["backup"]["id"],
                "sourceSha":source,"version":c["version"],"builderCompilations":0,"studioCompilations":0,
                "publicationAllowed":False}
