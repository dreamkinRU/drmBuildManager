"""One fixed recovery delivery; PR plan is read-only, writes require owner activation."""
import argparse
import json
import os
import re
import shutil
from pathlib import Path
from urllib.parse import quote

import recovery_preview_0143 as pre
from protected_preview import (
    Gate, GitHub, LIMITS, NAMES, REPO, digest, file_hashes, manifest,
    positive, read_file, require, sha,
)

PREFLIGHT_SHA = "439eb820d15fc0e082b7401fa676a88dc55cdc67"
PREFLIGHT_PR = 154
PREFLIGHT_RUN = 53305646355
EVIDENCE_ID = 18468631859
EVIDENCE_SHA = "927a3b0762b9e4c79d34d10ce03176da3c17c12cb187fa6c0cfe0058a9fb82ed"
EVIDENCE_NAME = "recovery-preview-0143-read-only-evidence"
# The owner squash-merged #155. Bind its exact tree separately from the
# already-tested source; never reinterpret the candidate as built at Develop.
DEVELOP_SHA = "e9b1c7843de696c2aa4a626c3b4ea6b17393105f"
DEVELOP_TREE = "e357ef99723e7fe3cdce9b7fc3e89bbd7b7b7f96"
OLD_GATE_SHA = "4d9670d8507f80e20d7d298077a95626c1613665"
OLD_PLAN_RUN = 53308901955
BRANCH = "feature/recovery-preview-0143-rebind"
WORKFLOW = ".github/workflows/recovery-preview-0143-delivery.yml"
PLAN_NAME = "recovery-preview-0143-transaction-plan"
PUBLISH_LABEL = "publish-recovery-preview-0143"
RECOVER_LABEL = "recover-recovery-preview-0143"
FILES = {
    WORKFLOW, "tools/release/recovery_preview_0143_delivery.py",
    "tests/packaging/test_recovery_preview_0143_delivery.py",
    "docs/recovery-preview-0143-delivery.md",
}


def scope(repo, head, c):
    require(pre.git(repo, "rev-parse", "HEAD") == head, "Checkout mismatch")
    require(pre.git(repo, "rev-list", "--parents", "-n", "1", head).split() == [head, DEVELOP_SHA],
            "Rebind must be one direct child of pinned Develop")
    require(pre.git(repo, "rev-list", "--parents", "-n", "1", DEVELOP_SHA).split()
            == [DEVELOP_SHA, c["source"]], "Develop squash parent mismatch")
    require(pre.git(repo, "rev-parse", DEVELOP_SHA + "^{tree}") == DEVELOP_TREE,
            "Merged gate tree mismatch")
    require(pre.git(repo, "rev-parse", "HEAD:portable-next") == c["builderTree"], "Builder tree changed")
    changes = pre.git(repo, "diff", "--name-status", "--no-renames", DEVELOP_SHA, head).splitlines()
    require(len(changes) == len(FILES) and set(changes) == {"M\t" + p for p in FILES},
            "Delivery-only scope mismatch")
    require(not pre.git(repo, "status", "--porcelain", "--untracked-files=no"), "Checkout dirty")


def authorization(pr, mode, head):
    if mode == "plan":
        require(pr["draft"] is True, "Plan requires Draft PR")
        return None
    require(pr["draft"] is False, "No writes from Draft")
    label = PUBLISH_LABEL if mode == "publish" else RECOVER_LABEL
    require(label in {x["name"] for x in pr["labels"]}, "Explicit activation label required")
    # Approval is tied to exact gate HEAD and independently read-back plan artifact.
    # Recovery additionally names an exact failed publication run.
    verb = "PUBLISH" if mode == "publish" else "RECOVER"
    suffix = r" ([1-9][0-9]*)" if mode == "recover" else ""
    pattern = (rf"DBM-APPROVAL: {verb} preview-0\.1\.43 {head} "
               rf"([1-9][0-9]*):([0-9a-f]{{64}})" + suffix)
    lines = [line for line in (pr["body"] or "").splitlines()
             if line.startswith(f"DBM-APPROVAL: {verb} ")]
    require(len(lines) == 1, "Exactly one explicit approval line required")
    m = re.fullmatch(pattern, lines[0])
    require(m is not None, "Approval HEAD/plan/failed run mismatch")
    return (positive(m[1]), sha(m[2]), positive(m[3]) if mode == "recover" else None)


