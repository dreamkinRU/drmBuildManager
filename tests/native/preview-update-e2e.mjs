// Runs only on an isolated Windows CI runner against the actual public Preview assets.
import {spawn,execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {promises as fs} from "node:fs";
import {createServer} from "node:net";
import os from "node:os";
import path from "node:path";
import assert from "node:assert/strict";
const [baselineDir,acceptedDir,evidenceFile]=process.argv.slice(2).map(p=>path.resolve(p));
const readManifest=async dir=>JSON.parse(await fs.readFile(path.join(dir,"update.json"),"utf8"));
const old=await readManifest(baselineDir), next=await readManifest(acceptedDir);
assert.equal(old.version,"0.1.3");
assert.equal(next.version,"0.1.4");
const root=await fs.mkdtemp(path.join(os.tmpdir(),"dbm-preview-e2e-"));
const exe=path.join(root,"drmbuildmanager.exe");
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const sha=async file=>createHash("sha256").update(await fs.readFile(file)).digest("hex");
const verify=async(file,entry)=>{
  assert.equal((await fs.stat(file)).size,entry.bytes,entry.path+" size");
  assert.equal(await sha(file),entry.sha256.toLowerCase(),entry.path+" SHA256");
};
let child,port;
async function waitFor(fn,ms,label){
  const deadline=Date.now()+ms; let last;
  while(Date.now()<deadline){
    try{const value=await fn();if(value)return value;}catch(e){last=e;}
    await sleep(500);
  }
  throw Error(label+" timed out: "+(last?.stack||""));
}
async function evaluate(expression){
  const targets=await (await fetch("http://127.0.0.1:"+port+"/json/list",{signal:AbortSignal.timeout(2000)})).json();
  const target=targets.find(t=>t.type==="page"&&t.url.includes("tauri.localhost"))||targets.find(t=>t.type==="page");
  if(!target)throw Error("No WebView page");
  const ws=new WebSocket(target.webSocketDebuggerUrl);
  return new Promise((resolve,reject)=>{
    const timer=setTimeout(()=>{ws.close();reject(Error("CDP evaluation timeout"));},150000);
    const finish=(fn,v)=>{clearTimeout(timer);ws.close();fn(v);};
    ws.addEventListener("open",()=>ws.send(JSON.stringify({id:1,method:"Runtime.evaluate",params:{expression,awaitPromise:true,returnByValue:true}})),{once:true});
    ws.addEventListener("error",()=>finish(reject,Error("CDP socket error")),{once:true});
    ws.addEventListener("close",()=>{clearTimeout(timer);reject(Error("CDP socket closed"));},{once:true});
    ws.addEventListener("message",event=>{
      const response=JSON.parse(event.data);
      if(response.id!==1)return;
      if(response.error||response.result.exceptionDetails)finish(reject,Error(JSON.stringify(response.error||response.result.exceptionDetails)));
      else finish(resolve,response.result.result.value);
    });
  });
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
  assert.deepEqual(changed,["drmbuildmanager.exe"],"This release must download only the changed EXE");
  const settings={theme:"light",outputDirectory:root,closeOnSuccess:true,nativeJobs:2,productionBuild:false,previewUpdates:true};
  const keep={"settings.json":JSON.stringify(settings,null,2),"projects.json":"[]","logs/previous.log":"preserve existing log"};
  await fs.mkdir(path.join(root,"logs"));
  for(const [rel,value] of Object.entries(keep))await fs.writeFile(path.join(root,rel),value);
  const server=createServer(); await new Promise((r,j)=>{server.once("error",j);server.listen(0,"127.0.0.1",r);});
  port=server.address().port; await new Promise(r=>server.close(r));
  child=spawn(exe,[],{cwd:root,stdio:"ignore",env:{...process.env,DBM_CONFIG_DIR:root,WEBVIEW2_USER_DATA_FOLDER:path.join(root,"webview"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--remote-debugging-port="+port}});
  child.on("error",e=>console.error(e));
  await waitFor(async()=>await evaluate("document.getElementById('footerVersion')?.textContent==='v0.1.3' && !document.getElementById('appUpdate').disabled"),60000,"v0.1.3 GUI");
  const check=await evaluate("window.__TAURI__.core.invoke('check_app_update',{preview:true})");
  assert.equal(check.version,next.version);assert.equal(check.sourceSha,next.sourceSha);assert.equal(check.available,true);
  // Drive the real legacy button. Consent is supplied only for the expected version/channel.
  await evaluate("window.confirm=m=>m.includes('Preview')&&m.includes('0.1.4'); window.alert=m=>{window.__dbmUpdateError=m;}; document.getElementById('appUpdate').click(); true");
  await waitFor(()=>child.exitCode!==null,180000,"old process exit");
  await waitFor(async()=>await evaluate("document.getElementById('footerVersion')?.textContent==='v0.1.4' && !document.getElementById('appUpdate').disabled"),90000,"restarted v0.1.4 GUI");
  await waitFor(async()=>!(await fs.readdir(root)).some(n=>n.startsWith(".app-update-")),60000,"successful helper cleanup/health ack");
  for(const entry of next.files){
    const file=path.join(root,entry.path); await verify(file,entry);
    if(!changed.includes(entry.path))assert.equal((await fs.stat(file)).mtimeMs,before[entry.path].mtime,"Unchanged profile was rewritten");
  }
  for(const [rel,value] of Object.entries(keep))assert.equal(await fs.readFile(path.join(root,rel),"utf8"),value,"Preserve "+rel);
  const auto=await evaluate("window.__TAURI__.core.invoke('check_app_update',{preview:false})");
  assert.equal(auto.preview,true);assert.equal(auto.version,next.version);assert.equal(auto.available,false);assert.equal(auto.newerInstalled,false);
  const again=await evaluate("window.__TAURI__.core.invoke('check_app_update',{preview:true})");
  assert.equal(again.available,false);assert.equal(again.sourceSha,next.sourceSha);
  const logs=(await fs.readdir(path.join(root,"logs"))).filter(n=>n.startsWith("app-update-"));
  assert.ok(logs.length>0,"No updater helper log");
  const evidence={pass:true,sourceSha:next.sourceSha,from:old.version,to:next.version,realButton:true,publicPreview:true,changed,allSha256:true,restartHealthAck:true,unchangedMtime:true,settingsPreserved:true,projectsPreserved:true,logsPreserved:true,stableFallback:true,noFurtherUpdate:true,platform:process.platform};
  await fs.writeFile(evidenceFile,JSON.stringify(evidence,null,2)); console.log(JSON.stringify(evidence));
}finally{
  // Restrict cleanup to the executable in the isolated test directory.
  try{execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command","Get-Process drmbuildmanager -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:DBM_E2E_EXE } | Stop-Process -Force"],{env:{...process.env,DBM_E2E_EXE:exe},stdio:"ignore"});}catch{}
  await sleep(1000);await fs.rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:500}).catch(()=>{});
}
