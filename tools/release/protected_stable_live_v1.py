"""Protected Stable v1: owner-bound activation, bounded REST, and rollback probe.

Only the single approved push on release/stable-promotion can write. The
approval commit changes exactly one inert request file; the reviewed parent
and original plan/audit hashes are explicit. No compilation or cache writes.
"""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.error import HTTPError
from urllib.parse import quote, urlsplit
from urllib.request import build_opener, HTTPRedirectHandler, Request

from protected_preview_receipt_v1 import FILES, require, same, sha, read_json, checked_zip, valid_sha, positive
from protected_stable_preflight_v1 import REPO, OWNER, BRANCH, LIMITS, RELEASE_KEYS, check_plan, cas, preflight, release_snapshot
from protected_stable_audit_v1 import verify_audit, BUNDLE_FILES
from protected_stable_transaction_v1 import Transaction, plan_digest, asset_rows, exact_asset, matches, hashes

ROOT = Path(__file__).resolve().parents[2]
REQUEST = "release/stable-v1-approval.json"
PLAN = "release/stable-preflight-0138.json"
AUDIT = "release/stable-audit-0138.json"
WORKFLOW = ".github/workflows/protected-stable-v1.yml"
API = f"https://api.github.com/repos/{REPO}"
UPLOAD = f"https://uploads.github.com/repos/{REPO}/releases/"
MAX = 64*1024*1024

def command(*args, cwd=ROOT, timeout=30):
    return subprocess.check_output(args,cwd=cwd,timeout=timeout)

def document_digest(obj):
    return sha(json.dumps(obj,sort_keys=True,separators=(",",":")).encode())

def bind_activation(plan, audit, req, env, head, parents, changed):
    check_plan(plan)
    c=plan["receipt"]["candidate"]
    require(req != {"publish":False}, "IDLE: no publication approval")
    require(isinstance(req,dict) and set(req)=={"publish","reviewedHead","planSha256","auditSha256",
        "sourceSha","version","physicalAcceptance"} and req["publish"] is True
        and req["physicalAcceptance"] is True and valid_sha(req["reviewedHead"],40),
        "Explicit owner approval required")
    require(req["sourceSha"]==c["sourceSha"] and req["version"]==c["version"]
        and req["planSha256"]==plan_digest(plan) and req["auditSha256"]==document_digest(audit),
        "Approval pins mismatch")
    require(valid_sha(head,40) and env.get("GITHUB_SHA")==head
        and parents==[req["reviewedHead"]] and changed==[REQUEST]
        and env.get("APPROVED_PUSH_BEFORE")==req["reviewedHead"], "Activation must be a one-file child of reviewed HEAD")
    require(env.get("GITHUB_REPOSITORY")==REPO and env.get("GITHUB_ACTOR")==OWNER
        and env.get("GITHUB_TRIGGERING_ACTOR")==OWNER and env.get("GITHUB_REF")=="refs/heads/"+BRANCH
        and env.get("GITHUB_EVENT_NAME")=="push" and env.get("GITHUB_RUN_ATTEMPT")=="1"
        and env.get("GITHUB_WORKFLOW_REF")==f"{REPO}/{WORKFLOW}@refs/heads/{BRANCH}"
        and re.fullmatch(r"[1-9][0-9]*",env.get("GITHUB_RUN_ID","")),"Invalid one-shot execution context")
    bound=copy.deepcopy(plan);bound["branchSha"]=head
    approval={"publish":True,"version":c["version"],"sourceSha":c["sourceSha"],
              "planSha256":plan_digest(bound),"physicalAcceptance":True}
    return bound,approval

def snapshot_identity(release):
    # Exclude mutable download counters and other irrelevant response fields.
    return {**{k:release.get(k) for k in RELEASE_KEYS},
            "assets":sorted((exact_asset(a) for a in asset_rows(release).values()),key=lambda a:a["name"])}

