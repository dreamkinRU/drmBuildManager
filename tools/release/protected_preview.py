"""Owner-only, zero-rebuild Preview delivery with durable rollback."""
import argparse
import hashlib
import io
import stat
import zipfile
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path
from urllib.parse import quote, urlsplit
from urllib.request import Request, HTTPRedirectHandler, build_opener

REPO = "dreamkinRU/drmBuildManager"
API = f"https://api.github.com/repos/{REPO}"
WORKFLOW = ".github/workflows/protected-preview.yml"
FAST_WORKFLOW = ".github/workflows/portable-next.yml"
# Historical acceptance is usable ONLY for a read-only audit of the already
# published payload, and ONLY across this exact release-delivery scope.
DELIVERY_ONLY = {
    WORKFLOW, ".github/workflows/studio-production.yml",
    "docs/protected-preview-delivery.md", "tests/packaging/test_protected_preview.py",
    "tools/release/protected_preview.py",
}
BUNDLE_NAME = "protected-preview-recovery-bundle"
NAMES = ("drmbuildmanager.exe", "profile-drmbuildmanager.json", "profile-drmllmstudio.json", "update.json")
PATHS = dict(zip(NAMES[:-1], ("drmbuildmanager.exe", "profiles/drmbuildmanager/profile.json", "profiles/drmllmstudio/profile.json")))
LIMITS = dict(zip(NAMES, (20_000_000, 1_000_000, 1_000_000, 1_000_000)))
REQUIRED_FAST = {
    "Verify Builder before packaging",
    "Test deterministic One Click Update and fixture isolation",
    "Test native build engine and process supervisor",
    "Test direct app update channel and helper contracts",
    "Capture real GUI build, launch, event log and filled native window",
    "Verify update power-loss recovery and lock serialization",
}


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def sha(value, digits=64):
    require(isinstance(value, str) and re.fullmatch(rf"[0-9a-f]{{{digits}}}", value), f"Invalid {digits}-digit SHA")
    return value


def artifact_digest(value):
    require(isinstance(value, str), "Missing artifact digest")
    return sha(value.removeprefix("sha256:"))


def positive(value):
    require(re.fullmatch(r"[1-9][0-9]*", str(value)), "Invalid numeric ID")
    return int(value)


