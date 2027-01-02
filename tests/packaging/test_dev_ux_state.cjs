const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const devRuntime = require('../../portable-next/ui/dev-runtime.js');
const source = fs.readFileSync(path.join(__dirname, '../../portable-next/ui/app.js'), 'utf8').replace(/\r\n/g, '\n');
const html = fs.readFileSync(path.join(__dirname, '../../portable-next/ui/index.html'), 'utf8');
const sha = 'a'.repeat(40);
const nextSha = 'b'.repeat(40);
const project = {workspace:'G:\\src\\drmBuildManager',origin:'https://github.com/dreamkinRU/drmBuildManager.git',sha,branch:'develop',dirty:false,commitDate:'2027-01-01T00:00:00Z',version:'0.1.42',changedPaths:[]};

function snapshot(patch = {}) {
  return {active:true,mode:'dev',phase:'ready',project:'drmBuildManager',origin:project.origin,branch:'develop',sessionRoot:'G:\\dev\\session',workspace:project.workspace,sha,runningSha:sha,remoteSha:sha,commitDate:project.commitDate,version:project.version,classification:'none',actions:[],changedPaths:[],cacheHit:false,compileCount:0,publicationCount:0,lastDurationMs:12,operation:'Отслеживание GitHub · интервал 8 с · последняя проверка UNIX 1767225600',recovery:null,canReturnStable:true,events:[],...patch};
}

function harness(invoke) {
  const nodes = new Map(), calls = [];
  class Element {
    constructor() { this.textContent='';this.value='';this.dataset={};this.style={};this.disabled=false;this.hidden=false;this.children=[];this.open=false;this.classList={toggle(){}};this.scrollTop=0;this.scrollHeight=0;this.options=[]; }
    replaceChildren(...children) { this.children=children; }
    append(...children) { this.children.push(...children); }
    add(child) { this.children.push(child);this.options.push(child); }
    scrollIntoView() {}
    querySelectorAll() { return []; }
    addEventListener() {}
    setAttribute() {}
    focus() {}
    scrollTo() {}
  }
  const get = id => { if(!nodes.has(id)) nodes.set(id,new Element()); return nodes.get(id); };
  const storage = new Map();
  const document = {getElementById:get,createElement:()=>new Element(),querySelectorAll:()=>[],addEventListener(){},documentElement:{dataset:{},scrollTop:0},scrollingElement:{scrollTop:0,scrollTo(){}},adoptedStyleSheets:[]};
  class StyleSheet { replaceSync(css) { this.css=css;this.cssRules=css ? [css] : []; } }
  const location = {pathname:'/index.html',hash:'',search:'',assign(value){calls.push({name:'location.assign',args:{value}});}};
  const sessionStorage = {getItem(key){return storage.get(key)||null;},setItem(key,value){storage.set(key,String(value));},removeItem(key){storage.delete(key);}};
  const context = vm.createContext({document,console,setInterval(){return 0;},clearInterval(){},setTimeout,clearTimeout,Option:class{constructor(text,value){this.textContent=text;this.value=value;}},CSSStyleSheet:StyleSheet,DBMDevRuntime:devRuntime,URLSearchParams,requestAnimationFrame(fn){fn();},
    localStorage:{getItem(){return null;},setItem(){}},navigator:{clipboard:{writeText:async()=>{}}},
    window:{__TAURI__:{core:{async invoke(name,args){calls.push({name,args});return invoke(name,args);}},event:{listen:async()=>{}}},confirm:()=>true,alert(){},location,sessionStorage,innerWidth:1200}
  });
  assert.equal(source.split('\ninit();\n').length,2);
  vm.runInContext(source.replace('\ninit();\n','\n'),context);
  vm.runInContext(`active=${JSON.stringify(project)};$('devBranch').value='develop';`,context);
  return {context,calls,get,storage,run:script=>vm.runInContext(script,context)};
}

test('UI state is captured with all required fields',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run(`devSnapshot=${JSON.stringify(snapshot())};`);
  h.run(`$('devBranch').value='feature/test';$('projectSearch').value='abc';$('advancedVersions').open=true;`);
  h.run(`journalEntries.push({time:1,message:'test',line:'[00:00:00] test'});`);
  const state=h.run('captureDevUiState()');
  assert.equal(state.schema,1);
  assert.equal(state.devBranch,'feature/test');
  assert.equal(state.projectSearch,'abc');
  assert.equal(state.advancedVersionsOpen,true);
  assert.equal(state.activeWorkspace,project.workspace);
  assert.equal(state.journalEntries.length,1);
  assert.ok(Number.isFinite(state.savedAt));
});