def activation(env):
    plan,audit,req=(read_json((ROOT/p).read_bytes()) for p in (PLAN,AUDIT,REQUEST))
    if req=={"publish":False}:
        return None
    head=command("git","rev-parse","HEAD").decode().strip()
    parents=command("git","show","-s","--format=%P",head).decode().split()
    require(len(parents)==1,"Activation commit must have one parent")
    changed=command("git","diff","--name-only",parents[0],head).decode().splitlines()
    return (*bind_activation(plan,audit,req,env,head,parents,changed),audit)


def bind_remote_recovery(plan,audit,req,prior,env,head,parents,changed,api):
    check_plan(plan)
    c=plan["receipt"]["candidate"]
    required={"publish","recover","failedRun","failedHead","planSha256","auditSha256","version","sourceSha"}
    require(isinstance(req,dict) and set(req)==required and req["publish"] is False
        and req["recover"] is True and positive(req["failedRun"]) and valid_sha(req["failedHead"],40),
        "Explicit failed-run recovery approval required")
    require(req["version"]==c["version"] and req["sourceSha"]==c["sourceSha"]
        and req["planSha256"]==plan_digest(plan) and req["auditSha256"]==document_digest(audit),"Recovery pins mismatch")
    require(parents==[req["failedHead"]] and changed==[REQUEST] and env.get("GITHUB_SHA")==head
        and env.get("APPROVED_PUSH_BEFORE")==req["failedHead"],"Recovery must be the one-file child of failed activation")
    require(env.get("GITHUB_REPOSITORY")==REPO and env.get("GITHUB_ACTOR")==OWNER
        and env.get("GITHUB_TRIGGERING_ACTOR")==OWNER and env.get("GITHUB_REF")=="refs/heads/"+BRANCH
        and env.get("GITHUB_EVENT_NAME")=="push" and env.get("GITHUB_RUN_ATTEMPT")=="1"
        and env.get("GITHUB_WORKFLOW_REF")==f"{REPO}/{WORKFLOW}@refs/heads/{BRANCH}"
        and re.fullmatch(r"[1-9][0-9]*",env.get("GITHUB_RUN_ID","")),"Invalid recovery execution context")
    require(positive(req["failedRun"]) and str(req["failedRun"])!=env["GITHUB_RUN_ID"],"Invalid failed run identity")
    rid=req["failedRun"]; run=api(f"actions/runs/{rid}")
    require(run.get("id")==rid and run.get("head_sha")==req["failedHead"]
        and run.get("head_branch")==BRANCH and run.get("path")==WORKFLOW and run.get("event")=="push"
        and run.get("run_attempt")==1 and run.get("status")=="completed"
        and run.get("conclusion") in ("failure","cancelled","timed_out")
        and run.get("actor",{}).get("login")==OWNER and run.get("triggering_actor",{}).get("login")==OWNER
        and run.get("repository",{}).get("full_name")==REPO and run.get("head_repository",{}).get("full_name")==REPO,
        "Recovery requires exact failed owner workflow")
    jobs=api(f"actions/runs/{rid}/jobs?per_page=100")
    require(jobs["total_count"]==len(jobs["jobs"]) and len([j for j in jobs["jobs"] if j["name"]=="publish" and
        j.get("run_id")==rid and j.get("run_attempt")==1 and j.get("head_sha")==req["failedHead"]
        and j.get("status")=="completed" and j.get("conclusion") in ("failure","cancelled","timed_out")])==1,
        "No failed publication job")
    # Reconstruct the failed activation from its explicit owner request, not
    # from mutable channel metadata. Its marker is reproducible.
    oldenv={**env,"GITHUB_SHA":req["failedHead"],"GITHUB_RUN_ID":str(rid),
            "APPROVED_PUSH_BEFORE":prior.get("reviewedHead")}
    bound,approval=bind_activation(plan,audit,prior,oldenv,req["failedHead"],[prior.get("reviewedHead")],[REQUEST])
    return bound,approval,oldenv