def version(value):
    require(isinstance(value, str) and re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", value), "Expected canonical x.y.z")
    return tuple(map(int, value.split(".")))


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_file(folder, name):
    p = folder / name
    require(p.is_file() and not p.is_symlink() and 0 < p.stat().st_size <= LIMITS[name], f"Invalid file: {name}")
    return p.read_bytes()


def file_hashes(folder):
    return {n: digest(read_file(folder, n)) for n in NAMES}


def manifest(folder, expected=None, source=None):
    m = json.loads(read_file(folder, "update.json").decode("utf-8-sig"))
    require(m["schemaVersion"] == 1, "Manifest schema")
    version(m["version"])
    sha(m["sourceSha"], 40)
    require(expected is None or m["version"] == expected, "Manifest version")
    require(source is None or m["sourceSha"] == source, "Manifest source")
    rows = {x["asset"]: x for x in m["files"]}
    require(len(m["files"]) == len(rows) == 3 and set(rows) == set(PATHS), "Manifest asset set")
    for n, x in rows.items():
        b = read_file(folder, n)
        require(x["path"] == PATHS[n] and x["bytes"] == len(b) and sha(x["sha256"].lower()) == digest(b), f"Manifest payload mismatch: {n}")
    return m


class SecureRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        target = urlsplit(newurl)
        require(req.get_method() == "GET" and target.scheme == "https"
                and target.hostname and target.username is None and target.password is None,
                "Unsafe HTTP redirect")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


class GitHub:
    def __init__(self, token, read_only=False):
        self.token, self.read_only = token, read_only

    def request(self, path, method="GET", body=None, raw=False, mime="application/json", max_bytes=25_000_000):
        require(not self.read_only or method == "GET", "Read-only mode forbids remote mutation")
        url = path if path.startswith("https://") else API + path
        require(url.startswith(API + "/") or url.startswith(f"https://uploads.github.com/repos/{REPO}/"), "Unexpected API destination")
        data = body if isinstance(body, bytes) else (json.dumps(body).encode() if body is not None else None)
        req = Request(url, data=data, method=method)
        # Do not forward the bearer token to a redirected CDN.
        req.add_unredirected_header("Authorization", "Bearer " + self.token)
        # Actions ZIP uses the REST media type to obtain a signed redirect.
        # Release asset GET instead requires octet-stream to select binary bytes.
        # "raw" controls response decoding, not the Actions endpoint's API media type.
        action_zip = re.fullmatch(re.escape(API) + r"/actions/artifacts/[1-9][0-9]*/zip", url)
        req.add_header("Accept", "application/octet-stream" if raw and not action_zip else "application/vnd.github+json")
        req.add_header("X-GitHub-Api-Version", "2022-11-28")
        req.add_header("User-Agent", "drmBuildManager-protected-preview")
        if data is not None:
            req.add_header("Content-Type", mime)
        with build_opener(SecureRedirect()).open(req, timeout=90) as response:
            require(not raw or response.status == 200, "Incomplete binary HTTP response")
            length = response.headers.get("Content-Length")
            if length is not None:
                require(re.fullmatch(r"[0-9]+", length), "Invalid HTTP Content-Length")
                require(int(length) <= max_bytes, "API response too large")
            payload = response.read(max_bytes + 1)
            require(length is None or len(payload) == int(length), "Incomplete HTTP response")
        require(len(payload) <= max_bytes, "API response too large")
        return payload if raw else (json.loads(payload) if payload else None)


class Gate:
    def __init__(self, api, root, env):
        self.api = api
        self.root = Path(root)
        self.env = env
        self.source = self.root / "source"
        self.bundle = self.root / "recovery-bundle"
        self.state_path = self.bundle / "state.json"
        self.marker = self.root / "public-mutation.json"
        self.evidence = self.root / "delivery-evidence"
        self.evidence.mkdir(exist_ok=True)

    def call(self, *args, **kwargs):
        return self.api.request(*args, **kwargs)

    def save(self, name, data):
        (self.evidence / name).write_text(json.dumps(data, indent=2), encoding="utf-8")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.source, text=True).strip()

    def owner(self,require_live=True):
        require(self.env["GITHUB_REPOSITORY"] == REPO and self.env["GITHUB_ACTOR"] == REPO.split("/")[0], "Owner required")
        require(self.env["GITHUB_EVENT_NAME"] == "workflow_dispatch" and self.env["GITHUB_REF"] == "refs/heads/main", "Manual dispatch on main required")
        require(self.env.get("GITHUB_TRIGGERING_ACTOR", self.env["GITHUB_ACTOR"]) == REPO.split("/")[0], "Owner rerun required")
        source = sha(self.env["GITHUB_SHA"], 40)
        require(self.git("rev-parse","HEAD")==source,"Checkout mismatch")
        if require_live:
            self.live_main(source)

    def live_main(self, source):
        require(self.call("/git/ref/heads/main")["object"]["sha"] == source, "main moved")
        require(self.git("rev-parse", "HEAD") == source, "Checkout mismatch")

    def input(self, name):
        return self.env.get("INPUT_" + name.upper(), "")

    def candidate_inputs(self):
        src = sha(self.input("source_sha"), 40)
        v = self.input("approved_version")
        version(v)
        require(src == self.env["GITHUB_SHA"] or self.input("operation") == "plan", "Source SHA must equal dispatched main")
        return {"sourceSha": src, "version": v, "fastRun": positive(self.input("accepted_fast_run")),
                "mainFastRun": positive(self.input("main_fast_run")), "artifactId": positive(self.input("accepted_artifact_id")),
                "exeSha": sha(self.input("expected_exe_sha256")), "previousManifest": sha(self.input("previous_manifest_sha256"))}

    def run(self, run_id, workflow, source=None, require_success=True):
        r = self.call(f"/actions/runs/{positive(run_id)}")
        require(r["path"].split("@")[0] == workflow and r["head_repository"]["full_name"] == REPO, "Run provenance mismatch")
        if source:
            require(r["head_sha"] == source, "Run source mismatch")
        if require_success:
            require(r["status"] == "completed" and r["conclusion"] == "success", "Run not accepted")
        return r

    def artifact(self, aid, run_id, name, expected_digest=None):
        a = self.call(f"/actions/artifacts/{positive(aid)}")
        require(a["id"] == aid and not a["expired"] and a["size_in_bytes"] > 0 and a["name"] == name, "Artifact identity/expiry")
        require(a["workflow_run"]["id"] == run_id, "Artifact run mismatch")
        actual = artifact_digest(a["digest"])
        if expected_digest:
            require(actual == artifact_digest(expected_digest), "Artifact digest mismatch")
        return a

    def provenance(self, c):
        self.owner()
        dispatch = self.env["GITHUB_SHA"]
        self.live_main(dispatch)
        if c["sourceSha"] != dispatch:
            require(self.input("operation") == "plan", "Historical source is plan-only")
            self.git("merge-base", "--is-ancestor", c["sourceSha"], dispatch)
            changed = set(self.git("diff", "--name-only", "--no-renames", c["sourceSha"], dispatch, "--").splitlines())
            require(changed and changed.issubset(DELIVERY_ONLY), "Historical source differs outside delivery-only scope")
        tree = sha(self.git("rev-parse", c["sourceSha"] + ":portable-next"), 40)
        require(self.git("rev-parse", "HEAD:portable-next") == tree, "Builder tree changed")
        name = "builder-release-exe-" + tree
        r = self.run(c["fastRun"], FAST_WORKFLOW, c["sourceSha"])
        require(r["event"] in ("pull_request", "push", "workflow_dispatch"), "Invalid Fast event")
        main = self.run(c["mainFastRun"], FAST_WORKFLOW, c["sourceSha"])
        require(main["event"] == "push" and main["head_branch"] == "main", "Main Fast must be push on main")
        jobs = self.call(f"/actions/runs/{c['fastRun']}/jobs?filter=latest&per_page=100")["jobs"]
        require(any(j["conclusion"] == "success" and REQUIRED_FAST.issubset({s["name"] for s in j["steps"] if s["conclusion"] == "success"}) for j in jobs), "Missing full Fast gates")
        a = self.artifact(c["artifactId"], c["fastRun"], name)
        rows = self.call(f"/actions/runs/{c['fastRun']}/artifacts?name={quote(name)}&per_page=100")["artifacts"]
        require([x["id"] for x in rows if x["name"] == name and not x["expired"]] == [a["id"]], "Ambiguous Fast artifact")
        return tree, name

    def download_zip(self, artifact, expected_digest, dest, expected, max_bytes):
        require(not dest.exists(), "Download directory already exists")
        aid = positive(artifact["id"])
        size = positive(artifact["size_in_bytes"])
        require(size <= max_bytes, "Artifact archive too large")
        b = self.call(f"/actions/artifacts/{aid}/zip", raw=True, max_bytes=max_bytes)
        require(len(b) == size and digest(b) == artifact_digest(expected_digest), "Downloaded archive SHA-256 mismatch")
        allowed_dirs = {n.rsplit("/", 1)[0] + "/" for n in expected if "/" in n}
        # Extract to a temporary sibling: even a CRC or filesystem failure must
        # not leave a partial directory that a subsequent attempt might trust.
        with zipfile.ZipFile(io.BytesIO(b)) as z:
            files = [x for x in z.infolist() if not x.is_dir()]
            dirs = [x.filename for x in z.infolist() if x.is_dir()]
            require(set(dirs).issubset(allowed_dirs), "Unexpected archive directory")
            require(len(files) == len(expected) and {x.filename for x in files} == set(expected), "Unexpected archive entries")
            for x in files:
                require(not stat.S_ISLNK(x.external_attr >> 16) and 0 < x.file_size <= expected[x.filename], "Unsafe ZIP entry")
            with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
                staging = Path(tmp) / "verified"
                staging.mkdir()
                for x in files:
                    output = staging / x.filename
                    output.parent.mkdir(parents=True, exist_ok=True)
                    output.write_bytes(z.read(x))
                staging.rename(dest)

    def download_fast(self, c, name):
        a = self.artifact(c["artifactId"], c["fastRun"], name)
        self.download_zip(a, a["digest"], self.root / "builder-output",
                          {NAMES[0]: LIMITS[NAMES[0]], "sha256.txt": 1024}, 25_000_000)
        return a["digest"]

    def read_release(self, rid):
        return self.call(f"/releases/{positive(rid)}")

    def assets(self, rid):
        rows = self.call(f"/releases/{positive(rid)}/assets?per_page=100")
        result = {x["name"]: x for x in rows}
        require(len(rows) == len(result) and len(rows) < 100 and set(result).issubset(NAMES), "Unexpected release asset set")
        return result

    def release_identity(self, r, tag, rid=None):
        require(r["tag_name"] == tag and not r["draft"] and r["prerelease"] == (tag == "preview"), "Release identity mismatch")
        require(rid is None or r["id"] == rid, "Release ID changed")
        if tag == "preview":
            require(not r.get("immutable"), "Preview immutable")

    def fingerprint(self, rid):
        rows = self.assets(rid)
        require(set(rows) == set(NAMES), "Incomplete asset set")
        return {n: {"id": a["id"], "sha256": artifact_digest(a["digest"])} for n, a in rows.items()}

    def snapshot(self, rid, dest, expected):
        require(set(expected) == set(NAMES), "Invalid expected digest set")
        dest.mkdir(parents=True, exist_ok=True)
        rows = self.assets(rid)
        require(set(rows) == set(NAMES), "Incomplete asset set")
        for n in NAMES:
            a = rows[n]
            require(artifact_digest(a["digest"]) == expected[n] and 0 < a["size"] <= LIMITS[n], f"Asset metadata mismatch: {n}")
            b = self.call(f"/releases/assets/{a['id']}", raw=True)
            require(len(b) == a["size"] and digest(b) == expected[n], f"Downloaded digest mismatch: {n}")
            (dest / n).write_bytes(b)
        require(file_hashes(dest) == expected, "Snapshot mismatch")

    @staticmethod
    def hashes_of(fp):
        return {n: v["sha256"] for n, v in fp.items()}

    @staticmethod
    def meta(r):
        return {k: r[k] for k in ("id", "tag_name", "target_commitish", "name", "body", "updated_at", "draft", "prerelease")}

    @staticmethod
    def metadata(r):
        return {"name": r["name"], "body": r["body"] or "", "prerelease": True, "draft": False, "make_latest": "false"}

    def transaction(self,s):
        return f"Protected delivery run {s['producerRun']} attempt {s['producerAttempt']}"

    def pending_meta(self,s):
        m = self.metadata(s["preview"])
        m["body"] = (m["body"] + "\n\n" + self.transaction(s) + " (pending)")
        return m

    def publication_meta(self, s):
        c = s["candidate"]
        return {"name": f"drmBuildManager Preview v{c['version']}",
                "body": f"Preview v{c['version']}. Source SHA: {c['sourceSha']}. Accepted Fast: {c['fastRun']}. Zero rebuild. Physical acceptance pending. {self.transaction(s)}.",
                "prerelease": True, "draft": False, "make_latest": "false"}

    def check_stable(self, s, download=False):
        r = self.call("/releases/latest")
        self.release_identity(r, "latest", s["stable"]["id"])
        require(self.meta(r) == s["stable"] and self.fingerprint(r["id"]) == s["stableAssets"], "Stable changed")
        if download:
            self.snapshot(r["id"], self.root / "verified-stable", self.hashes_of(s["stableAssets"]))

    def check_unchanged(self, s):
        r = self.call("/releases/tags/preview")
        self.release_identity(r, "preview", s["preview"]["id"])
        require(self.meta(r) == s["preview"] and self.fingerprint(r["id"]) == s["previewAssets"], "Preview changed since preflight")
        self.check_stable(s)

    def verify_bundle(self, s):
        require(s["schema"] == 1 and s["operation"] in ("plan","publish") and s["preview"]["id"] != s["stable"]["id"], "Invalid recovery bundle")
        c = s["candidate"]
        version(c["version"]); sha(c["sourceSha"], 40); sha(c["exeSha"])
        require(s["preview"]["tag_name"] == "preview" and s["stable"]["tag_name"] == "latest", "Bundle channel identity")
        require(file_hashes(self.bundle/"previous") == self.hashes_of(s["previewAssets"]), "Old backup bytes changed")
        require(file_hashes(self.bundle/"stable") == self.hashes_of(s["stableAssets"]), "Stable baseline bytes changed")
        require(file_hashes(self.bundle/"candidate") == s["candidateHashes"] and s["candidateHashes"][NAMES[0]] == c["exeSha"], "Candidate bytes changed")
        require(s["previewAssets"]["update.json"]["sha256"] == c["previousManifest"], "Previous manifest approval mismatch")
        old = manifest(self.bundle/"previous")
        stable = manifest(self.bundle/"stable")
        manifest(self.bundle/"candidate", c["version"], c["sourceSha"])
        if s.get("auditExisting"):
            require(s["operation"] == "plan" and c["version"] == old["version"]
                    and version(c["version"]) > version(stable["version"])
                    and s["candidateHashes"] == self.hashes_of(s["previewAssets"]),
                    "Existing audit must exactly match public Preview")
        else:
            require(version(c["version"]) > max(version(old["version"]), version(stable["version"])), "Candidate not newer")

    def prepare(self):
        c = self.candidate_inputs()
        tree, name = self.provenance(c)
        require(not self.bundle.exists(), "Recovery directory already exists")
        candidate = self.bundle / "candidate"
        artifact_sha = self.download_fast(c, name)
        b = self.root / "builder-output"
        require(digest(read_file(b, NAMES[0])) == c["exeSha"] == (b/"sha256.txt").read_text(encoding="utf-8-sig").strip().lower(), "Exact EXE SHA mismatch")
        local_version = json.loads((self.source/"portable-next/tauri.conf.json").read_text(encoding="utf-8-sig"))["version"]
        require(local_version == c["version"], "Version differs from source")
        dist = self.root / "portable-dist"
        args = ["-BuilderOutput", str(b), "-ProfilesRoot", str(self.source/"profiles")]
        def ps(script, values):
            subprocess.run(["pwsh","-NoProfile","-File",str(self.source/"tests/packaging"/script),*values],cwd=self.source,check=True,timeout=120)
        ps("stage-portable.ps1", args+["-Destination",str(dist),"-SourceSha",c["sourceSha"],"-BuilderTree",tree])
        ps("verify-release-manifest.ps1",["-Destination",str(dist)])
        ps("stage-update.ps1",args+["-Destination",str(dist),"-Output",str(candidate),"-SourceSha",c["sourceSha"],"-Version",c["version"]])
        ps("verify-update-manifest.ps1",["-Destination",str(candidate)])
        previous = self.call("/releases/tags/preview")
        stable = self.call("/releases/latest")
        self.release_identity(previous,"preview")
        self.release_identity(stable,"latest")
        require(previous["id"] != stable["id"],"Release ID collision")
        s = {"schema":1,"producerRun":positive(self.env["GITHUB_RUN_ID"]),"producerAttempt":positive(self.env["GITHUB_RUN_ATTEMPT"]),
             "operation":self.input("operation"),"candidate":c,"preview":self.meta(previous),"stable":self.meta(stable),"previewAssets":self.fingerprint(previous["id"]),
             "stableAssets":self.fingerprint(stable["id"]),"candidateHashes":file_hashes(candidate)}
        self.snapshot(previous["id"],self.bundle/"previous",self.hashes_of(s["previewAssets"]))
        self.snapshot(stable["id"],self.bundle/"stable",self.hashes_of(s["stableAssets"]))
        old = manifest(self.bundle/"previous")
        historical = c["sourceSha"] != self.env["GITHUB_SHA"]
        audit = self.input("operation") == "plan" and c["version"] == old["version"]
        require(not historical or audit, "Historical source cannot plan a new release")
        staged_manifest_sha = s["candidateHashes"]["update.json"]
        if audit:
            # PowerShell Hashtable JSON property ordering may differ between
            # invocations. Verify semantic equality and all three payload hashes;
            # keep the exact accepted public manifest bytes, not a new encoding.
            require(manifest(candidate, c["version"], c["sourceSha"]) == old
                    and all(s["candidateHashes"][n] == s["previewAssets"][n]["sha256"] for n in NAMES[:-1]),
                    "Staged payload differs from accepted Preview")
            (candidate/"update.json").write_bytes(read_file(self.bundle/"previous","update.json"))
            s["candidateHashes"] = file_hashes(candidate)
            s["auditExisting"] = True
        s["dispatchSha"] = self.env["GITHUB_SHA"]
        self.verify_bundle(s)
        # Never start a new transaction over a previously interrupted one.
        body=previous["body"] or ""
        require(not re.search(r"Protected delivery run [0-9]+ attempt [0-9]+ \(pending\)",body),"Previous protected transaction is pending recovery")
        marker=re.search(r"Protected delivery run ([0-9]+) attempt ([0-9]+)\.",body)
        if marker:
            oldrun=self.run(positive(marker[1]),WORKFLOW,manifest(self.bundle/"previous")["sourceSha"])
            require(oldrun["run_attempt"]==positive(marker[2]),"Previous release run attempt changed")
        self.check_unchanged(s)
        self.live_main(self.env["GITHUB_SHA"])
        self.state_path.write_text(json.dumps(s,indent=2),encoding="utf-8")
        self.save("preflight.json",{"pass":True,"mode":self.input("operation"),"auditExisting":audit,"dispatchSha":s["dispatchSha"],"fastArchiveDigest":artifact_sha,"stagedManifestSha256":staged_manifest_sha,"candidate":c,"candidateHashes":s["candidateHashes"],"previewAssets":s["previewAssets"],"stableAssets":s["stableAssets"],"builderCompilations":0,"studioCompilations":0})
        print("READ-ONLY PREFLIGHT PASS",flush=True)

    def write_payload(self, s, rid, folder, probe_tag=None):
        require(rid != s["stable"]["id"], "Stable write forbidden")
        release = self.read_release(rid)
        if probe_tag is None:
            self.release_identity(release,"preview",s["preview"]["id"])
            require(self.recovery_state(s),"Public mutation requires transaction marker")
        else:
            require(rid != s["preview"]["id"] and release["draft"] and release["prerelease"] and release["tag_name"] == probe_tag, "Not our draft")
        current = self.assets(rid)
        for n in NAMES:  # update.json must be LAST
            b = read_file(folder,n)
            a = current.get(n)
            if a and a.get("digest") == "sha256:"+digest(b):
                continue
            if a:
                self.call(f"/releases/assets/{a['id']}","DELETE")
            url = release["upload_url"].split("{")[0]+"?name="+quote(n)
            r = self.call(url,"POST",b,mime="application/octet-stream")
            require(r["name"] == n and r["size"] == len(b), f"Upload mismatch: {n}")

    def probe(self,s):
        tag = f"preview-rollback-probe-{self.env['GITHUB_RUN_ID']}-{self.env['GITHUB_RUN_ATTEMPT']}"
        r = self.call("/releases","POST",{"tag_name":tag,"target_commitish":s["candidate"]["sourceSha"],"name":"Private rollback rehearsal","draft":True,"prerelease":True,"make_latest":"false"})
        rid = positive(r["id"])
        require(rid not in (s["stable"]["id"],s["preview"]["id"]) and r["draft"] and r["prerelease"] and r["tag_name"]==tag, "Invalid probe")
        for folder, expected, label in (("previous",self.hashes_of(s["previewAssets"]),"old"),("candidate",s["candidateHashes"],"new"),("previous",self.hashes_of(s["previewAssets"]),"restored")):
            self.write_payload(s,rid,self.bundle/folder,tag)
            self.snapshot(rid,self.root/("probe-"+label),expected)
            manifest(self.root/("probe-"+label))
        self.save("rollback-probe.json",{"pass":True,"draftReleaseId":rid,"sha256":self.hashes_of(s["previewAssets"])})
        print("REMOTE DRAFT ROLLBACK PASS 4/4",flush=True)
        final = self.read_release(rid)
        require(final["draft"] and final["prerelease"] and final["tag_name"]==tag,"Probe identity changed")
        self.call(f"/releases/{rid}","DELETE")

    def recovery_state(self,s):
        """Refuse to overwrite a newer or unrelated release; allow an interrupted mixed payload."""
        r = self.call("/releases/tags/preview")
        self.release_identity(r,"preview",s["preview"]["id"])
        old = s["preview"]
        new = self.publication_meta(s)
        require(r["target_commitish"] == old["target_commitish"], "Preview tag target changed")
        current = (r["name"],r["body"] or "")
        oldmeta = (old["name"],old["body"] or "")
        pending = self.pending_meta(s)
        require(current in (oldmeta,(pending["name"],pending["body"]),(new["name"],new["body"])), "Unrelated Preview transaction")
        prior = self.hashes_of(s["previewAssets"])
        rows = self.assets(r["id"])
        if current == oldmeta:
            require(set(rows)==set(NAMES) and all(artifact_digest(rows[n]["digest"])==prior[n] for n in NAMES), "Missing transaction marker on changed payload")
            self.check_stable(s)
            return False
        for n,a in rows.items():
            if a.get("state")=="starter" and a["size"]==0 and not a.get("digest"):
                continue
            require(artifact_digest(a.get("digest")) in (prior[n],s["candidateHashes"][n]), f"Unrelated Preview asset: {n}")
        self.check_stable(s)
        return True

    def rollback(self,s):
        self.verify_bundle(s)
        require(s["operation"] == "publish", "Only publication transactions can be recovered")
        mutated = self.recovery_state(s)
        rid = s["preview"]["id"]
        if mutated:
            self.write_payload(s,rid,self.bundle/"previous")
        self.snapshot(rid,self.root/"restored-preview",self.hashes_of(s["previewAssets"]))
        manifest(self.root/"restored-preview")
        self.check_stable(s,download=True)
        if mutated:
            require(self.recovery_state(s), "Transaction marker lost before rollback verification")
            self.call(f"/releases/{rid}","PATCH",self.metadata(s["preview"]))
        require(not self.recovery_state(s), "Rollback metadata still pending")
        self.save("rollback.json",{"pass":True,"sha256":self.hashes_of(s["previewAssets"]),"producerRun":s["producerRun"]})
        self.marker.unlink(missing_ok=True)
        print("SERVER ROLLBACK PASS 4/4",flush=True)

    def bundle_artifact(self, aid, expected_digest, producer, require_failed=False):
        a = self.artifact(aid,producer,BUNDLE_NAME,expected_digest)
        r = self.run(producer,WORKFLOW,require_success=False)
        require(r["event"]=="workflow_dispatch" and r["head_branch"]=="main" and r["actor"]["login"]==REPO.split("/")[0], "Bundle workflow provenance")
        if require_failed:
            require(r["status"]=="completed" and r["conclusion"] in ("failure","cancelled","timed_out"), "Recovery requires a failed/interrupted delivery, not a successful release")
            jobs = self.call(f"/actions/runs/{producer}/jobs?filter=latest&per_page=100")["jobs"]
            require(any(j["name"]=="Publish verified Preview" and j["conclusion"] in ("failure","cancelled","timed_out") for j in jobs),"No failed publication job")
        return a,r

    def download_bundle(self, artifact, expected_digest):
        expected = {"state.json":1_000_000}
        for folder in ("previous","stable","candidate"):
            expected.update({f"{folder}/{n}":LIMITS[n] for n in NAMES})
        self.download_zip(artifact, expected_digest, self.bundle, expected, 70_000_000)
        print(f"Durable recovery ZIP verified: artifact {artifact['id']}",flush=True)

    def load_bundle(self):
        s = json.loads(self.state_path.read_text(encoding="utf-8"))
        self.verify_bundle(s)
        return s

    def e2e(self,s):
        for mode, name in (("helper","preview-helper-evidence.json"),("stable-discovery","preview-update-evidence.json")):
            subprocess.run(["node","tests/native/preview-update-e2e.mjs",str(self.bundle/"stable"),str(self.root/"published-channel"),str(self.evidence/name),mode],cwd=self.source,check=True,timeout=300)
            r = json.loads((self.evidence/name).read_text(encoding="utf-8-sig"))
            require(r["sourceSha"]==s["candidate"]["sourceSha"] and r["to"]==s["candidate"]["version"] and all(r.get(k) for k in ("pass","allSha256","restartHealthAck","unchangedMtime","settingsPreserved","projectsPreserved","logsPreserved")), "E2E payload proof")
            if mode=="stable-discovery":
                require(all(r.get(k) for k in ("realButton","stableDiscovery","explicitPreviewConsent","explicitPreviewCancellation","stableFallback","noFurtherUpdate")) and r.get("consentEvidence",{}).get("attempted"), "Network E2E proof missing")

    def publish(self,aid,archive_digest):
        self.owner()
        require(self.input("operation")=="publish","Explicit publish input required")
        a,_ = self.bundle_artifact(aid,archive_digest,positive(self.env["GITHUB_RUN_ID"]))
        self.download_bundle(a,archive_digest)
        s = self.load_bundle()
        c = self.candidate_inputs()
        require(s["operation"]=="publish" and s["candidate"]==c and s["producerRun"]==positive(self.env["GITHUB_RUN_ID"]) and s["producerAttempt"]==positive(self.env["GITHUB_RUN_ATTEMPT"]), "Bundle not from this approval/attempt")
        self.provenance(c)
        self.check_unchanged(s)
        self.probe(s)
        self.live_main(c["sourceSha"])
        self.check_unchanged(s)
        # Read current bytes again immediately before mutation; durable bundle exists.
        self.snapshot(s["preview"]["id"],self.root/"pre-publication",self.hashes_of(s["previewAssets"]))
        self.check_unchanged(s)
        self.live_main(c["sourceSha"])
        self.marker.write_text(json.dumps({"artifactId":aid,"artifactDigest":artifact_digest(archive_digest),"producerRun":s["producerRun"]}),encoding="utf-8")
        rid = s["preview"]["id"]
        try:
            self.call(f"/releases/{rid}","PATCH",self.pending_meta(s))
            self.write_payload(s,rid,self.bundle/"candidate")
            self.call(f"/releases/{rid}","PATCH",self.publication_meta(s))
            self.snapshot(rid,self.root/"published-channel",s["candidateHashes"])
            self.e2e(s)
            self.live_main(c["sourceSha"])
            self.snapshot(rid,self.root/"published-final",s["candidateHashes"])
            self.check_stable(s,download=True)
            self.save("release-gate.json",{"pass":True,"candidate":c,"sha256":s["candidateHashes"],"stableSha256":self.hashes_of(s["stableAssets"]),"backupArtifactId":aid,"backupArtifactDigest":artifact_digest(archive_digest),"builderCompilations":0,"studioCompilations":0})
            self.marker.unlink()
            print("PROTECTED PREVIEW PASS",flush=True)
        except BaseException:
            self.rollback(s)
            raise

    def recover_local(self):
        if self.marker.exists():
            self.owner(require_live=False)
            s = self.load_bundle()
            m = json.loads(self.marker.read_text(encoding="utf-8"))
            require(self.input("operation")=="publish" and m["producerRun"]==s["producerRun"]==positive(self.env["GITHUB_RUN_ID"]),"Recovery marker mismatch")
            self.bundle_artifact(positive(m["artifactId"]),m["artifactDigest"],s["producerRun"])
            self.rollback(s)

    def recovery_artifact(self):
        self.owner()
        require(self.input("operation")=="recover","Explicit recovery input required")
        parts = self.input("recovery_artifact").split(":")
        require(len(parts)==2,"Required recovery artifact ID:SHA256")
        aid, expected = positive(parts[0]),sha(parts[1])
        a = self.call(f"/actions/artifacts/{aid}")
        producer = positive(a["workflow_run"]["id"])
        a,r = self.bundle_artifact(aid,expected,producer,require_failed=True)
        return a,r

    def recover_remote(self):
        a,r = self.recovery_artifact()
        self.download_bundle(a,a["digest"])
        s = self.load_bundle()
        require(s["operation"]=="publish" and s["producerRun"]==r["id"] and s["candidate"]["sourceSha"]==r["head_sha"] and s["producerAttempt"]==r["run_attempt"], "Recovery state does not belong to failed run")
        require(self.input("source_sha")==s["candidate"]["sourceSha"] and self.input("approved_version")==s["candidate"]["version"],"Recovery requires explicit failed source and version")
        self.rollback(s)


