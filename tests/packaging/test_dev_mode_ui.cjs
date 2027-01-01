const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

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
  class StyleSheet { replaceSync(css) { this.css=css; } }
  const context = vm.createContext({document,console,setInterval(){},clearInterval(){},setTimeout,clearTimeout,Option:class{constructor(text,value){this.textContent=text;this.value=value;}},CSSStyleSheet:StyleSheet,
    localStorage:{getItem(){return null;},setItem(){}},navigator:{clipboard:{writeText:async()=>{}}},
    window:{__TAURI__:{core:{async invoke(name,args){calls.push({name,args});return invoke(name,args);}},event:{listen:async()=>{}}},confirm:()=>true,alert(){}}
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
  assert.equal(h.run('devCssSha'),nextSha);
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

test('JS frontend revision is never requested as CSS hot reload',async()=>{
  let assetCalls=0;
  const h=harness(async(name,args)=>{
    if(name==='dev_status')return snapshot({sha:nextSha,runningSha:sha,classification:'frontend-core',phase:'ready',canReturnStable:true,mode:'dev'});
    if(name==='dev_frontend_asset'){assetCalls++;return 'throw Error("not CSS")';}
    throw Error('Unexpected invoke: '+name);
  });
  await h.run('pollDev()');
  assert.equal(assetCalls,0);
  assert.equal(h.run('devCssSha'),'');
  assert.equal(h.context.document.adoptedStyleSheets.length,0);
  assert.equal(h.calls.some(call=>call.name==='start_build'||call.name==='dev_start'),false);
});

test('Native DEV panel contains required controls and explicit scope limits',()=>{
  const html=fs.readFileSync(path.join(__dirname,'../../portable-next/ui/index.html'),'utf8');
  for(const id of ['devToggle','devBranch','devSwitch','devState','devRevision','devVersion','devClassification','devOperation','devScope','devActions','devDuration','devRecovery','devEvents']) assert.match(html,new RegExp('id="'+id+'"'));
  assert.match(html,/Builder DEV · CSS hot apply/);
  assert.match(html,/JS\/HTML — Core restart, не hot reload/);
  assert.match(html,/Studio orchestration — отдельный A1, drmLLMstudio#575/);
});
