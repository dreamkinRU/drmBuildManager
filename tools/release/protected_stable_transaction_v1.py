"""Version-neutral Stable transaction core, deliberately not an active workflow.

The caller must implement an owner/branch/attempt-gated remote transport, run
the live preflight, and attach real Windows acceptance. This module has no
CLI, no token handling, no default network client, and no activation path.
"""
import json
from pathlib import Path

from protected_preview_receipt_v1 import (
    FILES, PATHS, require, same, sha, verify_manifest, valid_sha, positive,
)
from protected_stable_preflight_v1 import (
    BRANCH, RELEASE_KEYS, ASSET_KEYS, release_snapshot, check_plan,
    cas as preflight_cas,
)


def asset_rows(release):
    rows = release.get("assets", [])
    result = {a["name"]: a for a in rows}
    require(len(rows) == len(result) and set(result) <= FILES
            and all(positive(a["id"]) for a in rows)
            and len({a["id"] for a in rows}) == len(rows), "Invalid release asset inventory")
    return result


def exact_asset(row):
    return {k: row.get(k) for k in ASSET_KEYS}


def matches(data, row):
    return (row.get("state") == "uploaded" and row.get("size") == len(data)
            and row.get("digest") == "sha256:"+sha(data))


def hashes(files):
    return {n:sha(b) for n,b in files.items()}


def plan_digest(plan):
    return sha(json.dumps(plan,sort_keys=True,separators=(",",":")).encode())


def check_acceptance(evidence, consent, q, changed):
    c = q["candidate"]
    for k,v in (("sourceSha",c["sourceSha"]),("from",q["baselineVersion"]),
                ("to",c["version"]),("mode","actual-button"),("platform","win32")):
        require(evidence.get(k)==v,"Stable update evidence: "+k)
    for k in ("pass","realButton","publicStable","allSha256","restartHealthAck","unchangedMtime",
              "settingsPreserved","projectsPreserved","logsPreserved","noFurtherUpdate"):
        require(evidence.get(k) is True,"Missing Stable update gate: "+k)
    require(same(evidence.get("changed"),[PATHS[n] for n in changed if n!="update.json"]),
            "Unexpected updated files")
    expected = f'Канал Stable. Скачать и установить drmBuildManager {c["version"]} ({c["sourceSha"][:12]})? Приложение перезапустится. Настройки, проекты и журналы сохранятся. ZIP не требуется.'
    for k,v in (("expectedVersion",c["version"]),("expectedSource",c["sourceSha"]),("channel","Stable"),
                ("dialog","Подтверждение обновления приложения"),("message",expected),
                ("button","Установить обновление"),("cancelButton","Отмена обновления")):
        require(consent.get(k)==v,"Wrong Stable dialog: "+k)
    for k in ("attempted","ownedWindow","exactText","controlledDom"):
        require(consent.get(k) is True,"Missing controlled consent: "+k)
    require(positive(consent.get("appPid")) and same(consent.get("dialogPid"),consent["appPid"])
            and same(consent.get("cancelCount"),1), "Wrong Stable dialog ownership")


