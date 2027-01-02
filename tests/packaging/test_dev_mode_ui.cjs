const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const devRuntime = require('../../portable-next/ui/dev-runtime.js');

const source = fs.readFileSync(path.join(__dirname, '../../portable-next/ui/app.js'), 'utf8').replace(/\r\n/g, '\n');
const sha = 'a'.repeat(40);
const nextSha = 'b'.repeat(40);
const project = {workspace:'G:\\src\\drmBuildManager',origin:'https://github.com/dreamkinRU/drmBuildManager.git',sha,branch:'develop',dirty:false,commitDate:'2027-01-01T00:00:00Z',version:'0.1.42',changedPaths:[]};

function snapshot(patch = {}) {
  return {active:true,mode:'stable',phase:'ready',project:'drmBuildManager',origin:project.origin,branch:'develop',sessionRoot:'G:\\dev\\session',workspace:project.workspace,sha,runningSha:sha,remoteSha:sha,commitDate:project.commitDate,version:project.version,classification:'none',actions:[],changedPaths:[],cacheHit:false,lastDurationMs:12,operation:'Отслеживание GitHub',recovery:null,canReturnStable:false,events:[],...patch};
}

function harness(invoke) {
  const nodes = new Map(), calls = [];
  class Element {
    constructor() { this.textContent='';this.value='';this.dataset={};this.style={};this.disabled=false;this.hidden=false;this.children=[];this.classList={toggle(){}};this.scrollTop=0;this.scrollHeight=0; }
    replaceChildren(...children) { this.children=children; }
    append(...children) { this.children.push(...children); }
    add(child) { this.children.push(child); }
    scrollIntoView() {}
    querySelectorAll() { return []; }
    addEventListener() {}
    setAttribute() {}
    focus() {}
  }
  const get = id => { if(!nodes.has(id)) nodes.set(id,new Element()); return nodes.get(id); };
  const document = {getElementById:get,createElement:()=>new Element(),querySelectorAll:()=>[],addEventListener(){},documentElement:{dataset:{}},adoptedStyleSheets:[]};
  class StyleSheet { replaceSync(css) { this.css=css;this.cssRules=css ? [css] : []; } }
  const storage = new Map();
  const location = {pathname:'/index.html',hash:'',search:'',assign(value){calls.push({name:'location.assign',args:{value}});}};
  const sessionStorage = {getItem(key){return storage.get(key)||null;},setItem(key,value){storage.set(key,String(value));},removeItem(key){storage.delete(key);}};
  const context = vm.createContext({document,console,setInterval(){},clearInterval(){},setTimeout,clearTimeout,Option:class{constructor(text,value){this.textContent=text;this.value=value;}},CSSStyleSheet:StyleSheet,DBMDevRuntime:devRuntime,URLSearchParams,
    localStorage:{getItem(){return null;},setItem(){}},navigator:{clipboard:{writeText:async()=>{}}},
    window:{__TAURI__:{core:{async invoke(name,args){calls.push({name,args});return invoke(name,args);}},event:{listen:async()=>{}}},confirm:()=>true,alert(){},location,sessionStorage}
  });
  assert.equal(source.split('\ninit();\n').length,2);
  vm.runInContext(source.replace('\ninit();\n','\n'),context);
  vm.runInContext(`active=${JSON.stringify(project)};$('devBranch').value='develop';`,context);
  return {context,calls,get,run:script=>vm.runInContext(script,context)};
}

test('DEV starts once with the selected feature branch and measures command acceptance',async()=>{
  const h=harness(async(name,args)=>{
    if(name==='dev_start')return snapshot({phase:'starting',branch:args.branch,operation:'Запрос принят'});
    throw Error('Unexpected invoke: '+name);
  });
  await h.run("beginDev('feature/agent-2')");
  assert.equal(h.calls.length,1);
  assert.equal(h.calls[0].name,'dev_start');
  assert.equal(h.calls[0].args.workspace,project.workspace);
  assert.equal(h.calls[0].args.branch,'feature/agent-2');
  assert.equal(h.calls[0].args.cacheOnly,false);
  assert.equal(h.run('devSnapshot.branch'),'feature/agent-2');
  assert.ok(h.run('devOperationMs')<=1000);
  assert.equal(h.calls.some(call=>call.name==='start_build'),false);
});

