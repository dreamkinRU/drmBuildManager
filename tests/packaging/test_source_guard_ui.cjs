const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

// Git for Windows can check out app.js with CRLF. Normalize only the VM fixture.
const source = fs.readFileSync(path.join(__dirname, '../../portable-next/ui/app.js'), 'utf8').replace(/\r\n/g, '\n');
const sha = 'a'.repeat(40);
const latestSha = 'b'.repeat(40);
const project = {workspace:'G:\\Mega\\git\\drmLLMstudio', origin:'https://github.com/dreamkinRU/drmLLMstudio.git', sha, branch:'main', dirty:false, commitDate:'2026-12-24T18:40:00Z', version:'0.1.18'};
const profile = {id:'drmllmstudio', name:'drmllmstudio', sourceSha:sha, compatible:true, steps:12};

function harness({current=project, confirm=false, startError, inspectError, updateError, resolveError, resolveWait, available=[profile],saved=[],storage=new Map(),byPath=null,updateReply=null,stagedMatches=false,outputError='',outputWait}={}) {
  const calls = [], confirmations = [], nodes = new Map(), events = new Map();
  class Element {
    constructor(){this.textContent='';this.value='';this.dataset={};this.style={};this.options=[];this.children=[];this.classList={toggle(){}};}
    replaceChildren(...children){this.options=children;this.children=children;}
    append(...children){this.children.push(...children);}
    add(child){this.options.push(child);}
    scrollIntoView(){}
    setAttribute(name,value){this[name]=String(value);}
    querySelectorAll(){return [];}
  }
  const get = id=>{if(!nodes.has(id))nodes.set(id,new Element());return nodes.get(id);};
  const document = {getElementById:get, createElement:()=>new Element(), querySelectorAll:()=>[], addEventListener(){}, documentElement:{dataset:{}}};
  const context = vm.createContext({document, localStorage:{getItem:k=>storage.get(k),setItem:(k,v)=>storage.set(k,v)}, console, setInterval(){}, clearInterval(){}, Option:class{constructor(text,value){this.textContent=text;this.value=value;}},
    window:{confirm(message){confirmations.push(message);return confirm;},__TAURI__:{
      core:{async invoke(name,args){calls.push({name,args});
        switch(name){
          case 'inspect_project': if(inspectError)throw Error(inspectError);return {...(byPath?.get(args.workspace)||current)};
          case 'check_staged_update': return stagedMatches;
          case 'resolve_project_revision': if(resolveWait)await resolveWait;if(resolveError)throw Error(resolveError);return args.target;
          case 'check_build_remote_main': throw Error('Network calls forbidden in local build');
          case 'start_build': if(startError)throw Error(startError);return;
          case 'update_project': if(updateError)throw Error(updateError);if(updateReply)return {...updateReply};current={...current,sha:args.target,workspace:args.allowWorktree?'G:\\worktrees\\studio':current.workspace,branch:args.allowWorktree?'HEAD':args.switchBranch?args.targetRef.replace('refs/remotes/origin/',''):current.branch,version:args.target===latestSha?'0.1.38':current.version,dirty:false};return {...current};
          case 'git_revisions': return ['refs/remotes/origin/main'];
          case 'sync_release_profile': return 'fixture';
          case 'latest_remote_revision': return {ref:'refs/remotes/origin/main',sha:'b'.repeat(40),date:'2026-12-28T15:00:00Z',version:'0.1.38'};
          case 'list_projects': return saved;
          case 'folder_exists': return true;
          case 'remove_project': return [project];
          case 'save_settings': return args.settings;
          case 'load_settings': return {theme:'dark',outputDirectory:'',nativeJobs:0};
          case 'runtime_info': return 'test';
          case 'build_state': return false;
          case 'app_version': return 'test';
          case 'update_boot_ready': return;
          case 'list_build_profiles': return available.map(p=>({...p,compatible:(byPath?.get(args.workspace)||current).sha===p.sourceSha}));
          case 'output_info': if(outputError)throw Error(outputError);if(outputWait)await outputWait;return {bytes:10,mode:'Fast'};
          case 'launch_existing': return;
          default: throw Error('Unexpected invoke: '+name);
        }
      }},
      event:{async listen(name,callback){events.set(name,callback);}}
    }}
  });
  assert.equal(source.split('\ninit();\n').length,2);
  vm.runInContext(source.replace('\ninit();\n','\n'),context);
  context.seed = {project,profile};
  const run = script=>vm.runInContext(script,context);
  function seed(){run("active={...seed.project};profiles=[active];availableProfiles=[{...seed.profile}];selectedProfile=seed.profile.id;profileError='';render();");}
  return {run,seed,calls,confirmations,get,events,setCurrent(value){current=value;},setInspectError(value){inspectError=value;}};
}
test('Clean checkout becomes dirty: show current status, ask permission, no build on cancellation',async()=>{
  const h=harness({current:{...project,dirty:true}});h.seed();
  await h.run('buildWithUpdate(false)');
  assert.equal(h.run('active.dirty'),true);
  assert.match(h.get('overviewDirty').textContent,/Есть изменения/);
  assert.match(h.confirmations[0],/Создать отдельную чистую копию/);
  assert.equal(h.calls.filter(c=>c.name==='start_build'||c.name==='update_project').length,0);
  assert.match(h.get('overviewBuildOnly').textContent,/отдельной копии/);
});
test('Confirmed dirty copy uses expected dirty state and preserves profile',async()=>{
  const h=harness({current:{...project,dirty:true},confirm:true});h.seed();
  await h.run('buildWithUpdate(false)');
  const update=h.calls.find(c=>c.name==='update_project');
  assert.equal(update.args.expectedSha,sha);
  assert.equal(update.args.expectedDirty,true);
  assert.equal(update.args.workspace,project.workspace);
  assert.equal(h.calls.find(c=>c.name==='start_build').args.workspace,'G:\\worktrees\\studio');
  assert.equal(h.calls.find(c=>c.name==='start_build').args.profileId,profile.id);
  assert.equal(h.run('active.workspace'),project.workspace);
  assert.equal(h.run('active.branch'),'main');
  assert.equal(h.run('selectedProfile'),profile.id);
});
test('Already clean again: do not ask for a worktree',async()=>{
  const h=harness();h.seed();h.run('active.dirty=true;');
  await h.run('buildWithUpdate(false)');
  assert.equal(h.run('active.dirty'),false);
  assert.equal(h.confirmations.length,0);
  assert.equal(h.calls.filter(c=>c.name==='start_build').length,1);
});
test('Git inspection failure does not display clean or start a build',async()=>{
  const h=harness({inspectError:'Git unavailable'});h.seed();
  await h.run('buildWithUpdate(false)');
  assert.match(h.get('overviewDirty').textContent,/не проверено/);
  assert.equal(h.calls.some(c=>c.name==='start_build'),false);
  assert.equal(h.run('busy'),false);
});
test('HEAD changed: refresh profile and stop instead of silently building another revision',async()=>{
  const h=harness({current:{...project,sha:'b'.repeat(40)}});h.seed();
  await h.run('buildWithUpdate(false)');
  assert.equal(h.run('active.sha'),'b'.repeat(40));
  assert.equal(h.calls.some(c=>c.name==='start_build'||c.name==='update_project'),false);
  assert.match(h.get('hint').textContent,/повторите действие/);
});
test('Native asynchronous refusal refreshes the UI and keeps the failed build visible',async()=>{
  const h=harness();await h.run('init()');h.seed();
  await h.run('buildWithUpdate(false)');
  h.setCurrent({...project,dirty:true});
  await h.events.get('builder-event')({payload:{kind:'error',message:'Есть локальные изменения: требуется отдельный чистый worktree',step:0}});
  assert.equal(h.run('active.dirty'),true);
  assert.equal(h.run('building'),false);
  assert.equal(h.run('busy'),false);
  assert.match(h.get('overviewDirty').textContent,/Есть изменения/);
  assert.match(h.get('buildCurrentOperation').textContent,/требуется отдельный чистый worktree/);
  assert.match(h.get('overviewBuildOnly').textContent,/отдельной копии/);
  assert.equal(h.calls.filter(c=>c.name==='start_build').length,1);
});
test('Dirty checkout retains the selected compatible profile',async()=>{
  const h=harness({current:{...project,dirty:true}});h.seed();
  h.run("availableProfiles.push({...seed.profile,id:'drmllmstudio-modular-local'});selectedProfile='drmllmstudio-modular-local';");
  await h.run('buildWithUpdate(false)');
  assert.equal(h.run('updateCandidate().id'),'drmllmstudio-modular-local');
});
test('Synchronous start rejection refreshes the Git snapshot',async()=>{
  const h=harness({startError:'Start refused'});h.seed();
  await h.run('buildWithUpdate(false)');
  assert.equal(h.calls.filter(c=>c.name==='inspect_project').length,2);
  assert.equal(h.run('busy'),false);
  assert.equal(h.run('building'),false);
});

