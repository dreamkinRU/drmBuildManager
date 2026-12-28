"""One-off owner-approved Preview delivery. Never changes main or Stable."""
import hashlib, json, os, subprocess, sys
from pathlib import Path
from urllib.request import Request, urlopen
from urllib.parse import quote

REPO = "dreamkinRU/drmBuildManager"
SHA = "d70c12f704375a051e7c41ffad03bc6a6e75d248"
TREE = "243304a0889cb3963f29345f59ceb03375988ad6"
FAST = 52238688635
MAIN_FAST = 52248908967
ART = 18027391566
BACKUP = 17993444196
PREVIEW_ID = 491240609
STABLE_ID = 489324751
NAMES = ("drmbuildmanager.exe", "profile-drmbuildmanager.json", "profile-drmllmstudio.json", "update.json")
PROFILE = ("f11e7d65ba306ef9fffe45bb61310525c5a3c787e1ef82e874b88960a5f0aeda", "6223f31204a651bf1f92e835176e95ce6c83fd61c21a621a3669869161b2e60d")
OLD = dict(zip(NAMES, ("e6a14b3fda2894a2f0095d66933303c30c45412180219fabe179e00a19d1711e", *PROFILE, "97bbc1b97e4532af6239f9a89ccf2a4f45986e924ab61c4c3006672dacb50fcf")))
STABLE = dict(zip(NAMES, ("107742bddaeec57ea0a44e30c915d3ffa2404c77207d8a44a4d9f82b19a50cc2", *PROFILE, "042c494d711420ac0677af86944b96264ebefa6679406ba02e33a2f00b667e88")))
NEW_EXE = "08b9e803945b7e20455e51cec56d73e381e51597c2b6cdd75682b98103472a7c"
ROOT = Path.cwd()
SOURCE = ROOT / "source"
EVIDENCE = ROOT / "delivery-evidence"
EVIDENCE.mkdir(exist_ok=True)
TOKEN = os.environ["GH_TOKEN"]
API = f"https://api.github.com/repos/{REPO}"

def require(ok, message):
    if not ok:
        raise RuntimeError(message)

def request(path, method="GET", body=None, raw=False, mime="application/json"):
    url = path if path.startswith("https://") else API + path
    require(url.startswith(API + "/") or url.startswith(f"https://uploads.github.com/repos/{REPO}/"), "Unexpected API destination")
    data = body if isinstance(body, bytes) else (json.dumps(body).encode() if body is not None else None)
    req = Request(url, data=data, method=method)
    req.add_unredirected_header("Authorization", "Bearer " + TOKEN)
    req.add_header("Accept", "application/octet-stream" if raw else "application/vnd.github+json")
    req.add_header("X-GitHub-Api-Version", "2022-11-28")
    req.add_header("User-Agent", "drmBuildManager-release-gate")
    if data is not None:
        req.add_header("Content-Type", mime)
    with urlopen(req, timeout=90) as response:
        payload = response.read()
    return payload if raw else (json.loads(payload) if payload else None)

def read_release(rid):
    return request(f"/releases/{rid}")

def assets(rid):
    rows = request(f"/releases/{rid}/assets?per_page=100")
    result = {x["name"]: x for x in rows}
    require(len(rows) == len(result), "Duplicate release assets")
    return result

def digest(data):
    return hashlib.sha256(data).hexdigest()

def hashes(folder):
    return {n: digest((folder/n).read_bytes()) for n in NAMES}

def verify_manifest(folder, version, expected_sha=None):
    m = json.loads((folder/"update.json").read_text(encoding="utf-8-sig"))
    require(m["version"] == version, "Manifest version mismatch")
    if expected_sha:
        require(m["sourceSha"] == expected_sha, "Manifest source mismatch")
    rows = {x["asset"]: x for x in m["files"]}
    require(len(m["files"]) == len(rows) == 3 and set(rows) == set(NAMES[:-1]), "Manifest payload mismatch")
    for n, x in rows.items():
        b = (folder/n).read_bytes()
        require(x["sha256"].lower() == digest(b) and x["bytes"] == len(b), f"Invalid manifest asset: {n}")

def snapshot(rid, dest, expected):
    dest.mkdir(exist_ok=True)
    rows = assets(rid)
    require(set(rows) == set(NAMES), "Release asset set changed")
    for n in NAMES:
        a = rows[n]
        if a.get("digest"):
            require(a["digest"] == "sha256:" + expected[n], f"API digest mismatch {n}")
        b = request(f"/releases/assets/{a['id']}", raw=True)
        require(digest(b) == expected[n], f"Downloaded digest mismatch {n}")
        (dest/n).write_bytes(b)
    require(hashes(dest) == expected, "Snapshot mismatch")

