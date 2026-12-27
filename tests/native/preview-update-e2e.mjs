// Runs only on an isolated Windows CI runner against the actual public Preview assets.
import {spawn,execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {promises as fs} from "node:fs";
import os from "node:os";
import path from "node:path";
import assert from "node:assert/strict";
import {fileURLToPath} from "node:url";
const [baselineDir,acceptedDir,evidenceFile]=process.argv.slice(2,5).map(p=>path.resolve(p));
const legacyRollback=process.argv[5]==='legacy-rollback';
const bridgeMode=['bridge','bridge-rollback'].includes(process.argv[5]);
const injectRollback=legacyRollback||process.argv[5]==='bridge-rollback';
const helperOnly=process.argv[5]==='helper';
const stableDiscovery=process.argv[5]==='stable-discovery';
const mode=legacyRollback?'legacy-inherited-rollback':bridgeMode?'external-legacy-bridge':helperOnly?'published-payload-real-helper':stableDiscovery?'stable-current-discovers-preview':'actual-button';
const readManifest=async dir=>JSON.parse(await fs.readFile(path.join(dir,"update.json"),"utf8"));
const old=await readManifest(baselineDir), next=await readManifest(acceptedDir);
const versionParts=v=>{assert.match(v,/^\d+\.\d+\.\d+$/);return v.split(".").map(Number);};
const a=versionParts(old.version), b=versionParts(next.version);
assert.ok(b.some((v,i)=>v>a[i]&&b.slice(0,i).every((n,j)=>n===a[j])),"Preview must be newer than Stable");
const root=await fs.mkdtemp(path.join(os.tmpdir(),"dbm-preview-e2e-"));
const exe=path.join(root,"drmbuildmanager.exe");
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const sha=async file=>createHash("sha256").update(await fs.readFile(file)).digest("hex");
const verify=async(file,entry)=>{
  assert.equal((await fs.stat(file)).size,entry.bytes,entry.path+" size");
  assert.equal(await sha(file),entry.sha256.toLowerCase(),entry.path+" SHA256");
};
let child,clicker,consentEvidence;
const consentFile=path.join(root,'one-click-consent.json');
const exited=p=>p.exitCode!==null||p.signalCode!==null;
// Match Explorer/Windows PowerShell 5.1 instead of inheriting pwsh 7 module paths through Node.
const winPsModules=[path.join(process.env.SystemRoot||'C:\\Windows','System32','WindowsPowerShell','v1.0','Modules'),path.join(process.env.ProgramFiles||'C:\\Program Files','WindowsPowerShell','Modules')].join(';');
const appEnv={...process.env,PSModulePath:winPsModules,DBM_CONFIG_DIR:root,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--force-renderer-accessibility'};
for(const key of Object.keys(appEnv))if(key.startsWith('DBM_UPDATE_'))delete appEnv[key];
if(injectRollback)appEnv.DBM_UPDATE_MODE='rollback';
const uiaScript=fileURLToPath(new URL('./preview-uia.ps1',import.meta.url));
async function waitFor(fn,ms,label){
  const deadline=Date.now()+ms; let last;
  while(Date.now()<deadline){
    try{const value=await fn();if(value)return value;}catch(e){last=e;}
    await sleep(500);
  }
  throw Error(label+" timed out: "+(last?.stack||""));
}
function uia(action,pid){
  const args=["-NoProfile","-NonInteractive","-File",uiaScript,"-Action",action,"-AppPid",String(pid)];
  if(stableDiscovery&&action==="confirm")args.push("-ConsentReceipt",consentFile,"-ExpectedVersion",next.version);
  const output=execFileSync("powershell.exe",args,{encoding:"utf8",timeout:15000,windowsHide:true});
  return JSON.parse(output.trim());
}
function click(pid){
  // InvokePattern may wait for a modal confirmation; use a separate process.
  clicker=spawn("powershell.exe",["-NoProfile","-NonInteractive","-File",uiaScript,"-Action","click","-AppPid",String(pid)],{stdio:"inherit",windowsHide:true});
}
function livePids(){
  const output=execFileSync("pwsh",["-NoProfile","-NonInteractive","-Command","@((Get-Process drmbuildmanager -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:DBM_E2E_EXE }).Id) | ConvertTo-Json -Compress"],{env:{...process.env,DBM_E2E_EXE:exe},encoding:"utf8",timeout:10000,windowsHide:true}).trim();
  return output?[JSON.parse(output)].flat().filter(Number.isInteger):[];
}
function ready(pid,version){
  const data=uia("snapshot",pid);
  if(!data.names.some(n=>n.includes("v"+version)) || !data.updateEnabled)throw Error("Window accessibility: "+JSON.stringify(data));
  return true;
}
async function start(version){
  const p=spawn(exe,[],{cwd:root,stdio:"ignore",env:appEnv});
  p.on("error",e=>console.error(e));
  console.log("Started Builder PID "+p.pid+" for "+version);
  await waitFor(()=>{if(exited(p))throw Error("Builder exited "+p.exitCode+" "+p.signalCode);return ready(p.pid,version);},90000,version+" GUI");
  return p;
}

try{
  const before={};
  for(const entry of old.files){
    const from=path.join(baselineDir,entry.asset), to=path.join(root,entry.path);
    await verify(from,entry); await fs.mkdir(path.dirname(to),{recursive:true}); await fs.copyFile(from,to);
    before[entry.path]={sha:await sha(to),mtime:(await fs.stat(to)).mtimeMs};
  }
  for(const entry of next.files)await verify(path.join(acceptedDir,entry.asset),entry);
  const changed=next.files.filter(f=>before[f.path].sha!==f.sha256.toLowerCase()).map(f=>f.path);
  assert.ok(changed.includes("drmbuildmanager.exe"),"New version must change EXE");
  const settings={theme:"light",outputDirectory:root,closeOnSuccess:true,nativeJobs:2,productionBuild:false,previewUpdates:!stableDiscovery};
  const keep={"settings.json":JSON.stringify(settings,null,2),"projects.json":"[]","logs/previous.log":"preserve existing log"};
  await fs.mkdir(path.join(root,"logs"));
  for(const [rel,value] of Object.entries(keep))await fs.writeFile(path.join(root,rel),value);
  // Verify that the exact helper host can discover its system SHA-256 cmdlet.
  execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command","Get-Command Get-FileHash -ErrorAction Stop | Out-Null"],{env:appEnv,stdio:"inherit"});
  child=await start(old.version);
  if(stableDiscovery){
    // Prove actual cancel does not select Preview or touch the installed bytes.
    click(child.pid);
    await waitFor(()=>uia("cancel-preview",child.pid).cancelled,90000,"decline actual Preview dialog");
    await waitFor(()=>{
      const view=uia("snapshot",child.pid);
      if(view.names.some(n=>n.includes("переход или обновление отменены; канал не изменён")))return true;
      return uia("cancel-repair",child.pid).cancelled;
    },90000,"decline optional Stable repair");
    await waitFor(()=>uia("snapshot",child.pid).names.some(n=>n.includes("переход или обновление отменены; канал не изменён")),30000,"cancelled without updates");
    assert.equal(await sha(exe),before["drmbuildmanager.exe"].sha,"Declined update changed EXE");
    for(const [rel,value] of Object.entries(keep))assert.equal(await fs.readFile(path.join(root,rel),"utf8"),value,"Declined update changed "+rel);
    console.log("Actual Preview cancellation: old EXE and all settings/user files unchanged");
  }
  if(bridgeMode){
    const script=fileURLToPath(new URL("../../tools/recovery/bridge-preview-020.ps1",import.meta.url));
    const bridgeLog=await fs.open(path.join(root,"logs","app-update-bridge.log"),"w");
    const helper=spawn("powershell.exe",["-NoProfile","-NonInteractive","-File",script,"-Root",root,"-Payload",acceptedDir,"-Baseline",baselineDir,"-OwnerPid",String(child.pid)],{cwd:root,stdio:["ignore",bridgeLog.fd,bridgeLog.fd],env:appEnv});
    await bridgeLog.close();
    helper.on("error",console.error);
    await waitFor(async()=>{if(exited(helper))throw Error("Bridge exited before staging: "+helper.exitCode);const stages=(await fs.readdir(root)).filter(n=>n.startsWith(".app-update-"));for(const s of stages){try{const j=JSON.parse(await fs.readFile(path.join(root,s,"journal.json"),"utf8"));if(j.phase==="started")return true;}catch{}}return false;},30000,"external bridge staged and locked");
    child.kill();
    await waitFor(()=>exited(helper),120000,"external bridge exit");
    assert.equal(helper.exitCode,0,"external bridge failed");
  }else if(helperOnly){
    // Use real downloaded release bytes with the exact production helper, not a synthetic EXE.
    // The old instance is stopped explicitly; this test does not claim the old button installed it.
    const stage=path.join(root,".app-update-ci-"+Date.now());
    const hashes={};
    for(const entry of next.files.filter(f=>changed.includes(f.path))){
      const dest=path.join(stage,"new",entry.path);
      await fs.mkdir(path.dirname(dest),{recursive:true});
      await fs.copyFile(path.join(acceptedDir,entry.asset),dest);
      await verify(dest,entry);hashes[entry.path]=entry.sha256;
    }
    const script=await fs.readFile(fileURLToPath(new URL("../../portable-next/src/app_update_helper.ps1",import.meta.url)),"utf8");
    const helper=spawn("powershell.exe",["-NoProfile","-NonInteractive","-Command",script],{cwd:root,stdio:"inherit",env:{...appEnv,DBM_UPDATE_ROOT:root,DBM_UPDATE_STAGE:stage,DBM_UPDATE_PID:String(child.pid),DBM_UPDATE_FILES:changed.join(";"),DBM_UPDATE_HASHES:JSON.stringify(hashes)}});
    helper.on("error",console.error);
    child.kill();
    await waitFor(()=>helper.exitCode!==null,120000,"actual production helper exit");
    assert.equal(helper.exitCode,0,"actual production helper failed");
  }else{
    click(child.pid);
    const readConsent=async()=>{
      try{return JSON.parse(await fs.readFile(consentFile,"utf8"));}
      catch(error){if(error.code==="ENOENT")return null;throw error;}
    };
    const consent=await waitFor(async()=>{
      if(stableDiscovery){
        // The confirmation may close the old WebView before its UIA RPC returns.
        // Never infer consent from process exit: require a real dialog/button receipt.
        let proof=await readConsent();
        if(!proof){
          if(exited(child)||!livePids().includes(child.pid))throw Error("Process exited without real Preview dialog evidence");
          try{uia("confirm",child.pid);}catch(error){console.log("UIA confirmation return: "+String(error).slice(0,500));}
          proof=await readConsent();
        }
        if(!proof)return false;
        assert.equal(proof.attempted,true);
        assert.equal(proof.appPid,child.pid);
        assert.equal(proof.expectedVersion,next.version);
        assert.equal(proof.button,"Перейти на Preview");
        assert.ok(proof.controlledDom&&proof.ownedWindow&&proof.dialogPid===child.pid&&proof.cancelCount===1,"Not the controlled Preview consent dialog");
        consentEvidence=proof;
        console.log("Explicit Preview dialog/button receipt: "+JSON.stringify(proof));
        return "explicit dialog confirmation invoked";
      }
      if(exited(child)||!livePids().includes(child.pid))return "old process exited";
      const r=uia("confirm",child.pid);
      if(!r.confirmed)throw Error("Dialog/accessibility: "+JSON.stringify(r));
      return "explicit dialog confirmation";
    },120000,"actual update confirmation or process exit");
    console.log("Old v"+old.version+" button result: "+consent);
  }
  await waitFor(()=>exited(child)||!livePids().includes(child.pid),180000,"old process exit");
  const newPid=await waitFor(()=>livePids().find(pid=>pid!==child.pid),90000,"restarted process");
  console.log("Restarted Builder PID "+newPid);
  if(legacyRollback){
    await waitFor(()=>ready(newPid,old.version),90000,"legacy rollback relaunched old GUI");
    await waitFor(async()=>!(await fs.readdir(root)).some(n=>n.startsWith(".app-update-")),60000,"legacy stage cleanup");
    for(const entry of old.files)await verify(path.join(root,entry.path),entry);
    for(const [rel,value] of Object.entries(keep))assert.equal(await fs.readFile(path.join(root,rel),"utf8"),value,"Preserve "+rel);
    const logs={};
    for(const name of (await fs.readdir(path.join(root,"logs"))).filter(n=>n.startsWith("app-update-")))logs[name]=(await fs.stat(path.join(root,"logs",name))).size;
    assert.ok(Object.keys(logs).length>0,"Expected real updater log");
    assert.ok(Object.values(logs).every(n=>n===0),"Expected silent rollback logs");
    const evidence={pass:true,reproduced:true,mode,from:old.version,detected:next.version,installed:old.version,oldSha:await sha(exe),sourceSha:next.sourceSha,realButton:true,emptyLogs:logs,stageCleaned:true};
    await fs.writeFile(evidenceFile,JSON.stringify(evidence,null,2)); console.log(JSON.stringify(evidence));
  }else{
  await waitFor(()=>ready(newPid,next.version),90000,"restarted Preview GUI");
  await waitFor(async()=>!(await fs.readdir(root)).some(n=>n.startsWith(".app-update-")),60000,"successful helper cleanup/health ack");
  for(const entry of next.files){
    const file=path.join(root,entry.path); await verify(file,entry);
    if(!changed.includes(entry.path))assert.equal((await fs.stat(file)).mtimeMs,before[entry.path].mtime,"Unchanged profile was rewritten");
  }
  for(const [rel,value] of Object.entries(keep)){
    const actual=await fs.readFile(path.join(root,rel),"utf8");
    if(stableDiscovery&&rel==="settings.json")assert.deepEqual(JSON.parse(actual),{...settings,previewUpdates:true},"Only explicitly accepted channel preference may change");
    else assert.equal(actual,value,"Preserve "+rel);
  }
  if(!helperOnly){
  console.log((bridgeMode?"External bridge":"Actual button")+" upgrade verified: SHA256, new GUI, health ack, unchanged profiles and preserved user files");
  if(stableDiscovery)console.log("Stable preference false -> explicit Preview consent -> persisted Preview preference true: PASS");
  click(newPid);
  await waitFor(()=>{const snapshot=uia("snapshot",newPid);if(!snapshot.names.some(n=>n.includes("App update: уже установлена актуальная версия "+next.version+" · Preview · "+next.sourceSha.slice(0,12))))throw Error(JSON.stringify(snapshot));return true;},120000,"no further update");
  console.log("Repeated Preview check: installed candidate is current");
  // Exercise the new Stable -> Preview discovery using the actual public manifests.
  // Change only the isolated test configuration after verifying byte-for-byte preservation.
  execFileSync("pwsh",["-NoProfile","-NonInteractive","-Command","Stop-Process -Id "+newPid+" -Force"],{windowsHide:true});
  await waitFor(()=>!livePids().includes(newPid),10000,"close restarted app");
  await fs.writeFile(path.join(root,"settings.json"),JSON.stringify({...settings,previewUpdates:false},null,2));
  const stableCheck=await start(next.version);
  click(stableCheck.pid);
  await waitFor(()=>uia("snapshot",stableCheck.pid).names.some(n=>n.includes("App update: уже установлена актуальная версия "+next.version+" · Preview · "+next.sourceSha.slice(0,12))),120000,"stable fallback to current Preview");
  const logs=(await fs.readdir(path.join(root,"logs"))).filter(n=>n.startsWith("app-update-"));
  assert.ok(logs.length>0,"No updater helper log");
  }
  const evidence={pass:true,sourceSha:next.sourceSha,from:old.version,to:next.version,realButton:!helperOnly&&!bridgeMode,mode,publicPreview:true,stableDiscovery,explicitPreviewConsent:stableDiscovery?!!consentEvidence:null,explicitPreviewCancellation:stableDiscovery?true:null,consentEvidence:consentEvidence||null,changed,allSha256:true,restartHealthAck:true,unchangedMtime:true,settingsPreserved:true,projectsPreserved:true,logsPreserved:true,stableFallback:helperOnly?null:true,noFurtherUpdate:helperOnly?null:true,platform:process.platform};
  await fs.writeFile(evidenceFile,JSON.stringify(evidence,null,2)); console.log(JSON.stringify(evidence));
  }
}catch(error){
  const logs={};
  try{for(const name of (await fs.readdir(path.join(root,"logs"))).filter(n=>n.startsWith("app-update-"))){logs[name]=(await fs.readFile(path.join(root,"logs",name),"utf8")).slice(-4000);}}catch{}
  const transaction={};
  try{for(const name of await fs.readdir(root)){if(name.startsWith(".app-update-")){try{transaction[name]=JSON.parse(await fs.readFile(path.join(root,name,"journal.json"),"utf8"));}catch{}}else if(/\.exe(?:\.new|\.restore|\.atomic-backup)?$/.test(name)){try{transaction[name]={sha256:await sha(path.join(root,name)),bytes:(await fs.stat(path.join(root,name))).size};}catch{}}}}catch{}
  const evidence={pass:false,mode,transaction,consentEvidence:consentEvidence||null,sourceSha:next.sourceSha,from:old.version,to:next.version,error:String(error),stack:error.stack,logs,oldExit:child?{code:child.exitCode,signal:child.signalCode}:null};
  console.error(JSON.stringify(evidence));
  await fs.writeFile(evidenceFile,JSON.stringify(evidence,null,2));
  throw error;
}finally{
  if(clicker && !exited(clicker))clicker.kill();
  // Restrict cleanup to the executable in the isolated test directory.
  try{execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command","Get-Process drmbuildmanager -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:DBM_E2E_EXE } | Stop-Process -Force"],{env:{...process.env,DBM_E2E_EXE:exe},stdio:"ignore"});}catch{}
  await sleep(1000);await fs.rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:500}).catch(()=>{});
}