def context(gate, env, event, mode, repo, c):
    require(env.get("GITHUB_REPOSITORY") == REPO and env.get("GITHUB_EVENT_NAME") == "pull_request"
            and env.get("GITHUB_ACTOR") == pre.OWNER and env.get("GITHUB_TRIGGERING_ACTOR") == pre.OWNER
            and env.get("GITHUB_RUN_ATTEMPT") == "1", "Owner first-attempt PR required")
    n, head = positive(event["number"]), sha(event["pull_request"]["head"]["sha"], 40)
    require(env.get("GITHUB_REF") == f"refs/pull/{n}/merge", "Unexpected PR ref")
    if mode == "plan":
        require(event["action"] in ("opened", "synchronize", "reopened"), "Plan event required")
    else:
        label = PUBLISH_LABEL if mode == "publish" else RECOVER_LABEL
        require(event["action"] == "labeled" and event["label"]["name"] == label,
                "Explicit owner label event required")
    def check(pr):
        require(pr["number"] == n and pr["state"] == "open" and pr["user"]["login"] == pre.OWNER
                and pr["base"]["repo"]["full_name"] == REPO and pr["base"]["ref"] == "develop"
                and pr["base"]["sha"] == DEVELOP_SHA and pr["head"]["repo"]["full_name"] == REPO
                and pr["head"]["ref"] == BRANCH and pr["head"]["sha"] == head, "Delivery PR identity changed")
        return authorization(pr, mode, head)
    approved = check(event["pull_request"])
    require(check(gate.call(f"/pulls/{n}")) == approved, "Approval changed")
    scope(repo, head, c)
    check_refs(gate, n, head, c)
    return n, head, approved


def check_refs(gate, n, head, c):
    for branch, expected in (("main", c["main"]), ("develop", DEVELOP_SHA)):
        got = gate.call("/git/ref/heads/" + branch)["object"]
        require(got["type"] == "commit" and got["sha"] == expected, f"Ref moved: {branch}")
    for number, accepted, merged in ((c["acceptedPr"], c["source"], c["source"]),
                                     (155, OLD_GATE_SHA, DEVELOP_SHA)):
        pr = gate.call(f"/pulls/{number}")
        require(pr["number"] == number and pr["state"] == "closed" and pr["merged"] is True
                and pr["merge_commit_sha"] == merged and pr["head"]["sha"] == accepted
                and pr["head"]["repo"]["full_name"] == REPO
                and pr["base"]["repo"]["full_name"] == REPO and pr["base"]["ref"] == "develop",
                f"Accepted PR integration mismatch: {number}")
    # Historic evidence is tied to immutable SHA/run/artifact, not the old
    # PR's mutable open/base status after the owner has integrated its tree.
    old = gate.call(f"/git/commits/{OLD_GATE_SHA}")
    require(old["sha"] == OLD_GATE_SHA and old["tree"]["sha"] == DEVELOP_TREE
            and [p["sha"] for p in old["parents"]] == [PREFLIGHT_SHA],
            "Original delivery tree mismatch")
    ref = gate.call("/git/ref/heads/" + quote(BRANCH, safe="/"))["object"]
    pr = gate.call(f"/pulls/{n}")
    require(ref["type"] == "commit" and ref["sha"] == head
            and pr["state"] == "open" and pr["head"]["sha"] == head
            and pr["base"]["sha"] == DEVELOP_SHA, "Delivery ref/PR moved")