test('Active app update blocks build, source sync and revision changes',async()=>{
 const h=harness();
 h.seed();
 h.run('appUpdating=true;render();');
 await h.run('buildWithUpdate(false)');
 await h.run('runBuild(false)');
 await h.run('syncSources()');
 await h.run('updateVersion()');
 assert.equal(h.calls.length,0);
 assert.equal(h.get('sourceSync').disabled,true);
 assert.equal(h.get('updateProject').disabled,true);
 assert.equal(h.get('overviewBuildOnly').disabled,true);
});

test('Compatible pinned Studio builds offline, with a bound SHA and no network calls',async()=>{
  const h=harness({resolveError:'Offline: no GitHub connection'});h.seed();
  await h.run('buildWithUpdate(false)');
  assert.deepEqual(h.calls.map(c=>c.name),['inspect_project','start_build']);
  assert.equal(h.calls[1].args.expectedSha,sha);
  assert.equal(h.confirmations.length,0);
  assert.match(h.get('details').textContent,/Local First/);
});
test('Explicit source update resolves the CHECKED target and shows failures',async()=>{
  let finish;
  const resolveWait=new Promise(resolve=>{finish=resolve;});
  const h=harness({resolveWait,resolveError:'Git fetch: превышено 90 с'});h.seed();
  await h.run('syncSources()');
  const task=h.run('updateVersion()');
  for(let i=0;i<20&&!h.calls.some(c=>c.name==='resolve_project_revision');i++)await new Promise(resolve=>setImmediate(resolve));
  assert.equal(h.calls.find(c=>c.name==='resolve_project_revision').args.target,latestSha);
  assert.equal(h.run('busy'),true);
  assert.equal(h.calls.some(c=>c.name==='start_build'),false);
  finish();await task;
  assert.match(h.get('details').textContent,/превышено 90 с/);
  assert.equal(h.run('busy'),false);
  assert.equal(h.calls.some(c=>c.name==='start_build'||c.name==='update_project'),false);
});
test('Updated latest SHA without matching profile never rolls back to the old profile',async()=>{
 const h=harness({current:{...project,dirty:true},confirm:true});h.seed();
 await h.run('syncSources()');await h.get('openCopy').onclick();
 assert.equal(h.run('active.sha'),latestSha);
 assert.equal(h.run('remoteTarget.sha'),latestSha);
 assert.equal(h.run('selectedProfile'),'');
 assert.equal(h.get('topBuild').disabled,true);
 assert.match(h.confirmations[0],/нет профиля сборки/);
 assert.equal(h.get('updateProject').disabled,true);
 const count=h.calls.length;
 await h.run('buildWithUpdate(false)');
 assert.equal(h.calls.slice(count).some(c=>['update_project','resolve_project_revision','start_build'].includes(c.name)),false);
 assert.equal(h.run('active.sha'),latestSha);
 assert.equal(h.run('active.workspace'),'G:\\worktrees\\studio');
});
test('Latest compatible profile is selected and builds the exact updated copy, never old SHA',async()=>{
 const fresh={...profile,id:'drmllmstudio-stable-038',name:'drmllmstudio-stable-038',sourceSha:latestSha};
 const h=harness({current:{...project,dirty:true},confirm:true,available:[profile,fresh]});h.seed();
 await h.run('syncSources()');await h.get('openCopy').onclick();
 assert.equal(h.run('selectedProfile'),fresh.id);
 assert.equal(h.run('active.sha'),latestSha);
 assert.equal(h.run('remoteWorkspace'),h.run('active.workspace'));
 assert.equal(h.get('topBuild').disabled,false);
 assert.equal(h.get('currentName').textContent,'drmLLMstudio');
 h.run('profiles=[active,seed.project];render()');
 assert.match(h.run('pickerName(seed.project)'),/исходная папка/);
 assert.match(h.run('pickerName(active)'),/bbbbbbbbbbbb/);
 const count=h.calls.length;
 await h.run('buildWithUpdate(false)');
 const build=h.calls.find(c=>c.name==='start_build');
 assert.equal(build.args.expectedSha,latestSha);
 assert.equal(build.args.profileId,fresh.id);
 assert.equal(build.args.workspace,h.run('active.workspace'));
 assert.equal(h.calls.slice(count).some(c=>['update_project','resolve_project_revision'].includes(c.name)),false);
});
test('Clean main updates in the same folder and sends the checked upstream reference',async()=>{
 const h=harness({confirm:true});h.seed();
 await h.run('syncSources()');await h.run('updateVersion()');
 assert.equal(h.calls.find(c=>c.name==='update_project').args.targetRef,'refs/remotes/origin/main');
 assert.equal(h.run('active.workspace'),project.workspace);
 assert.equal(h.run('active.branch'),'main');
 assert.match(h.confirmations[0],/fast-forward/);
 const cards=h.get('versionCards').children;
 assert.match(cards[0].children[3].textContent,/v0\.1\.38/);
 assert.match(cards[1].children[3].textContent,/v0\.1\.38/);
});
test('Incompatible historical profile cannot trigger any checkout or build, even if selected',async()=>{
 const h=harness({current:{...project,sha:latestSha}});h.seed();
 h.run("active.sha='"+latestSha+"';availableProfiles=[{...seed.profile,compatible:false}];selectedProfile=seed.profile.id;profileError='';render();");
 await h.run('buildWithUpdate(false)');
 assert.equal(h.calls.some(c=>['update_project','resolve_project_revision','start_build'].includes(c.name)),false);
 assert.equal(h.get('topBuild').disabled,true);
});
test('Remove another project only after explicit dialog confirmation; active project survives',async()=>{
 const h=harness();h.seed();
 let resolveDialog;
 const dialog=h.get('removeDialog');
 dialog.addEventListener=(event,listener)=>{assert.equal(event,'close');resolveDialog=listener;};
 dialog.showModal=()=>{};
 let pending=h.run("removeListedProject('G:/other-repo')");
 assert.equal(h.calls.some(c=>c.name==='remove_project'),false);
 dialog.returnValue='cancel';resolveDialog();await pending;
 assert.equal(h.calls.some(c=>c.name==='remove_project'),false);
 pending=h.run("removeListedProject('G:/other-repo')");
 dialog.returnValue='accept';resolveDialog();await pending;
 assert.equal(h.calls.filter(c=>c.name==='remove_project').length,1);
 assert.equal(h.calls.find(c=>c.name==='remove_project').args.workspace,'G:/other-repo');
 assert.equal(h.run('active.workspace'),project.workspace);
});
test('Visible working-copy update requires a fetched target and uses its exact SHA',async()=>{
 const h=harness();h.seed();
 await h.run('updateVersion(true)');
 assert.equal(h.calls.some(c=>c.name==='resolve_project_revision'),false);
 h.run("remoteWorkspace=active.workspace;remoteTarget={ref:'refs/remotes/origin/main',sha:'b'.repeat(40),date:'2026-12-28T15:00:00Z',version:'0.1.38'};");
 await h.run('updateVersion(true)');
 assert.equal(h.calls.find(c=>c.name==='resolve_project_revision').args.target,'b'.repeat(40));
});
test('Build settings synchronize both controls and save immediately',async()=>{
 const h=harness();h.seed();
 await h.run('persistSettings({nativeJobs:4,productionBuild:true})');
 assert.equal(h.get('topJobs').value,'4');assert.equal(h.get('localJobs').value,'4');
 assert.equal(h.calls.find(c=>c.name==='save_settings').args.settings.productionBuild,true);
});