class Transaction:
    """State machine over a CAS-aware remote interface.

    Remote methods: get(path), download(asset), patch(id, previous, name, body),
    delete_asset(id, asset), upload(id, name, bytes), draft(tag, marker),
    delete_draft(id, marker). Mutators must independently enforce their passed
    identity preconditions. No mutation if the durable verified backup, remote
    draft probe or explicit one-shot owner approval is absent.
    """
    def __init__(self, remote, plan, baseline, candidate, approval, env, root):
        check_plan(plan)
        self.r, self.plan = remote, plan
        self.q,self.c = plan["receipt"],plan["receipt"]["candidate"]
        expected = {"publish":True,"version":self.c["version"],"sourceSha":self.c["sourceSha"],
                    "planSha256":plan_digest(plan),"physicalAcceptance":True}
        require(same(approval,expected),"Publication requires exact owner-approved plan and physical acceptance")
        require(env.get("GITHUB_REPOSITORY")=="dreamkinRU/drmBuildManager"
                and env.get("GITHUB_ACTOR")=="dreamkinRU" and env.get("GITHUB_TRIGGERING_ACTOR")=="dreamkinRU"
                and env.get("GITHUB_REF")=="refs/heads/"+BRANCH
                and env.get("GITHUB_SHA")==plan["branchSha"]
                and env.get("GITHUB_RUN_ATTEMPT")=="1"
                and env.get("GITHUB_EVENT_NAME") in ("push","workflow_dispatch")
                and isinstance(env.get("GITHUB_RUN_ID"),str) and env["GITHUB_RUN_ID"].isdigit()
                and int(env["GITHUB_RUN_ID"])>0, "Not approved one-shot Stable execution context")
        self.old = plan["stable"]
        self.preview = plan["preview"]
        self.baseline,self.candidate = baseline,candidate
        require(set(baseline)==set(candidate)==FILES,"Channel byte inventory")
        verify_manifest(baseline,self.q["stableHashes"],self.q["baselineVersion"])
        verify_manifest(candidate,self.q["candidateHashes"],self.c["version"],self.c["sourceSha"])
        require(same(hashes(baseline),{a["name"]:a["digest"][7:] for a in self.old["assets"]})
                and same(hashes(candidate),{a["name"]:a["digest"][7:] for a in self.preview["assets"]}),"Pinned snapshot payload mismatch")
        self.changed = [n for n in sorted(PATHS) if baseline[n]!=candidate[n]]+["update.json"]
        require(same(self.changed[:-1],sorted(plan["changed"])) and baseline["update.json"]!=candidate["update.json"],
                "Unexpected payload delta")
        self.marker = f'protected-stable-v1:{env["GITHUB_RUN_ID"]}:1:{plan_digest(plan)}'
        self.pending = (self.old["name"],self.old["body"]+"\n\nPending Stable promotion: "+self.marker)
        self.final = (f'drmBuildManager Stable v{self.c["version"]}',
                      f'Accepted source: {self.c["sourceSha"]}. Zero rebuild. Protected Preview run {self.q["deliveryRun"]}. '+self.marker)
        self.root=Path(root)
        self.journal=self.root/"transaction.json"

    def cas(self, initial=False):
        if initial:
            preflight_cas(self.r.get,self.plan)
        else:
            require(self.r.get("git/ref/heads/main")["object"]["sha"]==self.c["sourceSha"],"Main moved")
            require(self.r.get("git/ref/heads/"+BRANCH)["object"]["sha"]==self.plan["branchSha"],"Stable branch moved")
            require(same(release_snapshot(self.r.get("releases/tags/preview")),self.preview),"Preview moved")
            require(self.r.get("releases/latest")["id"]==self.old["id"],"Latest release identity moved")

    def state(self):
        r=self.r.get("releases/tags/latest")
        for k in set(RELEASE_KEYS)-{"name","body","updated_at"}:
            require(same(r.get(k),self.old.get(k)),"Foreign Stable identity: "+k)
        require(self.r.get("releases/latest")["id"]==self.old["id"],"Latest release identity moved")
        meta=(r.get("name"),r.get("body"))
        require(meta in ((self.old["name"],self.old["body"]),self.pending,self.final),"Foreign Stable transaction")
        a=asset_rows(r); prior=asset_rows(self.old)
        for n in FILES-set(self.changed):
            require(n in a and same(exact_asset(a[n]),exact_asset(prior[n])),"Unchanged asset moved: "+n)
        for n in self.changed:
            if n not in a:
                continue
            row=a[n]
            require(matches(self.baseline[n],row) or matches(self.candidate[n],row)
                    or (row.get("state")=="starter" and row.get("size")==0 and not row.get("digest")),
                    "Foreign Stable asset: "+n)
        if meta==(self.old["name"],self.old["body"]):
            require(set(a)==FILES and all(matches(self.baseline[n],a[n]) for n in FILES),"Old metadata without baseline assets")
            return "old",r,a
        return ("pending" if meta==self.pending else "final"),r,a

    def bytes_exact(self, release, wanted):
        rows=asset_rows(release)
        require(set(rows)==FILES and all(matches(wanted[n],rows[n]) for n in FILES),"Unexpected composed payload")
        require(all(self.r.download(rows[n])==wanted[n] for n in FILES),"Downloaded bytes mismatch")

    def replace(self,n,data,rollback=False):
        require(n in self.changed,"Only changed assets may be replaced")
        if not rollback:self.cas()
        state,r,rows=self.state()
        require(state in ("pending","final") if rollback else state=="pending","Missing owned marker")
        if n in rows and matches(data,rows[n]):return
        if n in rows:self.r.delete_asset(self.old["id"],rows[n])
        if not rollback:self.cas()
        state,r,rows=self.state()
        require(state in ("pending","final") if rollback else state=="pending","Marker lost after deletion")
        require(n not in rows,"Foreign asset appeared")
        self.r.upload(self.old["id"],n,data)
        state,r,rows=self.state()
        require(n in rows and matches(data,rows[n]),"Replacement readback failed")

    def rollback(self):
        state,r,_=self.state()
        if state!="old":
            for n in self.changed:self.replace(n,self.baseline[n],rollback=True)
            self.bytes_exact(self.state()[1],self.baseline)
            state,r,_=self.state()
            require(state in ("pending","final"),"Rollback marker lost")
            self.r.patch(self.old["id"],r,self.old["name"],self.old["body"])
        require(self.state()[0]=="old","Rollback metadata")
        self.bytes_exact(self.state()[1],self.baseline)
        (self.root/"rollback.json").write_text(json.dumps({"pass":True,"transaction":self.marker,"sha256":hashes(self.baseline)}))
        (self.root/"publication.json").unlink(missing_ok=True)
        self.journal.unlink(missing_ok=True)

    def verify_backup(self,bundle):
        require(same(bundle.get("stableHashes"),self.q["stableHashes"])
                and bundle.get("backupArtifactId")==self.q["backupArtifactId"]
                and bundle.get("backupArchiveSha256")==self.q["backupArchiveSha256"]
                and bundle.get("baseline")==self.baseline,
                "Durable backup receipt/bytes mismatch")

    def verify_probe(self,probe):
        require(probe.get("pass") is True and positive(probe.get("draftReleaseId"))
                and probe["draftReleaseId"] not in (self.old["id"],self.preview["id"])
                and probe.get("deleted") is True and probe.get("transaction")==self.marker
                and same(probe.get("sha256"),hashes(self.baseline)), "Remote draft rollback probe failed")

    def publish(self, durable_backup, rollback_probe, e2e):
        # The transport/runner must obtain these proofs, not accept them from
        # an unauthenticated request. Verify every pin again before mutation.
        require(not self.journal.exists(),"Unresolved transaction; no new publication")
        self.cas(initial=True)
        self.verify_backup(durable_backup())
        self.verify_probe(rollback_probe(self.marker,self.baseline,self.candidate))
        self.cas(initial=True)
        self.bytes_exact(self.state()[1],self.baseline)
        self.root.mkdir(parents=True,exist_ok=True)
        self.journal.write_text(json.dumps({"transaction":self.marker,"plan":self.plan}))
        try:
            self.cas(initial=True)
            state,r,_=self.state();require(state=="old","Baseline changed")
            self.r.patch(self.old["id"],r,*self.pending)
            require(self.state()[0]=="pending","Pending marker not installed")
            for n in self.changed:self.replace(n,self.candidate[n])
            self.cas();self.bytes_exact(self.state()[1],self.candidate)
            state,r,_=self.state();require(state=="pending","Pending marker changed")
            self.r.patch(self.old["id"],r,*self.final)
            require(self.state()[0]=="final","Final marker not installed")
            self.bytes_exact(self.state()[1],self.candidate)
            evidence,consent=e2e()
            check_acceptance(evidence,consent,self.q,self.changed)
            self.cas(); require(self.state()[0]=="final","Final marker changed after acceptance")
            self.bytes_exact(self.state()[1],self.candidate)
            (self.root/"publication.json").write_text(json.dumps({"pass":True,"transaction":self.marker,
                 "sourceSha":self.c["sourceSha"],"version":self.c["version"],"sha256":hashes(self.candidate),
                 "builderCompilations":0,"studioCompilations":0}))
            self.journal.unlink()
        except BaseException:
            # Abort without touching any foreign state. The journal and
            # durable backup survive failed/interrupted recovery.
            self.rollback()
            raise