test('UI state persists to sessionStorage under DEV-isolated key',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run(`devSnapshot=${JSON.stringify(snapshot())};`);
  h.run('persistDevUiState()');
  const raw=h.storage.get('dbm.dev.ui-state.v1');
  assert.ok(raw,'state must be persisted');
  const parsed=JSON.parse(raw);
  assert.equal(parsed.schema,1);
  assert.equal(parsed.activeWorkspace,project.workspace);
  assert.ok(h.storage.has('dbm.dev.journal.v1'),'journal must be persisted');
});

test('UI state is not persisted when DEV is inactive',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run('devSnapshot=null;persistDevUiState()');
  assert.equal(h.storage.has('dbm.dev.ui-state.v1'),false);
});

test('persisted state is restored without duplicate journal entries',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  const state={schema:1,savedAt:Date.now(),devActive:true,devBranch:'feature/restored',devNativeExe:'',workspace:'',activeWorkspace:project.workspace,selectedProfile:'',projectSearch:'query',revisionChoice:'',remoteTarget:null,remoteWorkspace:'',advancedVersionsOpen:true,revisionHistoryOpen:false,localChangesOpen:false,devChangesOpen:true,viewOverviewHidden:false,viewProjectsHidden:true,scrollDetails:42,scrollOverviewEvents:0,scrollBuildLiveLog:0,scrollDevEvents:0,scrollPage:100,journalEntries:[{time:1000,message:'hello',line:'[00:00:01] hello'}],lastResult:'Готово',buildStartedAt:0,buildFinishedAt:0,building:false,stepTimings:[],buildCacheEvidence:{cached:3,skipped:1},devOperationMs:50};
  h.storage.set('dbm.dev.ui-state.v1',JSON.stringify(state));
  h.run('journalEntries.push({time:1000,message:"hello",line:"[00:00:01] hello"});');
  const restored=h.run('readPersistedDevUiState()');
  assert.ok(restored);
  h.run(`restoreDevUiState(${JSON.stringify(state)})`);
  assert.equal(h.run('$("devBranch").value'),'feature/restored');
  assert.equal(h.run('$("projectSearch").value'),'query');
  assert.equal(h.run('$("advancedVersions").open'),true);
  assert.equal(h.run('$("devChanges").open'),true);
  assert.equal(h.run('journalEntries.length'),1,'duplicate journal entry must not be added');
  assert.equal(h.run('lastResult'),'Готово');
  assert.equal(h.run('buildCacheEvidence.cached'),3);
  assert.equal(h.run('devOperationMs'),50);
});

test('clearPersistedDevUiState removes the saved snapshot',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run(`devSnapshot=${JSON.stringify(snapshot())};persistDevUiState();`);
  assert.ok(h.storage.has('dbm.dev.ui-state.v1'));
  h.run('clearPersistedDevUiState()');
  assert.equal(h.storage.has('dbm.dev.ui-state.v1'),false);
});

test('repetitive poll messages are filtered from the journal',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  assert.equal(h.run(`isRepetitivePollMessage('Отслеживание GitHub · интервал 8 с · последняя проверка UNIX 1767225600')`),true);
  assert.equal(h.run(`isRepetitivePollMessage('GitHub poll: no change')`),true);
  assert.equal(h.run(`isRepetitivePollMessage('Сборка завершена успешно')`),false);
  assert.equal(h.run(`isRepetitivePollMessage('')`),false);
});

test('identical consecutive log messages without event time are suppressed',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run(`log('повторяющееся сообщение');log('повторяющееся сообщение');`);
  assert.equal(h.run('journalEntries.length'),1);
  h.run(`log('повторяющееся сообщение',1767225600);log('повторяющееся сообщение',1767225601);`);
  assert.equal(h.run('journalEntries.length'),3,'messages with distinct event times are preserved');
});

test('phase labels are localized in Russian',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  assert.equal(h.run(`devPhaseLabel('ready')`),'Актуально');
  assert.equal(h.run(`devPhaseLabel('building')`),'Компиляция');
  assert.equal(h.run(`devPhaseLabel('restarting')`),'Ожидание безопасного перезапуска');
  assert.equal(h.run(`devPhaseLabel('updating')`),'Обнаружены изменения · загрузка');
  assert.equal(h.run(`devPhaseLabel('failed')`),'Ошибка');
  assert.equal(h.run(`devPhaseLabel('pending')`),'Ожидание');
  assert.equal(h.run(`devPhaseLabel('starting')`),'Запуск DEV');
  assert.equal(h.run(`devPhaseLabel('stable')`),'Стабильный режим');
  assert.equal(h.run(`devPhaseLabel('stopped')`),'Остановлен');
  assert.equal(h.run(`devPhaseLabel('unknown-phase')`),'unknown-phase');
});