test('Checking new revisions exposes the fetched SHA and does not change the local checkout',async()=>{
 const h=harness();h.seed();
 h.get('advancedVersions').open=true;
 assert.equal(h.get('updateProject').disabled,true);
 await h.run('syncSources()');
 assert.equal(h.run('remoteTarget.sha'),'b'.repeat(40));
 assert.equal(h.run('active.sha'),sha);
 assert.equal(h.get('revisionChoice').value,'refs/remotes/origin/main');
 assert.equal(h.get('advancedVersions').open,true);
 assert.equal(h.get('updateProject').disabled,false);
 assert.equal(h.calls.some(c=>c.name==='update_project'||c.name==='start_build'),false);
 assert.equal(h.confirmations.length,0);
});

test('Compiler display drops Cargo bookkeeping and keeps C++ diagnostics and progress',()=>{
 const clean=vm.runInNewContext(source.slice(source.indexOf('function cleanCompilerOutput'),source.indexOf('function readableLogPaths'))+';cleanCompilerOutput');
 const prefix='[llama-cpp-sys-2 0.1.161] ';
 assert.equal(clean(prefix+'cargo:rerun-if-changed=common.cpp'),'');
 assert.equal(clean(prefix+'PATH = Some(C:\\tools)'),'');
 assert.equal(clean(prefix+'\x1b[33mwrapper.cpp(28): warning C4530: Ошибка\x1b[0m'),'wrapper.cpp(28): warning C4530: Ошибка');
 assert.equal(clean(prefix+'[36/461] Generate vulkan shaders'),'[36/461] Generate vulkan shaders');
 assert.equal(clean(prefix+'granite-swa.cpp(37): note: �. ��뫪� "Model"'),'granite-swa.cpp(37): note: текст повреждён до получения Builder · "Model"');
 assert.equal(clean('file.cpp(42): note: см. ссылку'),'file.cpp(42): note: см. ссылку');
 assert.equal(clean('file.cpp(42): error C1234: �'),'file.cpp(42): error C1234: �');
});

