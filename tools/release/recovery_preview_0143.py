"""Read-only, version-bound preflight. This module has no publication operation."""
import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path
from urllib.parse import quote

from protected_preview import (
    FAST_WORKFLOW, LIMITS, NAMES, REPO, REQUIRED_FAST, WORKFLOW,
    Gate, GitHub, digest, file_hashes, manifest,
    positive, read_file, require, sha,
)

OWNER = "dreamkinRU"
BRANCH = "feature/recovery-preview-0143-preflight"
PRODUCTION_WORKFLOW = ".github/workflows/studio-production.yml"
LIVE_SOURCE_BRANCH = "release/preview-0.1.43-recovery"
FILES = {
    ".github/workflows/recovery-preview-0143-preflight.yml",
    "docs/recovery-preview-0143-preflight.md",
    "tests/packaging/test_recovery_preview_0143.py",
    "tools/release/recovery_preview_0143.py",
    "tools/release/recovery_preview_0143_contract.json",
}
PRODUCTION_STEPS = {
    "Verify Fast checksum before execution",
    "Native GUI import and launch Studio Preview 745",
    "Build and launch actual Studio through GUI",
    "Verify five sequential production acceptance gates",
    "Bind generated Tauri permissions to the accepted target",
    "Stage and verify direct app update channel",
}

CONTRACT = Path(__file__).with_name("recovery_preview_0143_contract.json")


class GetOnly:
    """Independent guard around the existing bounded read-only transport."""
    def __init__(self, transport):
        self.transport = transport

    def request(self, path, method="GET", body=None, **kwargs):
        require(method == "GET" and body is None and path.startswith("/")
                and not path.startswith("//"), "Recovery preflight is GET-only")
        return self.transport.request(path, method="GET", **kwargs)


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()


def pr_number(env, event):
    require(env.get("GITHUB_REPOSITORY") == REPO
            and env.get("GITHUB_EVENT_NAME") == "pull_request"
            and env.get("GITHUB_ACTOR") == OWNER
            and env.get("GITHUB_TRIGGERING_ACTOR") == OWNER
            and env.get("GITHUB_RUN_ATTEMPT") == "1", "Owner first-attempt PR required")
    require(event["action"] in ("opened", "synchronize", "reopened"), "Unexpected event")
    pr = event["pull_request"]
    n = positive(event["number"])
    require(env.get("GITHUB_REF") == f"refs/pull/{n}/merge", "Unexpected PR ref")
    return n, sha(pr["head"]["sha"], 40)


def open_pr(pr, n, head, c):
    require(pr["number"] == n and pr["state"] == "open" and pr["draft"] is True
            and pr["user"]["login"] == OWNER
            and pr["base"]["repo"]["full_name"] == REPO
            and pr["base"]["ref"] == "develop" and pr["base"]["sha"] == c["source"]
            and pr["head"]["repo"]["full_name"] == REPO
            and pr["head"]["ref"] == BRANCH and pr["head"]["sha"] == head,
            "Recovery Draft PR identity changed")


def check_checkout(repo, head, c):
    require(git(repo, "rev-parse", "HEAD") == head, "Checkout mismatch")
    require(git(repo, "rev-list", "--parents", "-n", "1", head).split() == [head, c["source"]],
            "Preflight must be a single direct child of the accepted source")
    require(git(repo, "rev-parse", "HEAD:portable-next") == c["builderTree"],
            "Builder tree changed")
    changes = git(repo, "diff", "--name-status", "--no-renames", c["source"], head).splitlines()
    require(len(changes) == len(FILES) and set(changes) == {"A\t" + path for path in FILES},
            "Non-preflight changes found")
    require(not git(repo, "status", "--porcelain", "--untracked-files=no"), "Tracked checkout dirty")


def check_refs(gate, n, head, c):
    for branch, expected in (("main", c["main"]), ("develop", c["source"]), (BRANCH, head)):
        got = gate.call("/git/ref/heads/" + quote(branch, safe="/"))["object"]
        require(got["type"] == "commit" and got["sha"] == expected, f"Ref moved: {branch}")
    open_pr(gate.call(f"/pulls/{n}"), n, head, c)
    pr = gate.call(f"/pulls/{c['acceptedPr']}")
    require(pr["number"] == c["acceptedPr"] and pr["state"] == "closed" and pr["merged"] is True
            and pr["merge_commit_sha"] == c["source"] and pr["head"]["sha"] == c["source"]
            and pr["head"]["repo"]["full_name"] == REPO
            and pr["base"]["repo"]["full_name"] == REPO and pr["base"]["ref"] == "develop",
            "Accepted PR integration mismatch")


def accepted_run(gate, run_id, workflow, source, branch):
    r = gate.run(run_id, workflow, source)
    require(r["id"] == run_id and r["run_attempt"] == 1
            and r["event"] == "workflow_dispatch" and r["head_branch"] == branch
            and r["actor"]["login"] == OWNER and r["triggering_actor"]["login"] == OWNER,
            "Run identity changed")
    return r


def jobs(gate, run_id):
    j = gate.call(f"/actions/runs/{run_id}/jobs?filter=latest&per_page=100")
    require(j["total_count"] == len(j["jobs"]) < 100, "Incomplete jobs page")
    require(len({x["name"] for x in j["jobs"]}) == len(j["jobs"]), "Duplicate jobs")
    return {x["name"]: x for x in j["jobs"]}


def successful(job, required):
    return (job["conclusion"] == "success"
            and required.issubset({s["name"] for s in job["steps"] if s["conclusion"] == "success"}))