class SecureRedirect(HTTPRedirectHandler):
    def redirect_request(self,req,fp,code,msg,headers,newurl):
        u=urlsplit(newurl)
        require(req.get_method()=="GET" and u.scheme=="https" and u.hostname
                and not u.username and not u.password,"Unsafe redirected request")
        return super().redirect_request(req,fp,code,msg,headers,newurl)

class Remote:
    def __init__(self,token,plan,env,*,write=False):
        require(bool(token),"Missing GitHub token")
        self.token,self.plan,self.env,self.write=token,plan,env,write
        self.stable=plan["stable"]["id"]; self.preview=plan["preview"]["id"]
        self.changed=set(plan["changed"])|{"update.json"}
        self.marker=f'protected-stable-v1:{env["GITHUB_RUN_ID"]}:1:{plan_digest(plan)}'
        self.probe_tag=f'stable-v1-rollback-probe-{env["GITHUB_RUN_ID"]}-1'
        self.probe_id=None

    def request(self,path,method="GET",body=None,raw=False,limit=MAX):
        require(method=="GET" or self.write,"Read-only transport")
        url=path if path.startswith("https://") else API+"/"+path
        require(url.startswith(API+"/") or url.startswith(UPLOAD),"Unexpected API destination")
        data=body if isinstance(body,bytes) else json.dumps(body).encode() if body is not None else None
        req=Request(url,data=data,method=method)
        req.add_unredirected_header("Authorization","Bearer "+self.token)
        action_zip=bool(re.fullmatch(re.escape(API)+r"/actions/artifacts/[1-9][0-9]*/zip",url))
        req.add_header("Accept","application/octet-stream" if raw and not action_zip else "application/vnd.github+json")
        req.add_header("X-GitHub-Api-Version","2022-11-28")
        req.add_header("User-Agent","drmBuildManager-protected-stable-v1")
        if data is not None:req.add_header("Content-Type","application/octet-stream" if isinstance(body,bytes) else "application/json")
        with build_opener(SecureRedirect()).open(req,timeout=90) as response:
            require(not raw or response.status==200,"Incomplete binary response")
            length=response.headers.get("Content-Length")
            require(length is None or (length.isdigit() and int(length)<=limit),"Invalid response length")
            payload=response.read(limit+1)
            require(len(payload)<=limit and (length is None or len(payload)==int(length)),"Incomplete/oversized response")
        return payload if raw else read_json(payload) if payload else None

    def get(self,path):
        return self.request(path)

    def download_path(self,path,size):
        require(positive(size) and size<=MAX,"Invalid pinned download size")
        data=self.request(path,raw=True,limit=size)
        require(len(data)==size,"Downloaded size mismatch")
        return data

    def download(self,row):
        require(row.get("name") in FILES and positive(row.get("id")) and positive(row.get("size"))
            and row["size"]<=LIMITS[row["name"]],"Invalid asset download")
        data=self.download_path(f'releases/assets/{row["id"]}',row["size"])
        require(matches(data,row),"Asset SHA-256 mismatch")
        return data

    def stable_current(self,owned=True):
        r=self.get("releases/tags/latest")
        old=self.plan["stable"]
        require(r["id"]==self.stable and self.get("releases/latest")["id"]==self.stable
            and all(same(r.get(k),old.get(k)) for k in ("tag_name","target_commitish","created_at","published_at","draft","prerelease")),
            "Stable identity moved")
        if owned:require(self.marker in (r["body"] or ""),"Owned Stable marker missing")
        return r

    def patch(self,rid,previous,name,body):
        require(rid==self.stable,"Only Stable metadata permitted")
        current=self.stable_current(owned=False)
        require(same(snapshot_identity(current),snapshot_identity(previous)),"Stable metadata CAS failed")
        old=self.plan["stable"]
        if self.marker not in (current["body"] or ""):
            require(same(release_snapshot(current),old) and self.marker in body,"Initial Stable mutation must install marker")
        else:
            require(self.marker in body or (name,body)==(old["name"],old["body"]),"Foreign Stable metadata")
        self.request(f"releases/{rid}","PATCH",{"name":name,"body":body})
        readback=self.stable_current(owned=False)
        require((readback["name"],readback["body"])==(name,body),"Stable metadata readback")

    def owned_draft(self,rid):
        require(rid==self.probe_id and rid not in (self.stable,self.preview),"Unknown draft")
        r=self.get(f"releases/{rid}")
        require(r["id"]==rid and r["draft"] is True and r["prerelease"] is True
                and r["tag_name"]==self.probe_tag and r["body"]==self.marker
                and r["target_commitish"]==self.plan["receipt"]["candidate"]["sourceSha"],"Foreign draft")
        return r

    def destination(self,rid,name):
        require(name in FILES,"Unknown asset")
        if rid==self.stable:
            require(name in self.changed,"Unchanged Stable asset protected")
            return self.stable_current()
        return self.owned_draft(rid)

    def delete_asset(self,rid,row):
        current=asset_rows(self.destination(rid,row["name"])).get(row["name"])
        require(current is not None and same(exact_asset(current),exact_asset(row)),"Asset DELETE CAS failed")
        self.request(f'releases/assets/{row["id"]}',"DELETE")
        require(row["name"] not in asset_rows(self.destination(rid,row["name"])),"Asset deletion readback")

    def upload(self,rid,name,data):
        require(0<len(data)<=LIMITS[name],"Invalid upload size")
        require(name not in asset_rows(self.destination(rid,name)),"Asset already present")
        r=self.request(UPLOAD+str(rid)+"/assets?name="+quote(name),"POST",data)
        require(r.get("name")==name and matches(data,r),"Uploaded asset digest mismatch")
        live=asset_rows(self.destination(rid,name)).get(name)
        require(live is not None and same(exact_asset(r),exact_asset(live)),"Upload readback CAS")

    def probe(self,marker,baseline,candidate):
        require(marker==self.marker and self.probe_id is None,"Probe identity")
        cas(self.get,self.plan)
        r=self.request("releases","POST",{"tag_name":self.probe_tag,"target_commitish":self.plan["receipt"]["candidate"]["sourceSha"],
            "name":"Stable v1 — изолированная проверка отката","body":self.marker,"draft":True,"prerelease":True,"make_latest":"false"})
        require(positive(r.get("id")) and r["id"] not in (self.stable,self.preview),"Invalid draft ID")
        self.probe_id=r["id"]
        try:
            self.owned_draft(self.probe_id)
            for wanted in (baseline,candidate,baseline):
                for name in sorted(FILES-{"update.json"})+["update.json"]:
                    row=asset_rows(self.owned_draft(self.probe_id)).get(name)
                    if row and matches(wanted[name],row):continue
                    if row:self.delete_asset(self.probe_id,row)
                    self.upload(self.probe_id,name,wanted[name])
                rows=asset_rows(self.owned_draft(self.probe_id))
                require(set(rows)==FILES and all(self.download(rows[n])==wanted[n] for n in FILES),"Draft byte verification failed")
                cas(self.get,self.plan)
        finally:
            self.owned_draft(self.probe_id)
            self.request(f"releases/{self.probe_id}","DELETE")
            try:self.get(f"releases/{self.probe_id}")
            except HTTPError as e:require(e.code==404,"Draft deletion could not be verified")
            else:raise ValueError("Draft still exists")
        return {"pass":True,"draftReleaseId":self.probe_id,"deleted":True,"transaction":marker,"sha256":hashes(baseline)}