test('compact DEV bar renders state, sha, branch and last check',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run(`devSnapshot=${JSON.stringify(snapshot())};renderDev();`);
  assert.equal(h.get('devCompactBar').hidden,false);
  assert.equal(h.get('devCompactState').textContent,'Актуально');
  assert.equal(h.get('devCompactSha').textContent,sha.slice(0,12));
  assert.equal(h.get('devCompactBranch').textContent,'develop');
  assert.match(h.get('devCompactCheck').textContent,/Последняя проверка GitHub/);
  assert.equal(h.get('devCompactBar').dataset.state,'ready');
});

test('compact DEV bar is hidden when DEV is inactive',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run('devSnapshot=null;renderDev();');
  assert.equal(h.get('devCompactBar').hidden,true);
});

test('devLastCheck element shows localized last GitHub check time',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  h.run(`devSnapshot=${JSON.stringify(snapshot())};renderDev();`);
  assert.equal(h.get('devLastCheck').hidden,false);
  assert.match(h.get('devLastCheck').textContent,/Последняя проверка GitHub/);
});

test('update notice lists changed components on revision change',async()=>{
  const h=harness(async(name)=>{
    if(name==='dev_status')return snapshot({sha:nextSha,changedPaths:['portable-next/ui/app.js','portable-next/ui/style.css'],classification:'frontend-js'});
    if(name==='dev_frontend_bundle')return {schemaVersion:1,project:'drmBuildManager',sha:nextSha,html,css:'body{color:red}',javascript:source};
    throw Error('Unexpected invoke: '+name);
  });
  h.run(`devSnapshot=${JSON.stringify(snapshot())};`);
  await h.run('pollDev()');
  assert.equal(h.get('devUpdateNotice').hidden,false);
  assert.match(h.get('devUpdateNotice').textContent,/portable-next\/ui\/app\.js/);
  assert.match(h.get('devUpdateNotice').textContent,/portable-next\/ui\/style\.css/);
});

test('requestDevBundle persists UI state before navigation',async()=>{
  const h=harness(async(name,args)=>{
    if(name==='dev_frontend_bundle')return {schemaVersion:1,project:'drmBuildManager',sha:nextSha,html,css:'body{color:red}',javascript:source};
    throw Error('Unexpected invoke: '+name);
  });
  h.run(`devSnapshot=${JSON.stringify(snapshot({sha:nextSha,classification:'frontend-js'}))};`);
  h.run(`$('devBranch').value='feature/keep-me';`);
  await h.run('requestDevBundle(devSnapshot)');
  assert.ok(h.storage.has('dbm.dev.ui-state.v1'),'UI state must be persisted before navigation');
  const persisted=JSON.parse(h.storage.get('dbm.dev.ui-state.v1'));
  assert.equal(persisted.devBranch,'feature/keep-me');
  assert.equal(h.calls.filter(c=>c.name==='location.assign').length,1);
});

test('requestDevBundle does not reload while a Stable operation is running',async()=>{
  let bundleCalls=0;
  const h=harness(async(name)=>{
    if(name==='dev_frontend_bundle'){bundleCalls++;return {};}
    throw Error('Unexpected invoke: '+name);
  });
  h.run(`devSnapshot=${JSON.stringify(snapshot({sha:nextSha,classification:'frontend-js'}))};building=true;`);
  await h.run('requestDevBundle(devSnapshot)');
  assert.equal(bundleCalls,0);
  assert.equal(h.calls.filter(c=>c.name==='location.assign').length,0);
});

test('index.html contains compact bar, update notice and devLastCheck',()=>{
  for(const id of ['devCompactBar','devCompactState','devCompactSha','devCompactBranch','devCompactCheck','devUpdateNotice','devLastCheck'])
    assert.match(html,new RegExp('id="'+id+'"'),'missing #'+id);
});

test('DEV snapshot restores build display fields from persisted state',()=>{
  const h=harness(async()=>{throw Error('unexpected');});
  const state={schema:1,savedAt:Date.now(),journalEntries:[],lastResult:'Выполняется',buildStartedAt:1767225600000,buildFinishedAt:0,building:true,stepTimings:[{step:1,message:'Шаг 1'}],buildCacheEvidence:{cached:5,skipped:2},devOperationMs:null};
  h.run(`restoreDevUiState(${JSON.stringify(state)})`);
  assert.equal(h.run('lastResult'),'Выполняется');
  assert.equal(h.run('buildStartedAt'),1767225600000);
  assert.equal(h.run('stepTimings.length'),1);
  assert.equal(h.run('buildCacheEvidence.cached'),5);
  assert.equal(h.run('buildCacheEvidence.skipped'),2);
});