def write_payload(rid, folder):
    require(rid != STABLE_ID, "Stable write forbidden")
    release = read_release(rid)
    require(release["prerelease"] and not release.get("immutable"), "Not a mutable prerelease")
    if rid == PREVIEW_ID:
        require(release["tag_name"] == "preview" and not release["draft"], "Unexpected Preview target")
    else:
        require(release["draft"] and release["tag_name"] == PROBE, "Unexpected probe target")
    current = assets(rid)
    require(set(current).issubset(NAMES), "Unexpected assets; refusing clobber")
    for n in NAMES:  # update.json last
        b = (folder/n).read_bytes()
        prev = current.get(n)
        if prev and prev.get("digest") == "sha256:" + digest(b):
            continue
        if prev:
            request(f"/releases/assets/{prev['id']}", "DELETE")
        upload = release["upload_url"].split("{")[0] + "?name=" + quote(n)
        r = request(upload, "POST", b, mime="application/octet-stream")
        require(r["name"] == n and r["size"] == len(b), f"Upload mismatch {n}")

def verify_main():
    ref = request("/git/ref/heads/main")
    require(ref["object"]["sha"] == SHA, "main moved")
    stable = request("/releases/latest")
    require(stable["id"] == STABLE_ID and stable["tag_name"] == "latest" and not stable["prerelease"] and not stable["draft"], "Stable changed")

def verify_provenance():
    require(os.environ["GITHUB_REPOSITORY"] == REPO and os.environ["GITHUB_ACTOR"] == "dreamkinRU", "Owner approval required")
    require(os.environ["GITHUB_REF"] == "refs/heads/release/preview-0129-protected", "Wrong delivery branch")
    require(subprocess.check_output(["git","rev-parse","HEAD"], cwd=SOURCE, text=True).strip() == SHA, "Wrong checkout")
    require(subprocess.check_output(["git","rev-parse","HEAD:portable-next"], cwd=SOURCE, text=True).strip() == TREE, "Wrong Builder tree")
    verify_main()
    for runid in (FAST, MAIN_FAST):
        r = request(f"/actions/runs/{runid}")
        require(r["conclusion"] == "success" and r["head_sha"] == SHA and r["head_repository"]["full_name"] == REPO and r["path"].split("@")[0] == ".github/workflows/portable-next.yml", f"Fast provenance {runid}")
    jobs = request(f"/actions/runs/{FAST}/jobs?filter=latest&per_page=100")["jobs"]
    required = {"Verify Builder before packaging","Test deterministic One Click Update and fixture isolation","Test native build engine and process supervisor","Test direct app update channel and helper contracts","Capture real GUI build, launch, event log and filled native window","Verify update power-loss recovery and lock serialization"}
    require(any(j["conclusion"] == "success" and required.issubset({s["name"] for s in j["steps"] if s["conclusion"] == "success"}) for j in jobs), "Missing accepted Fast gates")
    a = request(f"/actions/artifacts/{ART}")
    require(a["name"] == "builder-release-exe-"+TREE and not a["expired"] and a["workflow_run"]["id"] == FAST, "Artifact provenance")
    b = request(f"/actions/artifacts/{BACKUP}")
    require(not b["expired"] and b["workflow_run"]["id"] == 52153360950, "Backup unavailable")

def metadata(backup):
    return {"name":backup["name"], "body":backup["body"] or "", "prerelease":True, "draft":False,"make_latest":"false"}

def run_e2e(baseline, published):
    for mode, name in (("helper","preview-helper-evidence.json"),("stable-discovery","preview-update-evidence.json")):
        subprocess.run(["node","tests/native/preview-update-e2e.mjs",str(baseline),str(published),str(EVIDENCE/name),mode],cwd=SOURCE,check=True,timeout=300)
    r = json.loads((EVIDENCE/"preview-update-evidence.json").read_text(encoding="utf-8-sig"))
    require(all(r.get(k) for k in ("pass","stableDiscovery","explicitPreviewConsent","explicitPreviewCancellation","realButton","allSha256")) and r.get("consentEvidence",{}).get("attempted"), "Network E2E proof missing")

PROBE = "preview-rollback-probe-v0129-" + os.environ["GITHUB_RUN_ID"] + "-" + os.environ["GITHUB_RUN_ATTEMPT"]
BACKUP_DIR = ROOT/"previous-preview"
BASELINE = ROOT/"baseline-channel"
CANDIDATE = ROOT/"update-channel"
PUBLISHED = ROOT/"published-channel"
MARKER = ROOT/"public-mutation.json"