def read_audit_payload(remote,plan,audit):
    """Recovery reads the original immutable audit, never the changed public channel."""
    pin=audit["backup"]
    data=remote.download_path(f'actions/artifacts/{pin["id"]}/zip',pin["size"])
    with tempfile.TemporaryDirectory() as td:
        p=Path(td)/"audit.zip";p.write_bytes(data)
        files=checked_zip(p,pin["sha256"],BUNDLE_FILES,MAX,lambda n:32*1024*1024 if n.endswith(".exe") else 256*1024)
    return ({n:files["candidate/"+n] for n in FILES},{n:files["stable/"+n] for n in FILES})

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation",choices=["check","publish","recover-local","check-recovery","recover-remote"])
    parser.add_argument("--root",type=Path,required=True)
    parser.add_argument("--source",type=Path)
    args=parser.parse_args();env=os.environ
    if args.operation in ("check-recovery","recover-remote"):
        plan,audit,req=(read_json((ROOT/p).read_bytes()) for p in (PLAN,AUDIT,REQUEST))
        head=command("git","rev-parse","HEAD").decode().strip()
        parents=command("git","show","-s","--format=%P",head).decode().split()
        require(len(parents)==1,"Recovery commit must have one parent")
        changed=command("git","diff","--name-only",parents[0],head).decode().splitlines()
        prior=read_json(command("git","show",parents[0]+":"+REQUEST))
        # Verify the original activation really was a single-file child.
        oldparents=command("git","show","-s","--format=%P",parents[0]).decode().split()
        require(oldparents==[prior.get("reviewedHead")] and command("git","diff","--name-only",oldparents[0],parents[0]).decode().splitlines()==[REQUEST],
                "Failed activation was not the approved one-file child")
        reader=Remote(env.get("GH_TOKEN"),plan,env)
        bound,approval,oldenv=bind_remote_recovery(plan,audit,req,prior,env,head,parents,changed,reader.get)
        require(reader.get("git/ref/heads/"+BRANCH)["object"]["sha"]==head,"Recovery branch moved")
        r=Remote(env.get("GH_TOKEN"),bound,oldenv,write=args.operation=="recover-remote")
        candidate,baseline=read_audit_payload(r,bound,audit)
        tx=Transaction(r,bound,baseline,candidate,approval,oldenv,args.root)
        state,_,_=tx.state()  # rejects any newer/foreign release before writes
        if args.operation=="check-recovery":
            print("Exact failed-run recovery preflight PASS:",state);return
        args.root.mkdir(parents=True,exist_ok=True)
        tx.rollback();return
    active=activation(env)
    if active is None:
        print("Stable v1 IDLE — no approval");return
    plan,approval,audit=active
    r=Remote(env.get("GH_TOKEN"),plan,env,write=args.operation!="check")
    if args.operation=="recover-local":
        journal=args.root/"transaction.json"
        if not journal.exists():return
        candidate,baseline=read_audit_payload(r,plan,audit)
        tx=Transaction(r,plan,baseline,candidate,approval,env,args.root)
        require(same(read_json(journal.read_bytes()),{"transaction":tx.marker,"plan":plan}),"Recovery journal mismatch")
        tx.rollback();return
    result=preflight(r.get,r.download_path,plan)
    candidate,baseline,audit_result=verify_audit(r.get,r.download_path,plan,audit)
    args.root.mkdir(parents=True,exist_ok=True)
    (args.root/"preflight.json").write_text(json.dumps({"preflight":result,"audit":audit_result}),encoding="utf-8")
    if args.operation=="check":return
    require(args.source is not None and os.name=="nt","Real acceptance requires Windows and exact source")
    from protected_stable_e2e_v1 import prepare, run_e2e
    e2e=prepare(args.source,args.root,plan,r.get)
    tx=Transaction(r,plan,baseline,candidate,approval,env,args.root)
    # The original delivery archive was explicitly verified by preflight;
    # the fresh independently proven audit contains the same baseline bytes.
    def durable():
        return {"stableHashes":plan["receipt"]["stableHashes"],
                "backupArtifactId":plan["receipt"]["backupArtifactId"],
                "backupArchiveSha256":plan["receipt"]["backupArchiveSha256"],"baseline":baseline}
    def probe(*values):
        proof=r.probe(*values)
        (args.root/"rollback-probe.json").write_text(json.dumps(proof),encoding="utf-8")
        return proof
    tx.publish(durable,probe,lambda:run_e2e(e2e,args.root,baseline,candidate))

if __name__=="__main__":
    main()