test('Отложенный кандидат и очередь видны даже при ready',()=>{
 const h=harness(async()=>{throw Error('unexpected');});
 const snap=snapshot({restartDeferredReason:'Приложение запущено',queue:{pendingSha:nextSha,coalescedCount:2}});
 h.run('devSnapshot='+JSON.stringify(snap)+';renderDev()');
 assert.equal(h.get('devCompactState').textContent,'Ожидание безопасного перезапуска');
 assert.match(h.get('devOperation').textContent,/В очереди b{12} · Объединено ревизий 2 · Приложение запущено/);
 h.run("devSnapshot.restartDeferredReason=null;renderDev()");
 assert.equal(h.get('devCompactState').textContent,'Ожидание');
 h.run("devSnapshot.phase='building';devSnapshot.activeOperation={elapsedMs:153};renderDev()");
 assert.match(h.get('devDuration').textContent,/Текущий этап 153 мс/);
});

test('Сборка во время загрузки JS откладывает переход и разрешает повтор',async()=>{
 const h=harness(async()=>({schemaVersion:1,project:'drmBuildManager',sha:nextSha,html,css:'body{color:red}',javascript:source}));
 h.run('devSnapshot='+JSON.stringify(snapshot({sha:nextSha,classification:'frontend-js'})));
 const pending=h.run('requestDevBundle(devSnapshot)');
 h.run('building=true');
 await pending;
 assert.equal(h.calls.some(c=>c.name==='location.assign'),false);
 assert.equal(h.storage.has(devRuntime.pendingKey),false);
 await h.run('building=false;requestDevBundle(devSnapshot)');
 assert.equal(h.calls.filter(c=>c.name==='location.assign').length,1);
});

test('Дисковый снимок восстанавливает черновик, не переносит команду сборки и внешнюю цель',async()=>{
 const h=harness(async()=>{});
 h.run('devArchiveEnabled=true;devSnapshot='+JSON.stringify(snapshot())+';building=true;remoteTarget={sha:"untrusted"}');
 h.get('projectSearch').value='мой проект';
 await h.run("saveDevCheckpoint('123')");
 const call=h.calls.at(-1);
 assert.equal(call.name,'dev_checkpoint');
 assert.equal(call.args.request,'123');
 assert.equal(call.args.ui.building,undefined);
 assert.equal(call.args.ui.remoteTarget,undefined);
 const next=harness(async()=>{});
 next.run('restoreDevUiState('+JSON.stringify(call.args.ui)+')');
 assert.equal(next.get('projectSearch').value,'мой проект');
 assert.equal(next.run('building'),false);
 assert.equal(next.run('remoteTarget'),null);
});

test('Stable не пишет снимок. Повторный запуск после ошибки записи сохраняет состояние',async()=>{
 let fail=true;
 const h=harness(async()=>{if(fail)throw Error('disk');});
 await h.run('saveDevCheckpoint()');
 assert.equal(h.calls.length,0);
 h.run('devArchiveEnabled=true');
 await assert.rejects(h.run('saveDevCheckpoint()'),/disk/);
 fail=false;
 await h.run('saveDevCheckpoint()');
 await h.run('saveDevCheckpoint()');
 assert.equal(h.calls.length,2);
 await h.run("saveDevCheckpoint('force')");
 assert.equal(h.calls.length,3);
});

test('Медиана Cargo исключает холодный запуск, ошибки и отсутствие компиляции',()=>{
 const h=harness(async()=>{});
 const row=(stage,durationMs,compiled=1,status='ok')=>({sha,timestamp:1000,cargo:{compiled},stages:[{stage,durationMs,status}]});
 const rows=[row('cargo.cold',100),row('cargo.warm',200),row('cargo.warm',400),row('cargo.warm',1,0),row('cargo.warm',999,1,'error'),row('cache.lookup',2)];
 h.run('renderDevHistory('+JSON.stringify(rows)+')');
 assert.match(h.get('devStats').textContent,/2 замеров · медиана 300 мс · среднее 300 мс/);
 assert.equal(h.get('devChart').children.length,2);
 assert.equal(h.get('devRuns').children.length,6);
});

test('Экспорт не передаёт поля интерфейса и показывает путь, полученный от Rust',async()=>{
 const h=harness(async name=>{assert.equal(name,'dev_export');return 'report.json';});
 h.get('workspace').value='private';
 await h.run('exportDevReport()');
 assert.equal(h.calls[0].args,undefined);
 assert.match(h.get('devReport').textContent,/report.json/);
 assert.equal(h.get('devExport').disabled,false);
});