def rollback():
    prior = json.loads(MARKER.read_text())
    require(hashes(BACKUP_DIR) == OLD, "Backup corrupted")
    write_payload(PREVIEW_ID, BACKUP_DIR)
    request(f"/releases/{PREVIEW_ID}", "PATCH", metadata(prior))
    snapshot(PREVIEW_ID, ROOT/"restored-preview", OLD)
    verify_manifest(ROOT/"restored-preview", "0.1.28")
    snapshot(STABLE_ID, ROOT/"verified-stable", STABLE)
    require(request("/releases/latest")["id"] == STABLE_ID, "Stable latest changed")
    (EVIDENCE/"rollback.json").write_text(json.dumps({"pass":True,"version":"0.1.28","sha256":OLD},indent=2))
    MARKER.unlink()
    print("SERVER ROLLBACK PASS 4/4",flush=True)

def main():
    verify_provenance()
    prior = read_release(PREVIEW_ID)
    require(prior["tag_name"]=="preview" and prior["prerelease"] and not prior["draft"] and not prior.get("immutable"), "Preview identity")
    snapshot(PREVIEW_ID,BACKUP_DIR,OLD)
    verify_manifest(BACKUP_DIR,"0.1.28")
    snapshot(STABLE_ID,BASELINE,STABLE)
    verify_manifest(BASELINE,"0.1.27")
    candidate = hashes(CANDIDATE)
    require(candidate[NAMES[0]] == NEW_EXE and tuple(candidate[n] for n in NAMES[1:3]) == PROFILE,"Exact candidate mismatch")
    verify_manifest(CANDIDATE,"0.1.29",SHA)
    # Concurrent public changes are checked before the first mutation.
    probe = request("/releases","POST",{"tag_name":PROBE,"target_commitish":SHA,"name":"Rollback rehearsal (private draft)","draft":True,"prerelease":True,"make_latest":"false"})
    rid = probe["id"]
    require(rid not in (PREVIEW_ID,STABLE_ID) and probe["draft"] and probe["prerelease"], "Probe not private")
    write_payload(rid,BACKUP_DIR)
    snapshot(rid,ROOT/"probe-old",OLD)
    write_payload(rid,CANDIDATE)
    snapshot(rid,ROOT/"probe-new",candidate)
    write_payload(rid,BACKUP_DIR)
    snapshot(rid,ROOT/"probe-restored",OLD)
    verify_manifest(ROOT/"probe-restored","0.1.28")
    (EVIDENCE/"rollback-probe.json").write_text(json.dumps({"pass":True,"draftReleaseId":rid,"sha256":OLD,"candidate":candidate},indent=2))
    print("REMOTE DRAFT ROLLBACK PASS 4/4",flush=True)
    # Remove only this disposable draft, never any tag or other release.
    require(read_release(rid)["draft"],"Probe unexpectedly published")
    request(f"/releases/{rid}","DELETE")
    verify_main()
    now = read_release(PREVIEW_ID)
    require((now["updated_at"],now["name"],now["body"]) == (prior["updated_at"],prior["name"],prior["body"]), "Preview changed during gate")
    snapshot(PREVIEW_ID,ROOT/"pre-publication",OLD)
    snapshot(STABLE_ID,ROOT/"pre-stable",STABLE)
    MARKER.write_text(json.dumps(prior))
    try:
        write_payload(PREVIEW_ID,CANDIDATE)
        request(f"/releases/{PREVIEW_ID}","PATCH",{"name":"drmBuildManager Preview v0.1.29","body":f"Preview v0.1.29. Source SHA: {SHA}. Accepted Fast: {FAST}. Physical Windows 10 local preflight: 789 ms; cached profile: 1246 ms; 12/12 cache hits. Zero rebuild.","prerelease":True,"draft":False,"make_latest":"false"})
        snapshot(PREVIEW_ID,PUBLISHED,candidate)
        run_e2e(BASELINE,PUBLISHED)
        verify_main()
        snapshot(STABLE_ID,ROOT/"verified-stable",STABLE)
        (EVIDENCE/"release-gate.json").write_text(json.dumps({"pass":True,"sourceSha":SHA,"producerRun":FAST,"producerArtifact":ART,"mainFast":MAIN_FAST,"builderCompilations":0,"studioCompilations":0,"rollbackProbe":"PASS","sha256":candidate,"stableSha256":STABLE},indent=2))
        MARKER.unlink()
        print("PREVIEW 0.1.29 PASS; STABLE UNCHANGED",flush=True)
    except BaseException:
        rollback()
        raise

if __name__ == "__main__":
    if len(sys.argv)>1 and sys.argv[1]=="recover":
        if MARKER.exists():
            rollback()
    else:
        main()