def proof_run(gate, run, path, branch, head, success=True):
    r = gate.run(run, path, head, require_success=success)
    require(r["id"] == run and r["event"] == "pull_request" and r["run_attempt"] == 1
            and r["head_branch"] == branch and r["actor"]["login"] == pre.OWNER
            and r["triggering_actor"]["login"] == pre.OWNER, "Proof run provenance mismatch")
    return r


def load_evidence(gate, c):
    proof_run(gate, PREFLIGHT_RUN, ".github/workflows/recovery-preview-0143-preflight.yml",
              pre.BRANCH, PREFLIGHT_SHA)
    j = pre.jobs(gate, PREFLIGHT_RUN)["preflight"]
    require(pre.successful(j, {"Addressed offline regression",
                              "Verify live refs, artifacts and channel snapshots (GET only)",
                              "Preserve verification evidence (not a publish authorization)"}),
            "Read-only preflight steps missing")
    a = gate.artifact(EVIDENCE_ID, PREFLIGHT_RUN, EVIDENCE_NAME, EVIDENCE_SHA)
    require(a["workflow_run"]["head_sha"] == PREFLIGHT_SHA, "Evidence artifact source mismatch")
    expected = {"receipt.json": 1_000_000, "fast/sha256.txt": 1024, "fast/" + NAMES[0]: LIMITS[NAMES[0]]}
    for folder in ("candidate", "preview", "stable"):
        expected.update({f"{folder}/{n}": LIMITS[n] for n in NAMES})
    dest = gate.root / "source-evidence"
    gate.download_zip(a, EVIDENCE_SHA, dest, expected, 70_000_000)
    r = json.loads((dest / "receipt.json").read_text(encoding="utf-8"))
    require(r["schema"] == "dbm-recovery-preview-0143-read-only-v1" and r["status"] == "PASS"
            and r["releaseAuthorized"] is False and r["publication"] == "NOT_RUN"
            and r["physicalAcceptance"] == "NOT_RUN" and r["builderCompilations"] == r["studioCompilations"] == 0
            and r["gateSha"] == PREFLIGHT_SHA and r["gatePr"] == PREFLIGHT_PR and r["gateRun"] == PREFLIGHT_RUN
            and r["source"] == c["source"] and r["version"] == c["version"]
            and r["fast"] == c["fast"] and r["production"] == c["production"]
            and r["candidateHashes"] == c["candidateHashes"], "Evidence receipt mismatch")
    require(file_hashes(dest / "candidate") == c["candidateHashes"], "Evidence candidate hashes mismatch")
    exe = read_file(dest / "candidate", NAMES[0])
    require(len(exe) == c["exeBytes"] and exe == read_file(dest / "fast", NAMES[0])
            and digest(exe) == (dest / "fast" / "sha256.txt").read_text(encoding="utf-8-sig").strip().lower(),
            "Evidence Fast EXE mismatch")
    manifest(dest / "candidate", c["version"], c["source"])
    for key in ("preview", "stable"):
        ch = c["channels"][key]
        require(r["channels"][key] == {"metadata": ch["meta"], "assets": ch["assets"]}
                and file_hashes(dest / key) == gate.hashes_of(ch["assets"]), "Evidence channel mismatch")
        manifest(dest / key, ch["version"], ch["source"])
    gate.bundle.mkdir()
    for folder, name in (("candidate", "candidate"), ("preview", "previous"), ("stable", "stable")):
        shutil.copytree(dest / folder, gate.bundle / name)


def state(gate, c, producer):
    return {"schema": 1, "producerRun": producer, "producerAttempt": 1, "operation": "publish",
            "candidate": {"sourceSha": c["source"], "version": c["version"], "fastRun": c["fast"]["run"],
                          "exeSha": c["candidateHashes"][NAMES[0]],
                          "previousManifest": c["channels"]["preview"]["assets"]["update.json"]["sha256"]},
            "preview": c["channels"]["preview"]["meta"], "stable": c["channels"]["stable"]["meta"],
            "previewAssets": c["channels"]["preview"]["assets"], "stableAssets": c["channels"]["stable"]["assets"],
            "candidateHashes": c["candidateHashes"]}


