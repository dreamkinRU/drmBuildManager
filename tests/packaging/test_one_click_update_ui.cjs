const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname,'../../portable-next/ui/app.js'),'utf8').replace(/\r\n/g,'\n');
const start = source.indexOf('function renderAppUpdate()');
const end = source.indexOf("$('appUpdate').onclick=updateApp;",start);
assert.ok(start>=0&&end>start,'Actual updater UI must be present');
const updater = source.slice(start,end);
const newer = {available:true,preview:true,newerInstalled:false,currentVersion:'0.1.25',stableVersion:'0.1.25',version:'0.1.26',sourceSha:'a'.repeat(40),manifestId:'b'.repeat(64)};
const repair = {version:'0.1.25',sourceSha:'c'.repeat(40),manifestId:'d'.repeat(64)};
function harness({response=newer,choices=[true],enabled=false}={}){
 const nodes=new Map(),calls=[],messages=[],logs=[];
 const $=id=>{if(!nodes.has(id))nodes.set(id,{textContent:'',disabled:false,checked:enabled});return nodes.get(id);};
 const dialog=$('appUpdateConfirm');let closeListener;
 dialog.addEventListener=(event,listener)=>{assert.equal(event,'close');closeListener=listener;dialog.closeForTest=()=>{dialog.returnValue='cancel';listener();};};
 dialog.removeEventListener=()=>{closeListener=null;};
 $('appUpdateCancel').focus=()=>{};
 dialog.showModal=()=>{
  messages.push($('appUpdateConfirmText').textContent);
  queueMicrotask(()=>{dialog.returnValue=choices.shift()===true?'accept':'cancel';const closed=closeListener;closeListener=null;closed();});
 };
 const context=vm.createContext({$,settings:{theme:'dark',previewUpdates:enabled},busy:false,building:false,updating:false,appUpdating:false,devBusy:false,devActive:()=>false,render:()=>{},log:s=>logs.push(s),
  window:{confirm:()=>{throw Error('Unexpected native confirm');},alert:s=>{throw Error('Unexpected alert: '+s);}},
  invoke:async(name,args)=>{calls.push({name,args:JSON.parse(JSON.stringify(args))});if(name==='check_app_update')return {...response};if(name==='save_settings')return args.settings;if(name==='install_app_update')return {started:true};throw Error(name);}
 });
 vm.runInContext(updater,context);
 return {run:()=>vm.runInContext('updateApp()',context),calls,messages,logs,nodes,context};
}
test('Stable current + newer Preview: one click discovers Preview, explicit consent persists selection and binds exact manifest',async()=>{
 const h=harness();await h.run();
 assert.equal(h.calls[0].args.preview,false);
 assert.equal(h.messages.length,1);
 assert.match(h.messages[0],/Stable v0\.1\.25.*Preview v0\.1\.26/s);
 assert.equal(h.calls[1].name,'save_settings');
 assert.equal(h.calls[1].args.settings.previewUpdates,true);
 assert.deepEqual(h.calls[2],{name:'install_app_update',args:{confirmed:true,expectedSourceSha:newer.sourceSha,expectedManifestId:newer.manifestId,preview:true}});
});
test('Decline Preview from healthy Stable: no settings write or install',async()=>{
 const h=harness({choices:[false]});await h.run();
 assert.equal(h.calls.length,1);
 assert.equal(h.context.settings.previewUpdates,false);
 assert.equal(h.nodes.get('appUpdateStatus').textContent,'Отменено');
});
test('Decline Preview and explicitly select Stable repair: keeps channel and uses Stable receipt',async()=>{
 const h=harness({response:{...newer,stableRepair:repair},choices:[false,true]});await h.run();
 assert.equal(h.messages.length,2);
 assert.match(h.messages[1],/Остаться на Stable/);
 assert.equal(h.context.settings.previewUpdates,false);
 assert.deepEqual(h.calls[1],{name:'install_app_update',args:{confirmed:true,expectedSourceSha:repair.sourceSha,expectedManifestId:repair.manifestId,preview:false}});
});
test('Decline both preview and stable repair: no changes',async()=>{
 const h=harness({response:{...newer,stableRepair:repair},choices:[false,false]});await h.run();
 assert.equal(h.calls.length,1);
 assert.equal(h.context.settings.previewUpdates,false);
});
test('Preview lookup failure is visible, not reported as full channel success',async()=>{
 const h=harness({response:{...newer,available:false,preview:false,version:'0.1.25',previewCheckError:'offline'}});await h.run();
 assert.equal(h.nodes.get('appUpdateStatus').textContent,'Stable актуален · Preview не проверен');
 assert.match(h.logs.join('\n'),/offline/);
 assert.equal(h.calls.length,1);
});
test('Stable repair remains available when Preview lookup fails',async()=>{
 const h=harness({response:{...newer,...repair,available:true,preview:false,previewCheckError:'offline'}});await h.run();
 assert.equal(h.calls[1].name,'install_app_update');
 assert.equal(h.calls[1].args.preview,false);
 assert.match(h.logs.join('\n'),/offline/);
});
test('Explicit Preview preference stays Preview without changing preferences',async()=>{
 const h=harness({enabled:true});await h.run();
 assert.equal(h.calls[0].args.preview,true);
 assert.equal(h.calls[1].name,'install_app_update');
 assert.equal(h.calls[1].args.preview,true);
});
test('Newer installed version cannot be downgraded',async()=>{
 const h=harness({response:{...newer,currentVersion:"0.1.27",newerInstalled:true,available:false}});await h.run();
 assert.equal(h.calls.length,1);
 assert.match(h.logs.join('\n'),/понижение запрещено/);
});