test('Панель показывает время Cargo отдельно и сохраняет раскрытую ревизию',()=>{
 const h=harness(async()=>{});
 h.get('devPerformance').open=true;
 assert.equal(h.run('captureDevUiState().performanceOpen'),true);
 const row={sha,timestamp:1000,cargo:{compiled:1},stages:[{stage:'cargo.warm',durationMs:801,status:'ok'}]};
 h.run('renderDevHistory('+JSON.stringify([row])+')');
 const host=h.get('devRuns');
 host.children[0].open=true;host.scrollTop=64;
 h.run('renderDevHistory('+JSON.stringify([{...row,sha:nextSha,cargo:{compiled:0}},row])+')');
 assert.equal(host.children[1].open,true);
 assert.equal(host.scrollTop,64);
 assert.match(h.get('devStats').textContent,/Последняя сборка Cargo · 801 мс · a{12}/);
});

test('Git poll показывает сетевое и локальное время отдельно',()=>{
 const h=harness(async()=>{});
 const row={sha,timestamp:1000,stages:[
  {stage:'git.revision',durationMs:100,networkMs:70,localMs:30,status:'ok'},
  {stage:'git.poll',durationMs:25,networkMs:20,localMs:5,status:'ok'},
 ]};
 h.run('renderDevHistory('+JSON.stringify([row])+')');
 const text=h.get('devRuns').children[0].children.map(el=>el.textContent).join('\n');
 assert.match(text,/Git · 100 мс · сеть 70 мс · локально 30 мс/);
 assert.match(text,/Git poll без изменений · 25 мс · сеть 20 мс · локально 5 мс/);
});

test('Очередь относится к конкретной сборке. Старые записи не имитируют замеры',()=>{
 const h=harness(async()=>{});
 const row={sha,timestamp:1000,cargo:{compiled:1,warningLines:0,errorLines:0},stages:[{stage:'cargo.warm',durationMs:801,status:'ok'}]};
 const newer={...row,sha:nextSha,cargo:{...row.cargo,queuePolls:4,queuedRevisions:2,coalescedRevisions:1}};
 h.run('renderDevHistory('+JSON.stringify([newer,row])+')');
 const [measured,legacy]=h.get('devRuns').children;
 assert.match(measured.children[2].textContent,/Опросов во время сборки 4 · новых ревизий в очереди 2 · заменено более свежими 1/);
 assert.equal(legacy.children.some(c=>c.className==='dev-queue-result'),false);
});

test('Замер JS относится к загруженному интерфейсу, восстановление — к EXE',async()=>{
 const h=harness(async name=>{
  if(name==='dev_status')return snapshot({sha:nextSha,runningSha:sha});
  if(name!=='dev_ui_metric')throw Error(name);
 });
 h.run('devArchiveEnabled=true');
 h.run('devRestoreMetric='+JSON.stringify({stage:'ui.bundle',sha:nextSha,ms:934}));
 await h.run('pollDev()');
 h.run('devRestoreMetric={stage:"ui.restore",ms:52}');
 await h.run('pollDev()');
 await h.run('pollDev()');
 assert.deepEqual(h.calls.filter(c=>c.name==='dev_ui_metric').map(c=>[c.args.stage,c.args.sha]),[['ui.bundle',nextSha],['ui.restore',sha]]);
});

test('boot restores checkpoint workspace outside registry without selection action',async()=>{
 const h=harness(async(name,args)=>{assert.equal(name,'inspect_project');assert.equal(args.workspace,project.workspace);return project;});
 h.run('profiles=[];active=null;globalThis.restoredProject=null;show=async(p,id)=>{globalThis.restoredProject={p,id}}');
 await h.run('restoreBootProject('+JSON.stringify({activeWorkspace:project.workspace,selectedProfile:'fast'})+')');
 assert.equal(h.run('restoredProject.p.workspace'),project.workspace);
 assert.equal(h.run('restoredProject.id'),'fast');
 assert.equal(h.calls.length,1);
});
test('boot preserves explicitly empty selection and does not restore while building',async()=>{
 const h=harness(async()=>{throw Error('unexpected invoke');});
 h.run('profiles='+JSON.stringify([project])+';active=null');
 await h.run('restoreBootProject({activeWorkspace:""})');
 h.run('building=true');
 await h.run('restoreBootProject('+JSON.stringify({activeWorkspace:project.workspace})+')');
 assert.equal(h.calls.length,0);
});