test('Build candidate stays bound to the displayed local SHA; mismatched Stable profile blocks build',()=>{
 const h=harness();h.seed();
 h.run("availableProfiles.push({id:'drmllmstudio-stable-037',sourceSha:'c'.repeat(40),compatible:false});selectedProfile='drmllmstudio-stable-037'");
 assert.equal(h.run('compatibleProfile()'),undefined);
 assert.equal(h.run('updateCandidate()'),null);
 assert.equal(h.run("profileTarget(availableProfiles.find(p=>p.id==='drmllmstudio-stable-037'))"),'c'.repeat(40));
 h.run("selectedProfile='drmllmstudio'");
 assert.equal(h.run('compatibleProfile().id'),'drmllmstudio');
});

test('Обычное обновление изменённой папки не создаёт worktree и показывает файлы',async()=>{
 const h=harness({current:{...project,dirty:true,changedPaths:['M src/main.rs']},confirm:true});h.seed();
 await h.run('syncSources()');
 await h.get('updateProject').onclick();
 await h.get('quickUpdate').onclick();
 assert.equal(h.run('active.workspace'),project.workspace);
 assert.equal(h.get('localChanges').open,true);
 assert.equal(h.get('changeRows').children[1].textContent,'M src/main.rs');
 assert.equal(h.calls.some(c=>c.name==='update_project'),false);
 assert.equal(h.confirmations.length,0);
 await h.get('openCopy').onclick();
 assert.equal(h.calls.find(c=>c.name==='update_project').args.allowWorktree,true);
});
test('Совпадающий добавленный файл обновляется в исходном main без worktree',async()=>{
 const original={...project,dirty:true,changedPaths:['A docs/quality/UI_ACCEPTANCE_v0.1.23.ps1']};
 const h=harness({current:original,confirm:true,stagedMatches:true});h.seed();
 await h.get('sourceSync').onclick();
 await h.get('updateProject').onclick();
 const check=h.calls.find(c=>c.name==='check_staged_update');
 const update=h.calls.find(c=>c.name==='update_project');
 assert.equal(check.args.workspace,original.workspace);
 assert.equal(check.args.target,latestSha);
 assert.equal(update.args.allowWorktree,false);
 assert.equal(update.args.expectedDirty,true);
 assert.equal(h.run('active.workspace'),original.workspace);
 assert.equal(h.run('active.branch'),'main');
 assert.equal(h.run('active.sha'),latestSha);
 assert.equal(h.run('active.dirty'),false);
 assert.equal(h.confirmations.length,1);
 assert.match(h.confirmations[0],/совпадают с целевой ревизией/);
});
test('История переживает перезапуск, привязана к папке и origin и не разрешает обновление',async()=>{
 const h=harness();h.seed();
 h.run('globalThis.localStorage=new Map();localStorage.getItem=localStorage.get;localStorage.setItem=localStorage.set');
 for(let i=0;i<6;i++)await h.run('syncSources()');
 h.run("revisionCache.clear();remoteWorkspace='';remoteTarget=null;render()");
 assert.equal(h.get('historyRows').children.length,5);
 assert.equal(h.get('revisionHistory').hidden,false);
 assert.equal(h.get('updateProject').disabled,true);
 assert.match(h.get('versionCards').children[0].children[2].textContent,/bbbbbbbbbbbb/);
 assert.equal(h.run("revisionHistory({...active,workspace:'other'}).length"),0);
 assert.equal(h.run("revisionHistory({...active,origin:'other'}).length"),0);
 await h.run('updateVersion()');
 assert.equal(h.calls.some(c=>c.name==='update_project'),false);
});