test('App updater consent waits for explicit DOM dialog close before touching settings or install',async()=>{
 const h=harness();const d=h.nodes.get('appUpdateConfirm');let shown=false;d.showModal=()=>{shown=true;};
 const running=h.run();await new Promise(resolve=>setImmediate(resolve));
 assert.equal(shown,true);assert.equal(d.returnValue,'cancel');
 assert.equal(h.calls.length,1);assert.equal(h.context.settings.previewUpdates,false);
 assert.equal(h.nodes.get('appUpdateAccept').textContent,'Перейти на Preview');
 // Complete the pending dialog with default cancel instead of accepting.
 const close=h.nodes.get('appUpdateConfirm').closeForTest;
 close();await running;assert.equal(h.calls.length,1);
});

test('Updater refuses concurrent build or source operation',async()=>{
 for(const flag of ['busy','building','updating','appUpdating']){
  const h=harness();
  h.context[flag]=true;
  await h.run();
  assert.equal(h.calls.length,0,flag);
  assert.equal(h.messages.length,0,flag);
 }
});

test('DEV blocks public updater before any IPC',async()=>{
 const h=harness();h.context.devActive=()=>true;await h.run();
 assert.equal(h.calls.length,0);
 vm.runInContext('renderAppUpdate()',h.context);
 assert.equal(h.nodes.get('appUpdate').disabled,true);
 assert.match(h.nodes.get('appUpdate').textContent,/DEV/);
});

test('DEV activation during consent prevents channel write and install',async()=>{
 const h=harness();const d=h.nodes.get('appUpdateConfirm'),show=d.showModal;
 d.showModal=()=>{h.context.devActive=()=>true;show();};
 await h.run();
 assert.equal(h.calls.length,1);
 assert.equal(h.context.settings.previewUpdates,false);
 assert.match(h.nodes.get('appUpdateStatus').textContent,/DEV/);
});
test('DEV rendering refreshes public updater state',()=>{
 const start=source.indexOf('function renderDev(){');
 const end=source.indexOf('const devCssRequests',start);
 assert.ok(start>=0&&end>start);
 assert.match(source.slice(start,end),/renderAppUpdate\(\);/);
});