def verify_ci(gate, c):
    f, p = c["fast"], c["production"]
    accepted_run(gate, f["run"], FAST_WORKFLOW, c["source"], LIVE_SOURCE_BRANCH)
    accepted_run(gate, p["run"], PRODUCTION_WORKFLOW, c["source"], LIVE_SOURCE_BRANCH)
    accepted_run(gate, c["previousDeliveryRun"], WORKFLOW, c["main"], "main")
    fj, pj = jobs(gate, f["run"]), jobs(gate, p["run"])
    require(successful(fj["fast"], REQUIRED_FAST | {"Verify uploaded EXE and embedded version"}),
            "Missing full Fast gates")
    require(successful(pj["producer"], {"Find successful Fast artifact for this revision"})
            and successful(pj["portable (auto)"], PRODUCTION_STEPS), "Missing Production gates")
    require(all(pj[k]["conclusion"] == "skipped" for k in ("publish-preview", "retired-preview-publication")),
            "Production publication was not skipped")


def verify_artifact(gate, spec, c):
    a = gate.artifact(spec["artifact"], spec["run"], spec["name"], spec["archiveSha256"])
    require(a["workflow_run"]["head_sha"] == c["source"]
            and a["workflow_run"]["head_repository_id"] == a["workflow_run"]["repository_id"],
            "Artifact source/repository mismatch")
    rows = gate.call(f"/actions/runs/{spec['run']}/artifacts?name={quote(spec['name'])}&per_page=100")
    require(rows["total_count"] == len(rows["artifacts"]) < 100
            and [r["id"] for r in rows["artifacts"] if r["name"] == spec["name"] and not r["expired"]]
            == [spec["artifact"]], "Ambiguous or incomplete artifact list")
    return a


def verify_channels(gate, c, take_snapshots):
    result = {}
    for key, path, tag in (("preview", "/releases/tags/preview", "preview"),
                           ("stable", "/releases/latest", "latest")):
        expected = c["channels"][key]
        release = gate.call(path)
        gate.release_identity(release, tag, expected["meta"]["id"])
        require(gate.meta(release) == expected["meta"]
                and gate.fingerprint(release["id"]) == expected["assets"],
                f"Channel metadata/CAS changed: {key}")
        if take_snapshots:
            folder = gate.root / key
            gate.snapshot(release["id"], folder, gate.hashes_of(expected["assets"]))
            manifest(folder, expected["version"], expected["source"])
        result[key] = {"metadata": gate.meta(release), "assets": expected["assets"]}
    require(result["preview"]["metadata"]["id"] != result["stable"]["metadata"]["id"],
            "Release ID collision")
    return result


def preflight(transport, root, env, event, repo, c):
    # All requests, including those made by reused library helpers, go through
    # a GET-only adapter. No owner/publish/recover methods of Gate are called.
    gate = Gate(GetOnly(transport), root, env)
    n, head = pr_number(env, event)
    open_pr(event["pull_request"], n, head, c)
    check_checkout(repo, head, c)
    check_refs(gate, n, head, c)
    verify_ci(gate, c)
    a = verify_artifact(gate, c["fast"], c)
    b = verify_artifact(gate, c["production"], c)
    gate.download_zip(a, c["fast"]["archiveSha256"], root / "fast",
                      {NAMES[0]: LIMITS[NAMES[0]], "sha256.txt": 1024}, 25_000_000)
    gate.download_zip(b, c["production"]["archiveSha256"], root / "candidate",
                      LIMITS, 25_000_000)
    candidate = root / "candidate"
    exe = read_file(candidate, NAMES[0])
    require(len(exe) == c["exeBytes"] and exe == read_file(root / "fast", NAMES[0])
            and digest(exe) == c["candidateHashes"][NAMES[0]]
            and digest(exe) == (root / "fast" / "sha256.txt").read_text(
                encoding="utf-8-sig").strip().lower(), "Fast/Production EXE mismatch")
    require(file_hashes(candidate) == c["candidateHashes"], "Candidate fingerprint mismatch")
    manifest(candidate, c["version"], c["source"])
    channels = verify_channels(gate, c, True)
    # Detect movement during the potentially long downloads. This is evidence,
    # never authorization: a future transaction must perform its own fresh CAS.
    check_refs(gate, n, head, c)
    verify_ci(gate, c)
    verify_artifact(gate, c["fast"], c)
    verify_artifact(gate, c["production"], c)
    require(verify_channels(gate, c, False) == channels, "Channel changed during preflight")
    receipt = {"schema": "dbm-recovery-preview-0143-read-only-v1", "status": "PASS",
               "releaseAuthorized": False, "publication": "NOT_RUN",
               "physicalAcceptance": "NOT_RUN", "builderCompilations": 0,
               "studioCompilations": 0, "source": c["source"], "version": c["version"],
               "gateSha": head, "gatePr": n, "gateRun": positive(env["GITHUB_RUN_ID"]),
               "fast": c["fast"], "production": c["production"],
               "candidateHashes": c["candidateHashes"], "channels": channels}
    (root / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    require(not args.output.exists() and not args.output.is_symlink(), "Output already exists")
    env = os.environ
    # The only production entry point always loads the checked-in fixed contract.
    c = json.loads(CONTRACT.read_text(encoding="utf-8"))
    event = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    repo = Path(__file__).resolve().parents[2]
    with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        root = Path(tmp) / "preflight"
        root.mkdir()
        receipt = preflight(GitHub(env["GH_TOKEN"], read_only=True), root, env, event, repo, c)
        root.rename(args.output)
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