test('Workspace lock: last selected path and profile survive update guard, recheck, and fresh WebView',async()=>{
 const original={...project,dirty:true,changedPaths:['MM main.rs','?? notes.txt']};
 const sameName={...project,workspace:'D:\\Backup\\drmLLMstudio'};
 const special={...profile,id:'custom-local'};
 const storage=new Map(),saved=[sameName,original];
 const byPath=new Map(saved.map(p=>[p.workspace,p]));
 const h=harness({current:original,available:[profile,special],saved,storage,byPath,confirm:true});
 await h.run('init()');
 await h.run('loadProject(seed.project.workspace)');
 h.get('buildProfileSelect').onchange({target:{value:special.id}});
 await h.get('sourceSync').onclick();
 await h.get('updateProject').onclick();
 await h.get('quickUpdate').onclick();
 assert.equal(h.run('active.workspace'),original.workspace);
 assert.equal(h.run('selectedProfile'),special.id);
 assert.equal(h.calls.some(c=>c.name==='update_project'),false);
 assert.equal(h.get('changeRows').children[1].textContent,'MM main.rs');
 const restarted=harness({current:original,available:[profile,special],saved,storage,byPath,confirm:true});
 await restarted.run('init()');
 assert.equal(restarted.run('active.workspace'),original.workspace);
 assert.equal(restarted.run('active.branch'),'main');
 assert.equal(restarted.run('selectedProfile'),special.id);
 assert.equal(restarted.get('historyRows').children.length,1);
 assert.equal(restarted.get('updateProject').disabled,true);
 await restarted.get('sourceSync').onclick();
 assert.equal(restarted.run('active.workspace'),original.workspace);
 assert.equal(restarted.run('selectedProfile'),special.id);
 assert.equal(restarted.get('historyRows').children.length,2);
});
test('Ordinary update refuses a successful IPC response for another workspace',async()=>{
 const foreign={...project,workspace:'C:\\Builder\\worktrees\\drm-bbbbbbbb',sha:latestSha,branch:'HEAD'};
 const h=harness({confirm:true,updateReply:foreign});h.seed();
 await h.get('sourceSync').onclick();await h.get('updateProject').onclick();
 assert.equal(h.run('active.workspace'),project.workspace);
 assert.equal(h.run('active.branch'),'main');
 assert.match(h.get('hint').textContent,/другой рабочей папке/);
 assert.equal(h.calls.find(c=>c.name==='update_project').args.allowWorktree,false);
});
test('An ordinary update must not detach main for a different ref',async()=>{
 const h=harness({confirm:true});h.seed();
 h.run("remoteWorkspace=active.workspace;remoteTarget={ref:'refs/tags/example',sha:'b'.repeat(40)};render()");
 await h.get('updateProject').onclick();
 assert.equal(h.calls.some(c=>c.name==='update_project'),false);
 assert.equal(h.run('active.branch'),'main');
 assert.equal(h.get('openCopy').hidden,false);
});