def plan_receipt(c, n, head, run):
    return {"schema": "dbm-recovery-preview-0143-transaction-plan-v1", "status": "PASS",
            "publishAuthorized": False, "publication": "NOT_RUN", "physicalAcceptance": "NOT_RUN",
            "gatePr": n, "gateSha": head, "gateRun": run, "source": c["source"], "version": c["version"],
            "develop": DEVELOP_SHA, "developTree": DEVELOP_TREE, "mergedGate": OLD_GATE_SHA,
            "evidenceId": EVIDENCE_ID, "evidenceSha": EVIDENCE_SHA, "candidateHashes": c["candidateHashes"],
            "preview": c["channels"]["preview"], "stable": c["channels"]["stable"],
            "builderCompilations": 0, "studioCompilations": 0}


def verify_plan(gate, c, n, head, approved):
    aid, expected, _ = approved
    a = gate.call(f"/actions/artifacts/{aid}")
    run = positive(a["workflow_run"]["id"])
    proof_run(gate, run, WORKFLOW, BRANCH, head)
    a = gate.artifact(aid, run, PLAN_NAME, expected)
    require(a["workflow_run"]["head_sha"] == head, "Plan artifact SHA mismatch")
    require(pre.successful(pre.jobs(gate, run)["plan"], {"Read-only transaction plan", "Upload plan receipt"}),
            "Plan gates missing")
    gate.download_zip(a, expected, gate.root / "approved-plan", {"plan.json": 1_000_000}, 2_000_000)
    receipt = json.loads((gate.root / "approved-plan" / "plan.json").read_text(encoding="utf-8"))
    require(receipt == plan_receipt(c, n, head, run), "Plan receipt mismatch")


def prior_gate_unused(gate):
    rows = gate.call(f"/actions/workflows/{quote(WORKFLOW.rsplit('/',1)[1])}/runs?head_sha={OLD_GATE_SHA}&per_page=100")
    runs = rows["workflow_runs"]
    require(rows["total_count"] == len(runs) < 100 and OLD_PLAN_RUN in {r["id"] for r in runs},
            "Incomplete original delivery history")
    for run in runs:
        j = pre.jobs(gate, run["id"]).get("publish")
        require(j is not None and j["conclusion"] == "skipped",
                "Original publication already attempted or history incomplete")


def publish_once(gate, head, current):
    rows = gate.call(f"/actions/workflows/{quote(WORKFLOW.rsplit('/',1)[1])}/runs?head_sha={head}&per_page=100")
    runs = rows["workflow_runs"]
    require(rows["total_count"] == len(runs) < 100 and current in {r["id"] for r in runs},
            "Incomplete delivery run history")
    for run in runs:
        if run["id"] != current:
            j = pre.jobs(gate, run["id"]).get("publish")
            require(j is None or j["conclusion"] == "skipped", "One-shot publication already attempted")


