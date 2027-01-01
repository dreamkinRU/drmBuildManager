const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const runtime = require('../../portable-next/ui/dev-runtime.js');

const sha = 'a'.repeat(40);
const goodSha = 'b'.repeat(40);
const html = fs.readFileSync(path.join(__dirname, '../../portable-next/ui/index.html'), 'utf8');
const javascript = fs.readFileSync(path.join(__dirname, '../../portable-next/ui/app.js'), 'utf8');
const bundle = value => ({schemaVersion:1,project:'drmBuildManager',sha:value,html,css:'body{color:red}',javascript});

function fixture() {
  const storage = new Map(), calls = [], appended = {head:[],body:[]};
  const element = () => ({dataset:{},style:{},children:[],setAttribute(){},appendChild(child){this.children.push(child);},remove(){this.removed=true;}});
  const parsed = {
    title:'DEV',head:{innerHTML:'<meta name="fixture">'},body:{innerHTML:'<main id="devPanel"></main>'},
    documentElement:{lang:'ru'},querySelectorAll(){return [];},querySelector(){return {}; },
  };
  const document = {
    title:'',head:{innerHTML:'',appendChild(child){appended.head.push(child);}},body:{innerHTML:'',appendChild(child){appended.body.push(child);}},
    documentElement:{lang:''},createElement:element,
  };
  const window = {
    document,location:{pathname:'/index.html',hash:'',search:'',replace(value){this.target=value;}},history:{replaceState(_a,_b,value){calls.push({name:'history',value});this.value=value;}},
    sessionStorage:{getItem(key){return storage.get(key)||null;},setItem(key,value){storage.set(key,String(value));},removeItem(key){storage.delete(key);}},
    CSSStyleSheet:class{replaceSync(css){this.cssRules=css ? [css] : [];}},
    DOMParser:class{parseFromString(){return parsed;}},
    __TAURI__:{core:{async invoke(name,args){calls.push({name,args});if(name==='dev_frontend_javascript'&&args.expectedSha===sha)throw Error('bad bundle');}}},
    console:{error(){}},
  };
  return {window,calls,storage,appended};
}

test('bundle validation binds project, SHA and hot-reload contract',()=>{
  assert.equal(runtime.validateBundle(bundle(goodSha),goodSha).sha,goodSha);
  assert.throws(()=>runtime.validateBundle(bundle(goodSha),sha),/runtime contract/);
  assert.throws(()=>runtime.validateBundle({...bundle(goodSha),project:'drmLLMstudio'},goodSha),/runtime contract/);
  assert.throws(()=>runtime.validateBundle({...bundle(goodSha),javascript:'void 0'},goodSha),/runtime contract/);
});

test('stable start loads only the embedded app.js',async()=>{
  const f=fixture();
  await runtime.start(f.window);
  assert.equal(f.calls.some(call=>call.name.startsWith('dev_')),false);
  assert.equal(f.appended.body.length,1);
  assert.equal(f.appended.body[0].src,'app.js');
  assert.equal(f.appended.body[0].dataset.dbmEmbedded,'true');
});

test('DEV start applies DOM/CSS and executes JavaScript through verified native invoke',async()=>{
  const f=fixture();
  f.window.location.search='?dev='+goodSha;
  f.storage.set(runtime.pendingKey,JSON.stringify(bundle(goodSha)));
  await runtime.start(f.window);
  assert.deepEqual(f.calls.filter(call=>call.name==='dev_frontend_javascript').map(call=>call.args),[{expectedSha:goodSha}]);
  assert.equal(f.window.__DBM_DEV_RUNTIME_SHA__,goodSha);
  assert.equal(f.storage.has(runtime.pendingKey),false);
  assert.equal(JSON.parse(f.storage.get(runtime.lastGoodKey)).sha,goodSha);
  assert.deepEqual(f.window.document.adoptedStyleSheets[0].cssRules,['body{color:red}']);
  assert.equal(f.appended.head.length,0);
});

test('bad revision recovers last-good once and suppresses the failed SHA',async()=>{
  const f=fixture();
  f.window.location.search='?dev='+sha;
  f.storage.set(runtime.pendingKey,JSON.stringify(bundle(sha)));
  f.storage.set(runtime.lastGoodKey,JSON.stringify(bundle(goodSha)));
  await runtime.start(f.window);
  assert.equal(f.window.__DBM_DEV_FAILED_SHA__,sha);
  assert.equal(f.window.__DBM_DEV_RUNTIME_SHA__,goodSha);
  assert.equal(f.window.history.value,'?dev='+goodSha);
  assert.equal(f.calls.filter(call=>call.name==='dev_frontend_javascript').length,2);
  assert.match(f.appended.body.at(-1).textContent,/восстановлена последняя рабочая/);
});

test('missing last-good falls back to embedded Builder without eval',async()=>{
  const f=fixture();
  f.window.location.search='?dev='+sha;
  f.storage.set(runtime.pendingKey,JSON.stringify(bundle(sha)));
  await runtime.start(f.window);
  assert.equal(f.window.__DBM_DEV_FAILED_SHA__,sha);
  assert.equal(f.storage.has(runtime.pendingKey),false);
  assert.equal(f.window.location.target,'/index.html?devFailed='+sha);
  const fresh=fixture();
  fresh.window.location.search=new URL(f.window.location.target,'https://localhost').search;
  await runtime.start(fresh.window);
  assert.equal(fresh.window.__DBM_DEV_FAILED_SHA__,sha);
  assert.equal(fresh.window.history.value,'/index.html');
  assert.equal(fresh.appended.body.at(-2).src,'app.js');
  assert.match(fresh.appended.body.at(-1).textContent,/встроенный интерфейс Builder/);
  assert.equal(f.calls.some(call=>call.name==='eval'||call.name==='new Function'),false);
});