test('Branch switch preserves one DEV command and Stop returns to Stable',async()=>{
  const h=harness(async(name,args)=>{
    if(name==='dev_start')return snapshot({branch:args.branch,phase:'starting'});
    if(name==='dev_stop')return snapshot({active:false,phase:'stopped',operation:'Stable'});
    throw Error('Unexpected invoke: '+name);
  });
  h.run('devSnapshot=' + JSON.stringify(snapshot({canReturnStable:true,mode:'dev'})) + ';');
  await h.run("beginDev('feature/agent-3')");
  assert.equal(h.calls[0].name,'dev_start');
  assert.equal(h.calls[0].args.branch,'feature/agent-3');
  await h.run('stopDev()');
  assert.equal(h.calls[1].name,'dev_stop');
  assert.equal(h.run('devSnapshot.active'),false);
  assert.equal(h.calls.some(call=>call.name==='start_build'),false);
});

test('CSS revision is applied once without Core or Stable build',async()=>{
  let assetCalls=0;
  const h=harness(async(name,args)=>{
    if(name==='dev_status')return snapshot({sha:nextSha,runningSha:sha,classification:'frontend-css',phase:'ready',canReturnStable:true,mode:'dev'});
    if(name==='dev_frontend_asset'){assetCalls++;assert.equal(args.asset,'style.css');return ' :root{--dev-live:1}';}
    throw Error('Unexpected invoke: '+name);
  });
  await h.run('pollDev()');
  await h.run('pollDev()');
  assert.equal(assetCalls,1);
  assert.equal(h.run('devCssSha'),JSON.stringify([snapshot().sessionRoot,'develop',nextSha]));
  assert.equal(h.context.document.adoptedStyleSheets.length,1);
  assert.match(h.context.document.adoptedStyleSheets[0].css,/dev-live/);
  assert.equal(h.calls.some(call=>call.name==='start_build'||call.name==='dev_start'),false);
});

test('Stable host never applies DEV CSS or requests its asset',async()=>{
  let assetCalls=0;
  const h=harness(async(name,args)=>{
    if(name==='dev_status')return snapshot({sha:nextSha,classification:'frontend-css',phase:'ready',canReturnStable:false,mode:'stable'});
    if(name==='dev_frontend_asset'){assetCalls++;return 'body{display:none}';}
    throw Error('Unexpected invoke: '+name);
  });
  await h.run('pollDev()');
  assert.equal(assetCalls,0);
  assert.equal(h.context.document.adoptedStyleSheets.length,0);
  assert.equal(h.run('devCssSha'),'');
});

test('Start failure remains visible and never falls back to a Stable build',async()=>{
  const h=harness(async name=>{if(name==='dev_start')throw Error('GitHub unavailable');throw Error('Unexpected invoke: '+name);});
  await h.run("beginDev('develop')");
  assert.equal(h.run('devSnapshot.active'),false);
  assert.equal(h.run('devSnapshot.phase'),'failed');
  assert.match(h.run('devSnapshot.operation'),/GitHub unavailable/);
  assert.equal(h.calls.some(call=>call.name==='start_build'),false);
});

test('Active DEV disables Stable build actions and panel exposes revision evidence',async()=>{
  const h=harness(async name=>{throw Error('Unexpected invoke: '+name);});
  h.run(`devSnapshot=${JSON.stringify(snapshot({classification:'core',cacheHit:true,changedPaths:['portable-next/src/main.rs']}))};availableProfiles=[{id:'builder',compatible:true,sourceSha:'${sha}',steps:1}];selectedProfile='builder';profileError='';renderDev();renderBuildActions();`);
  assert.equal(h.get('overviewBuildOnly').disabled,true);
  assert.equal(h.get('devToggle').textContent,'Остановить DEV');
  assert.match(h.get('devRevision').textContent,new RegExp(sha));
  assert.match(h.get('devClassification').textContent,/Core cache hit/);
  assert.equal(h.get('devChanges').hidden,false);
});