def output(values):
    with open(os.environ["GITHUB_OUTPUT"],"a",encoding="utf-8") as f:
        for k,v in values.items():
            f.write(f"{k}={v}\n")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("phase",choices=["resolve","prepare","publish","recover-local","resolve-recovery","recover"])
    args = parser.parse_args()
    gate = Gate(GitHub(os.environ["GH_TOKEN"],read_only=args.phase in ("resolve","prepare","resolve-recovery")),Path.cwd(),os.environ)
    if args.phase != "recover-local":
        gate.owner()
    if args.phase=="resolve":
        require(gate.input("operation") in ("plan","publish"),"Wrong operation")
        _,name=gate.provenance(gate.candidate_inputs())
        output({"artifact_name":name})
    elif args.phase=="prepare":
        require(gate.input("operation") in ("plan","publish"),"Wrong operation")
        gate.prepare()
    elif args.phase=="publish":
        gate.publish(positive(os.environ["BACKUP_ARTIFACT_ID"]),os.environ["BACKUP_ARTIFACT_DIGEST"])
    elif args.phase=="recover-local":
        gate.recover_local()
    elif args.phase=="resolve-recovery":
        a,r=gate.recovery_artifact()
        output({"run":r["id"],"artifact_name":a["name"]})
    elif args.phase=="recover":
        gate.recover_remote()


if __name__=="__main__":
    main()