class Delivery(Gate):
    """Reuse existing transaction primitives with an additional write allowlist."""
    def __init__(self, api, root, env, mode):
        super().__init__(api, root, env)
        self.mode = mode
        self.s = None
        self.probe_id = None
        self.probe_tag = f"preview-rollback-probe-{env['GITHUB_RUN_ID']}-{env['GITHUB_RUN_ATTEMPT']}"

    def owned_release(self, rid):
        s = self.s
        if rid == s["preview"]["id"]:
            require(self.recovery_state(s), "No owned public transaction")
        else:
            require(rid == self.probe_id and self.mode == "publish", "Not owned draft")
            rel = self.read_release(rid)
            require(rel["id"] == rid and rel["draft"] and rel["prerelease"]
                    and rel["tag_name"] == self.probe_tag, "Probe ownership changed")
        return self.read_release(rid)

    def call(self, path, method="GET", body=None, **kw):
        if method == "GET":
            require(body is None, "GET body forbidden")
            return super().call(path, method, **kw)
        require(self.mode in ("publish", "recover") and self.s is not None, "Write gate inactive")
        s = self.s
        rid = s["preview"]["id"]
        if path == "/releases" and method == "POST":
            require(self.mode == "publish" and self.probe_id is None and body == {
                "tag_name": self.probe_tag, "target_commitish": s["candidate"]["sourceSha"],
                "name": "Private rollback rehearsal", "draft": True, "prerelease": True,
                "make_latest": "false"}, "Only own private probe creation permitted")
            result = super().call(path, method, body, **kw)
            require(result["id"] not in (rid, s["stable"]["id"]) and result["draft"]
                    and result["prerelease"] and result["tag_name"] == self.probe_tag, "Probe identity mismatch")
            self.probe_id = positive(result["id"])
            return result
        if path == f"/releases/{rid}" and method == "PATCH":
            if body == self.pending_meta(s):
                require(self.mode == "publish" and self.marker.exists(), "No local publication marker")
                self.check_unchanged(s)
            elif body == self.publication_meta(s):
                require(self.mode == "publish" and self.recovery_state(s)
                        and self.hashes_of(self.fingerprint(rid)) == s["candidateHashes"],
                        "Candidate not complete")
            elif body == self.metadata(s["preview"]):
                require(self.recovery_state(s)
                        and self.hashes_of(self.fingerprint(rid)) == self.hashes_of(s["previewAssets"]),
                        "Restoration not complete")
            else:
                raise RuntimeError("Unexpected release metadata write")
            return super().call(path, method, body, **kw)
        if self.probe_id and path == f"/releases/{self.probe_id}" and method == "DELETE":
            self.owned_release(self.probe_id)
            return super().call(path, method, body, **kw)
        # Match a specific current asset ID or exact upload endpoint, on the
        # owned Preview/probe only. Stable and arbitrary Git refs are excluded.
        targets = [self.probe_id] if self.probe_id else []
        # Probe is removed before public mutation; don't resolve an absent
        # probe or unowned Preview unless the request is for that target.
        if self.marker.exists() or self.mode == "recover":
            targets.append(rid)
        for target in targets:
            rel = self.owned_release(target)
            rows = self.assets(target)
            for name in NAMES:
                a = rows.get(name)
                if method == "DELETE" and a and path == f"/releases/assets/{a['id']}":
                    require(body is None, "Unexpected delete body")
                    return super().call(path, method, **kw)
                url = rel["upload_url"].split("{")[0] + "?name=" + quote(name)
                if method == "POST" and path == url:
                    allowed = [read_file(self.bundle / "previous", name)]
                    if self.mode == "publish":
                        allowed.append(read_file(self.bundle / "candidate", name))
                    require(a is None and isinstance(body, bytes) and body in allowed,
                            "Unexpected asset upload")
                    return super().call(path, method, body, **kw)
        raise RuntimeError("Mutation outside owned Preview/probe")

    def probe(self, s):
        try:
            super().probe(s)
        finally:
            # Successful base probe has deleted its draft. On error do not
            # delete unrelated resources; retain the private probe for review.
            self.probe_id = None


def fresh(gate, n, head, c):
    check_refs(gate, n, head, c)
    prior_gate_unused(gate)
    pre.verify_ci(gate, c)
    pre.verify_artifact(gate, c["fast"], c)
    pre.verify_artifact(gate, c["production"], c)