test('Runtime frontend revision never uses the CSS path or requests a JS bundle',async()=>{
  const h=harness(async(name)=>{
    if(name==='dev_status')return snapshot({sha:nextSha,runningSha:sha,classification:'frontend-core',phase:'ready',canReturnStable:true,mode:'dev'});
    throw Error('Unexpected invoke: '+name);
  });
  await h.run('pollDev()');
  assert.equal(h.run('devCssSha'),'');
  assert.equal(h.context.document.adoptedStyleSheets.length,0);
  assert.equal(h.calls.some(call=>call.name==='dev_frontend_bundle'||call.name==='dev_frontend_asset'||call.name==='start_build'),false);
});

test('JS revision stages one verified bundle and reloads only the frontend',async()=>{
  let bundleCalls=0;
  const html=fs.readFileSync(path.join(__dirname,'../../portable-next/ui/index.html'),'utf8');
  const h=harness(async(name,args)=>{
    if(name==='dev_status')return snapshot({sha:nextSha,runningSha:sha,classification:'frontend-js',phase:'ready',canReturnStable:true,mode:'dev'});
    if(name==='dev_frontend_bundle'){
      bundleCalls++;assert.equal(args.expectedSha,nextSha);
      return {schemaVersion:1,project:'drmBuildManager',sha:nextSha,html,css:'body{color:red}',javascript:source};
    }
    throw Error('Unexpected invoke: '+name);
  });
  await h.run('pollDev()');
  await h.run('pollDev()');
  assert.equal(bundleCalls,1);
  assert.equal(h.run('devBundleSha'),nextSha);
  assert.equal(h.run('devReloadPending'),true);
  assert.equal(h.calls.filter(call=>call.name==='location.assign').length,1);
  assert.equal(h.calls.find(call=>call.name==='location.assign').args.value,'?dev='+nextSha);
  assert.equal(h.calls.some(call=>call.name==='start_build'||call.name==='dev_start'||call.name==='dev_frontend_asset'),false);
});

test('Failed frontend SHA is not retried in a loop and a new SHA is allowed',async()=>{
  let bundleCalls=0;
  const h=harness(async(name)=>{
    if(name==='dev_status')return snapshot({sha:nextSha,runningSha:sha,classification:'frontend-js',phase:'ready',canReturnStable:true,mode:'dev'});
    if(name==='dev_frontend_bundle'){bundleCalls++;throw Error('unexpected');}
    throw Error('Unexpected invoke: '+name);
  });
  h.context.window.__DBM_DEV_FAILED_SHA__=nextSha;
  await h.run('pollDev()');
  assert.equal(bundleCalls,0);
  assert.equal(h.calls.some(call=>call.name==='location.assign'),false);
});

test('Studio native controls require an exact canonical origin',()=>{
  const h=harness(async name=>{throw Error('Unexpected invoke: '+name);});
  h.run(`active=${JSON.stringify({...project,origin:'https://github.com/dreamkinRU/drmLLMstudio-fork.git'})};renderDev()`);
  assert.equal(h.get('devNativeRow').hidden,true);
  h.run(`active=${JSON.stringify({...project,origin:'git@github.com:dreamkinRU/drmLLMstudio.git'})};renderDev()`);
  assert.equal(h.get('devNativeRow').hidden,false);
  assert.equal(h.run("isStudioOrigin('https://example.com/dreamkinRU/drmLLMstudio')"),false);
});