test('Release SHA profile allows Build after same-path update, but Launch waits for the current receipt',async()=>{
 const fresh={...profile,id:'drmllmstudio-release-'+latestSha,sourceSha:latestSha,name:'Studio v0.1.42'};
 const h=harness({confirm:true,available:[profile,fresh],outputError:'Нет подтверждённой сборки'});
 h.seed();
 await h.run('syncSources()');await h.run('updateVersion()');
 assert.equal(h.run('active.workspace'),project.workspace);
 assert.equal(h.run('active.branch'),'main');
 assert.equal(h.run('selectedProfile'),fresh.id);
 assert.equal(h.get('localOnly').disabled,false);
 assert.equal(h.get('topBuild').disabled,false);
 assert.equal(h.get('topLaunch').disabled,true);
 assert.match(h.get('topLaunch').dataset.tooltip,/Нет подтверждённой сборки/);
 await h.get('launchOnly').onclick();
 assert.equal(h.calls.some(c=>c.name==='launch_existing'),false);
 await h.run('buildWithUpdate(false)');
 const build=h.calls.find(c=>c.name==='start_build');
 assert.equal(build.args.expectedSha,latestSha);
 assert.equal(build.args.workspace,project.workspace);
 assert.equal(build.args.profileId,fresh.id);
});
test('Changing compatible profile preserves checked remote revision and immediately invalidates old launch receipt',async()=>{
 let finish;const waiting=new Promise(r=>{finish=r;});
 const h=harness({available:[profile,{...profile,id:'second'}],outputWait:waiting});
 h.seed();
 h.run("remoteTarget={sha:'b'.repeat(40),ref:'refs/remotes/origin/main'};remoteWorkspace=active.workspace;outputInfo={bytes:50};availableProfiles.push({...seed.profile,id:'second'});render()");
 h.get('buildProfileSelect').onchange({target:{value:'second'}});
 assert.equal(h.run('remoteTarget.sha'),latestSha);
 assert.equal(h.get('topLaunch').disabled,true);
 finish();await new Promise(r=>setImmediate(r));
 assert.equal(h.get('topLaunch').disabled,false);
});
test('Launch uses exactly displayed SHA and rejects newly dirty or changed source',async()=>{
 const h=harness();h.seed();await h.run('refreshOutput()');
 await h.get('launchOnly').onclick();
 const call=h.calls.find(c=>c.name==='launch_existing');
 assert.equal(call.args.expectedSha,sha);
 assert.equal(call.args.workspace,project.workspace);
 const dirty=harness({current:{...project,dirty:true}});
 dirty.seed();dirty.run("outputInfo={bytes:50};render()");await dirty.get('launchOnly').onclick();
 assert.equal(dirty.calls.some(c=>c.name==='launch_existing'),false);
 assert.equal(dirty.get('topLaunch').disabled,true);
 const moved=harness({current:{...project,sha:latestSha}});
 moved.seed();moved.run("outputInfo={bytes:50};render()");await moved.get('launchOnly').onclick();
 assert.equal(moved.calls.some(c=>c.name==='launch_existing'),false);
 assert.equal(moved.get('topLaunch').disabled,true);
});

 test('Явное переключение чистой папки на origin/main сохраняет путь',async()=>{
 const initial={...project,branch:'vibe/voice'};
 const h=harness({current:initial,confirm:true});h.seed();
 await h.run('syncSources()');await h.get('updateProject').onclick();
 const call=h.calls.find(c=>c.name==='update_project');
 assert.equal(call.args.switchBranch,true);
 assert.equal(call.args.allowWorktree,false);
 assert.equal(h.run('active.workspace'),initial.workspace);
 assert.equal(h.run('active.branch'),'main');
 assert.match(h.confirmations[0],/Переключить ветку/);
 });
 test('Отмена переключения и грязная папка не вызывают Git update',async()=>{
 for(const dirty of [false,true]){
  const h=harness({current:{...project,branch:'vibe/voice',dirty},confirm:dirty});h.seed();
  await h.run('syncSources()');await h.get('updateProject').onclick();
  assert.equal(h.calls.some(c=>c.name==='update_project'),false);
 }
 });
