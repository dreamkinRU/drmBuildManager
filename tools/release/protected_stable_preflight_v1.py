"""Read-only Stable preflight for version-neutral Protected Preview receipts.

Checks the exact independently pinned candidate, public channel identities,
artifact provenance and every downloaded byte. It never writes to GitHub,
never authorizes publication, and cannot activate a release request.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

from protected_preview_receipt_v1 import (
    FILES, PATHS, require, read_json, same, sha, valid_sha, positive,
    verify, verify_manifest, checked_zip,
)

REPO = "dreamkinRU/drmBuildManager"
REPO_ID = 1497293812
OWNER = "dreamkinRU"
BRANCH = "release/stable-promotion"
FAST = ".github/workflows/portable-next.yml"
DELIVERY = ".github/workflows/protected-preview.yml"
FAST_ID = 456777921
DELIVERY_ID = 471300505
FAST_STEPS = {
    "Verify Builder before packaging",
    "Verify uploaded EXE and embedded version",
    "Test deterministic One Click Update and fixture isolation",
    "Test native build engine and process supervisor",
    "Test direct app update channel and helper contracts",
    "Capture real GUI build, launch, event log and filled native window",
    "Verify update power-loss recovery and lock serialization",
}
DELIVERY_JOBS = {
    "Read-only release preflight": {
        "Targeted transaction regressions (offline)",
        "Verify exact Fast ZIP, stage payload and verify public channel backups",
        "Persist immutable recovery bundle before any public mutation",
    },
    "Publish verified Preview": {
        "Remote draft rollback, public Preview delivery and network acceptance",
        "Run actions/upload-artifact@v6",
    },
}
LIMITS = {n: 32*1024*1024 if n.endswith(".exe") else 256*1024 for n in FILES}
PLAN_KEYS = {"publish", "branchSha", "prNumber", "receipt", "fastArchive",
             "deliveryArchive", "backupArchive", "preview", "stable", "changed"}
ASSET_KEYS = ("id", "name", "state", "size", "digest", "created_at", "updated_at")
RELEASE_KEYS = ("id", "tag_name", "name", "body", "draft", "prerelease",
                "target_commitish", "created_at", "published_at", "updated_at")


def release_snapshot(data):
    rows = data.get("assets", [])
    require(isinstance(rows, list) and len(rows) == len(FILES)
            and {r.get("name") for r in rows} == FILES, "Channel file inventory")
    for a in rows:
        require(positive(a.get("id")) and positive(a.get("size"))
                and a["size"] <= LIMITS[a["name"]] and a.get("state") == "uploaded"
                and isinstance(a.get("digest"), str)
                and a["digest"].startswith("sha256:") and valid_sha(a["digest"][7:]),
                "Channel asset identity")
    require(len({a["id"] for a in rows}) == len(FILES), "Channel duplicate asset IDs")
    return {**{k: data.get(k) for k in RELEASE_KEYS},
            "assets": sorted(({k: a.get(k) for k in ASSET_KEYS} for a in rows),
                             key=lambda a: a["name"])}


def check_plan(plan):
    require(isinstance(plan, dict) and set(plan) == PLAN_KEYS
            and plan["publish"] is False, "Read-only plan required")
    require(valid_sha(plan["branchSha"], 40) and positive(plan["prNumber"]), "Plan identity")
    for tag in ("fastArchive", "deliveryArchive", "backupArchive"):
        a = plan[tag]
        require(isinstance(a, dict) and set(a) == {"id", "name", "size", "sha256"}
                and positive(a["id"]) and positive(a["size"])
                and a["size"] <= 64*1024*1024 and valid_sha(a["sha256"])
                and isinstance(a["name"], str), "Archive pin: " + tag)
    q = plan["receipt"]
    c = q["candidate"]
    require(valid_sha(c["sourceSha"], 40), "Source SHA")
    for tag, rid, version, prerelease, hashes in (
        ("preview", q["previewId"], c["version"], True, q["candidateHashes"]),
        ("stable", q["stableId"], q["baselineVersion"], False, q["stableHashes"]),
    ):
        r = plan[tag]
        require(same(release_snapshot(r), r), "Noncanonical channel snapshot")
        require(r["id"] == rid and r["tag_name"] == ("preview" if prerelease else "latest")
                and r["name"] == f'drmBuildManager {"Preview" if prerelease else "Stable"} v{version}'
                and r["draft"] is False and r["prerelease"] is prerelease,
                "Channel pin identity")
        require({a["name"]: a["digest"][7:] for a in r["assets"]} == hashes, "Channel pin hashes")
    require(isinstance(plan["changed"], list) and len(set(plan["changed"])) == len(plan["changed"])
            and set(plan["changed"]) <= set(PATHS) and "drmbuildmanager.exe" in plan["changed"],
            "Changed file pin")
    require(plan["fastArchive"]["id"] == c["artifactId"]
            and plan["backupArchive"]["id"] == q["backupArtifactId"]
            and plan["backupArchive"]["sha256"] == q["backupArchiveSha256"]
            and plan["deliveryArchive"]["sha256"] == q["deliveryArchiveSha256"],
            "Archive role pin")
    require(len({plan[k]["id"] for k in ("fastArchive","deliveryArchive","backupArchive")}) == 3,
            "Distinct archive roles")


def cas(api, plan):
    c = plan["receipt"]["candidate"]
    require(api("git/ref/heads/main")["object"]["sha"] == c["sourceSha"], "Main CAS moved")
    require(api("git/ref/heads/" + BRANCH)["object"]["sha"] == plan["branchSha"], "Stable branch CAS moved")
    for tag in ("preview", "stable"):
        ref = "preview" if tag == "preview" else "latest"
        require(same(release_snapshot(api("releases/tags/" + ref)), plan[tag]), "Channel CAS moved: " + tag)
    require(api("releases/latest")["id"] == plan["stable"]["id"], "Latest release identity moved")


def run(api, run_id, source, workflow, workflow_id, event, branch, expected_jobs, skipped=()):
    require(positive(run_id), "Invalid run identifier")
    r = api(f"actions/runs/{run_id}")
    keys = ("id","head_sha","path","workflow_id","event","head_branch","run_attempt","status","conclusion")
    require(same([r.get(k) for k in keys],
                 [run_id,source,workflow,workflow_id,event,branch,1,"completed","success"]),
            f"Run provenance: {run_id}")
    for k in ("repository", "head_repository"):
        require(r.get(k, {}).get("id") == REPO_ID and r[k].get("full_name") == REPO, "Run repository mismatch")
    for k in ("actor", "triggering_actor"):
        require(r.get(k, {}).get("login") == OWNER, "Run owner mismatch")
    result = api(f"actions/runs/{run_id}/jobs?per_page=100")
    jobs = result["jobs"]
    require(result["total_count"] == len(jobs) == len(expected_jobs) + len(skipped)
            and {j["name"] for j in jobs} == set(expected_jobs) | set(skipped), "Job inventory mismatch")
    for job in jobs:
        name = job["name"]
        expected = "skipped" if name in skipped else "success"
        require(same([job.get(k) for k in ("run_id","run_attempt","head_sha","status","conclusion")],
                     [run_id,1,source,"completed",expected]), "Job provenance: " + name)
        for step in expected_jobs.get(name, ()):
            rows = [s for s in job.get("steps", []) if s["name"] == step]
            require(len(rows) == 1 and rows[0].get("status") == "completed"
                    and rows[0].get("conclusion") == "success", "Missing successful step: " + step)


def artifact(api, run_id, branch, source, pin, expected_name):
    result = api(f"actions/runs/{run_id}/artifacts?per_page=100")
    require(result["total_count"] == len(result["artifacts"]), "Incomplete artifact inventory")
    require(pin["name"] == expected_name, "Artifact role name mismatch")
    rows = [a for a in result["artifacts"] if a["id"] == pin["id"] or a["name"] == expected_name]
    require(len(rows) == 1, "Ambiguous artifact role")
    a = rows[0]
    require(same([a.get(k) for k in ("id","name","size_in_bytes","digest","expired")],
                 [pin["id"],pin["name"],pin["size"],"sha256:" + pin["sha256"],False]), "Artifact pin mismatch")
    require(same(a.get("workflow_run"),
                 {"id":run_id,"repository_id":REPO_ID,"head_repository_id":REPO_ID,
                  "head_branch":branch,"head_sha":source}), "Artifact provenance")


def provenance(api, plan):
    q = plan["receipt"]
    c = q["candidate"]
    source = c["sourceSha"]
    pr = api(f'pulls/{plan["prNumber"]}')
    require(pr.get("merged") is True and pr.get("state") == "closed"
            and pr.get("merge_commit_sha") == source and pr["head"]["sha"] == source
            and pr["base"]["ref"] == "main" and pr["head"]["repo"]["id"] == REPO_ID
            and pr["base"]["repo"]["id"] == REPO_ID and pr["user"]["login"] == OWNER,
            "Owner PR merge/source provenance")
    branch = pr["head"]["ref"]
    commit = api("git/commits/" + source)
    require(commit.get("sha") == source and valid_sha(commit["tree"]["sha"],40), "Source tree provenance")
    tree = api("git/trees/" + commit["tree"]["sha"])
    require(tree.get("truncated") is False and tree.get("sha") == commit["tree"]["sha"], "Source tree incomplete")
    builder = [t for t in tree["tree"] if t["path"] == "portable-next" and t["type"] == "tree"]
    require(len(builder) == 1 and valid_sha(builder[0]["sha"],40), "Builder tree missing")
    run(api,c["fastRun"],source,FAST,FAST_ID,"pull_request",branch,{"fast":FAST_STEPS})
    run(api,c["mainFastRun"],source,FAST,FAST_ID,"push","main",{"fast":FAST_STEPS})
    run(api,q["deliveryRun"],source,DELIVERY,DELIVERY_ID,"workflow_dispatch","main",
        DELIVERY_JOBS,("Recover failed protected Preview delivery",))
    artifact(api,c["fastRun"],branch,source,plan["fastArchive"],"builder-release-exe-" + builder[0]["sha"])
    artifact(api,q["deliveryRun"],"main",source,plan["deliveryArchive"],"protected-preview-delivery-evidence")
    artifact(api,q["deliveryRun"],"main",source,plan["backupArchive"],"protected-preview-recovery-bundle")


def get_archive(download,pin,dest):
    data = download(f'actions/artifacts/{pin["id"]}/zip', pin["size"])
    require(len(data) == pin["size"] and sha(data) == pin["sha256"], "Downloaded archive pin mismatch")
    dest.write_bytes(data)


def channel_bytes(download, snapshot, hashes, version, source=None):
    files = {}
    for a in snapshot["assets"]:
        b = download(f'releases/assets/{a["id"]}',a["size"])
        require(len(b) == a["size"] and sha(b) == a["digest"][7:], "Public asset bytes mismatch: " + a["name"])
        files[a["name"]] = b
    verify_manifest(files,hashes,version,source)
    return files


def preflight(api, download, plan):
    check_plan(plan)
    cas(api,plan)
    provenance(api,plan)
    q = plan["receipt"]
    c = q["candidate"]
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        for role in ("fastArchive","deliveryArchive","backupArchive"):
            get_archive(download,plan[role],root/role)
        fast = checked_zip(root/"fastArchive",plan["fastArchive"]["sha256"],
                           {"drmbuildmanager.exe","sha256.txt"},64*1024*1024,
                           lambda n: LIMITS[n] if n in LIMITS else 1024)
        require(sha(fast["drmbuildmanager.exe"]) == c["exeSha"]
                and fast["sha256.txt"].decode("utf-8-sig").strip().lower() == c["exeSha"],
                "Fast EXE identity mismatch")
        result = verify(root/"deliveryArchive",root/"backupArchive",q)
    require(same(sorted(plan["changed"]), result["changed"]), "Unexpected changed files")
    candidate = channel_bytes(download,plan["preview"],q["candidateHashes"],c["version"],c["sourceSha"])
    channel_bytes(download,plan["stable"],q["stableHashes"],q["baselineVersion"])
    require(candidate["drmbuildmanager.exe"] == fast["drmbuildmanager.exe"], "Published EXE differs from accepted Fast")
    provenance(api,plan)
    cas(api,plan)
    return {**result, "publicationAllowed":False, "liveProvenance":True,
            "channelCas":True,"publicBytes":True,"builderCompilations":0,"studioCompilations":0}


def gh_get(path, raw=False, max_size=64*1024*1024):
    # This command can only GET from the fixed repository.
    cmd = ["gh","api","--method","GET",f"repos/{REPO}/{path}"]
    if raw:
        cmd += ["--header","Accept: application/octet-stream"]
    result = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            timeout=120, check=False)
    require(result.returncode == 0 and len(result.stdout)<=max_size, "GitHub GET failed: " + path)
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan",required=True,type=Path)
    args = parser.parse_args()
    plan = read_json(args.plan.read_bytes())
    print(json.dumps(preflight(lambda p: read_json(gh_get(p)),
                               lambda p,s: gh_get(p,True,s),plan),sort_keys=True))


if __name__ == "__main__":
    main()