test('Studio A1 trusted root is independent from the monitored main checkout',async()=>{
  const studio={...project,workspace:'G:/src/Studio-main',origin:'https://github.com/dreamkinRU/drmLLMstudio.git',branch:'main'};
  const h=harness(async(name,args)=>{
    if(name==='choose_workspace')return 'G:/trusted/Studio-A1';
    if(name==='dev_start')return snapshot({phase:'starting',branch:args.branch});
    throw Error('Unexpected invoke: '+name);
  });
  h.run(`active=${JSON.stringify(studio)};renderDev()`);
  assert.equal(h.get('devTrustedRow').hidden,false);
  await h.get('devTrustedBrowse').onclick();
  await h.run("beginDev('develop')");
  assert.equal(h.calls[1].args.workspace,studio.workspace);
  assert.equal(h.calls[1].args.trustedStudioRoot,'G:/trusted/Studio-A1');
  assert.equal(h.calls[1].args.branch,'develop');
  h.run(`active=${JSON.stringify(project)};devSnapshot=null;renderDev()`);
  assert.equal(h.get('devTrustedRow').hidden,true);
  await h.run("beginDev('develop')");
  assert.equal(h.calls[2].args.trustedStudioRoot,null);
});

test('DEV titlebar control uses the same fixed height as adjacent controls',()=>{
  const css=fs.readFileSync(path.join(__dirname,'../../portable-next/ui/style.css'),'utf8');
  assert.match(css,/\.topbar \.dev-toggle\{[^}]*height:24px;min-height:24px;max-height:24px;padding-block:0/);
});

test('Native DEV panel contains required controls and explicit scope limits',()=>{
  const html=fs.readFileSync(path.join(__dirname,'../../portable-next/ui/index.html'),'utf8');
  for(const id of ['devToggle','devBranch','devSwitch','devNativeRow','devNativeExe','devTrustedRow','devTrustedRoot','devTrustedBrowse','devState','devRevision','devVersion','devClassification','devOperation','devScope','devActions','devDuration','devRecovery','devEvents']) assert.match(html,new RegExp('id="'+id+'"'));
  assert.match(html,/Live DEV · Builder и Studio/);
  assert.match(html,/JS\/HTML — automatic frontend reload без Rust/);
  assert.match(html,/native Core-revision остаётся pending/);
  assert.match(html,/dev-runtime\.js/);
});

test('Fresh DEV page skips its running SHA across polls and accepts the next revision',async()=>{
  let current=sha;
  const h=harness(async name=>{
    if(name==='dev_status')return snapshot({sha:current,classification:'frontend-html',canReturnStable:true,mode:'dev'});
    if(name==='dev_frontend_bundle')return {schemaVersion:1,project:'drmBuildManager',sha:current,
      html:fs.readFileSync(path.join(__dirname,'../../portable-next/ui/index.html'),'utf8'),css:'body{color:red}',javascript:source};
    throw Error(name);
  });
  h.context.window.__DBM_DEV_RUNTIME_SHA__=sha;
  for(let i=0;i<3;i++)await h.run('pollDev()');
  assert.equal(h.calls.filter(c=>c.name==='dev_frontend_bundle').length,0);
  current=nextSha;
  await h.run('pollDev()');
  await h.run('pollDev()');
  assert.deepEqual(h.calls.filter(c=>c.name==='location.assign').map(c=>c.args.value),['?dev='+nextSha]);
});

test('Empty DEV stylesheet preserves the working sheet and does not mark success',async()=>{
  const h=harness(async name=>name==='dev_status'
    ? snapshot({classification:'frontend-css',canReturnStable:true,mode:'dev'}) : '');
  const working={};
  h.context.document.adoptedStyleSheets=[working];
  await h.run('pollDev()');
  assert.equal(h.run('devCssSha'),'');
  assert.equal(h.context.document.adoptedStyleSheets[0],working);
  assert.equal(h.get('devLiveStyle').textContent,'');
});

test('Concurrent CSS polls share one request and discard a stale session',async()=>{
  let resolveAsset, calls=0;
  const h=harness(async name=>{
    if(name==='dev_frontend_asset'){calls++;return new Promise(resolve=>{resolveAsset=resolve;});}
    return null;
  });
  const first=snapshot({classification:'frontend-css',canReturnStable:true,mode:'dev'});
  h.run('devSnapshot='+JSON.stringify(first));
  const pending=h.run('applyDevCss(devSnapshot)');
  await h.run('applyDevCss(devSnapshot)');
  assert.equal(calls,1);
  h.run("devSnapshot={...devSnapshot,sessionRoot:'other-session'}");
  resolveAsset('body{color:red}');
  await pending;
  assert.equal(h.context.document.adoptedStyleSheets.length,0);
  assert.equal(h.run('devCssRequests.size'),0);
  const retry=h.run('applyDevCss(devSnapshot)');
  resolveAsset('body{color:blue}');
  await retry;
  assert.equal(calls,2);
  assert.equal(h.context.document.adoptedStyleSheets.length,1);
});