def publish(gate, c, n, head, run, check_approval):
    s = state(gate, c, run)
    gate.verify_bundle(s)
    gate.check_unchanged(s)
    gate.snapshot(s["preview"]["id"], gate.root / "pre-publication", gate.hashes_of(s["previewAssets"]))
    gate.check_stable(s, download=True)
    gate.s = s
    gate.state_path.write_text(json.dumps(s, indent=2), encoding="utf-8")
    gate.probe(s)
    fresh(gate, n, head, c)
    check_approval()
    gate.check_unchanged(s)
    # Durable original backup is the exact read-back PREFLIGHT artifact.
    gate.marker.write_text(json.dumps({"producerRun": run, "evidenceId": EVIDENCE_ID,
                                       "evidenceSha": EVIDENCE_SHA}), encoding="utf-8")
    rid = s["preview"]["id"]
    try:
        gate.call(f"/releases/{rid}", "PATCH", gate.pending_meta(s))
        gate.write_payload(s, rid, gate.bundle / "candidate")
        gate.call(f"/releases/{rid}", "PATCH", gate.publication_meta(s))
        gate.snapshot(rid, gate.root / "published-channel", s["candidateHashes"])
        gate.e2e(s)
        check_refs(gate, n, head, c)
        gate.snapshot(rid, gate.root / "published-final", s["candidateHashes"])
        gate.check_stable(s, download=True)
        require(gate.recovery_state(s), "Publication marker lost")
        final = gate.read_release(rid)
        expected = gate.publication_meta(s)
        require((final["name"], final["body"]) == (expected["name"], expected["body"]),
                "Final publication metadata mismatch")
        gate.save("recovery-delivery-result.json", {"pass": True, "version": c["version"],
                  "source": c["source"], "evidenceId": EVIDENCE_ID, "evidenceSha": EVIDENCE_SHA,
                  "candidateHashes": c["candidateHashes"], "physicalAcceptance": "NOT_RUN",
                  "builderCompilations": 0, "studioCompilations": 0})
        gate.marker.unlink()
    except BaseException as error:
        gate.save("recovery-delivery-failure.json", {"errorType": type(error).__name__,
                  "producerRun": run, "evidenceId": EVIDENCE_ID, "rollback": "STARTED"})
        gate.rollback(s)
        raise


def recover(gate, c, head, failed):
    r = proof_run(gate, failed, WORKFLOW, BRANCH, head, success=False)
    failed_states = {"failure", "cancelled", "timed_out"}
    job = pre.jobs(gate, failed)["publish"]
    steps = [step for step in job["steps"] if step["name"] == "One authorized transaction, rollback on failure"]
    require(r["status"] == "completed" and r["conclusion"] in failed_states
            and job["conclusion"] in failed_states and len(steps) == 1
            and steps[0]["conclusion"] in failed_states,
            "Recovery requires exact failed publication (not failed evidence upload)")
    s = state(gate, c, failed)
    gate.verify_bundle(s)
    gate.s = s
    gate.rollback(s)


def entry(mode, output, env, event, repo, c, api):
    output.mkdir()
    gate = Delivery(api, output, env, mode)
    gate.source = repo
    n, head, approved = context(gate, env, event, mode, repo, c)
    load_evidence(gate, c)
    fresh(gate, n, head, c)
    run = positive(env["GITHUB_RUN_ID"])
    if mode == "plan":
        s = state(gate, c, run)
        gate.verify_bundle(s)
        gate.check_unchanged(s)
        gate.snapshot(s["preview"]["id"], gate.root / "fresh-preview", gate.hashes_of(s["previewAssets"]))
        gate.snapshot(s["stable"]["id"], gate.root / "fresh-stable", gate.hashes_of(s["stableAssets"]))
        fresh(gate, n, head, c)
        gate.check_unchanged(s)
        gate.save("plan.json", plan_receipt(c, n, head, run))
        print("READ-ONLY TRANSACTION PLAN PASS")
        return
    verify_plan(gate, c, n, head, approved)
    if mode == "publish":
        publish_once(gate, head, run)
        def recheck():
            require(context(gate, env, event, mode, repo, c) == (n, head, approved), "Activation changed")
        publish(gate, c, n, head, run, recheck)
    else:
        recover(gate, c, head, approved[2])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["plan", "publish", "recover"])
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    require(not args.output.exists() and not args.output.is_symlink(), "Output exists")
    env = os.environ
    event = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    c = json.loads(pre.CONTRACT.read_text(encoding="utf-8"))
    api = GitHub(env["GH_TOKEN"], read_only=args.mode == "plan")
    entry(args.mode, args.output, env, event, Path(__file__).resolve().parents[2], c, api)


if __name__ == "__main__":
    main()