test('Saved DEV discovery selects a branch without starting a build or session',async()=>{
 const h=harness(async name=>{
  assert.equal(name,'dev_saved_sessions');
  return [{id:'builder',project:'drmBuildManager',branch:'feature/recovery',runningSha:sha,phase:'ready'},
          {id:'studio',project:'drmLLMstudio',branch:'feature/other',runningSha:nextSha,phase:'ready'}];
 });
 await h.run('showSavedDevSessions()');
 const list=h.get('devSavedList');
 assert.equal(list.children.length,2);
 assert.match(list.children[1].textContent,/Восстановить из кэша/);
 assert.match(list.children[0].textContent,/feature\/recovery/);
 list.children[0].onclick();
 assert.equal(h.get('devBranch').value,'feature/recovery');
 assert.deepEqual(h.calls.map(x=>x.name),['dev_saved_sessions']);
});
test('Saved DEV selection is rejected after the project changes',async()=>{
 const h=harness(async name=>{
  assert.equal(name,'dev_saved_sessions');
  return [{id:'builder',project:'drmBuildManager',branch:'feature/recovery',runningSha:sha,phase:'ready'}];
 });
 await h.run('showSavedDevSessions()');
 h.run("active={...active,workspace:'other'}");
 h.get('devSavedList').children[0].onclick();
 assert.equal(h.get('devBranch').value,'develop');
 assert.deepEqual(h.calls.map(x=>x.name),['dev_saved_sessions']);
});

test('Explicit saved DEV recovery requests cache-only mode',async()=>{
 const h=harness(async(name,args)=>{
  if(name==='dev_saved_sessions')return [{id:'builder',project:'drmBuildManager',branch:'feature/recovery',runningSha:sha,phase:'ready'}];
  if(name==='dev_start')return snapshot({branch:args.branch,phase:'starting'});
  throw Error(name);
 });
 await h.run('showSavedDevSessions()');
 await h.get('devSavedList').children[1].onclick();
 assert.deepEqual(h.calls.map(x=>x.name),['dev_saved_sessions','dev_start']);
 assert.equal(h.calls[1].args.cacheOnly,true);
 assert.equal(h.calls[1].args.branch,'feature/recovery');
});

test('DEV performance panel labels measured restart stages and falls back for future stage IDs',()=>{
  const h=harness(async name=>{throw Error('Unexpected invoke: '+name);});
  const rows=[{
    sha, timestamp:1798850000,
    stages:[
      {stage:'restart.verify.initial',durationMs:80,status:'ok'},
      {stage:'restart.checkpoint',durationMs:900,status:'ok'},
      {stage:'restart.verify.final',durationMs:70,status:'ok'},
      {stage:'restart.health',durationMs:1800,status:'error'},
      {stage:'restart.future-stage',durationMs:3,status:'ok'},
    ],
  }];
  h.run('renderDevHistory('+JSON.stringify(rows)+')');
  const summary=h.get('devRuns').children[0].children[0].textContent;
  assert.match(summary,/Ошибка · Запуск EXE и подтверждение готовности/);
  assert.match(summary,/Дольше всего · Запуск EXE и подтверждение готовности/);
  const items=h.get('devRuns').children[0].children.map(x=>x.textContent).join(' | ');
  assert.match(items,/Начальная проверка кандидата · 80 мс/);
  assert.match(items,/Сохранение состояния перед перезапуском · 900 мс/);
  assert.match(items,/Финальная проверка кандидата · 70 мс/);
  assert.match(items,/Запуск EXE и подтверждение готовности · 1,8 с/);
  assert.match(items,/restart.future-stage · 3 мс/);
  assert.doesNotMatch(items,/undefined/);
});
