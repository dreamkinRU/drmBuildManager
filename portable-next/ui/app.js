const $=id=>document.getElementById(id);
const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
let devSnapshot=null,devBusy=false,devOperationMs=null,devPoll=0,devCssSha='',devStyleSheet=null,devBundleSha='',devReloadPending=false;
const devSeenEvents=new Set();
const DEV_UI_STATE_KEY='dbm.dev.ui-state.v1';
const DEV_JOURNAL_KEY='dbm.dev.journal.v1';
let devBooted=false,devArchiveEnabled=false,devSaving=Promise.resolve(),devSavedKey='';
let devHistoryBusy=false,devHistoryAt=0,devRestoreMetric=null;
const devClock=()=>window.performance?.now?.()??Date.now();
function devDiskState(){
 const ui=captureDevUiState();
 // Не восстанавливаем из файла разрешения на операции, внешние цели и флаг занятости.
 delete ui.remoteTarget;delete ui.remoteWorkspace;delete ui.building;
 ui.outputDraft=$('output')?.value||'';
 ui.nativeJobsDraft=$('nativeJobs')?.value||'';
 ui.journalEntries=ui.journalEntries.map(e=>({time:e.time,line:String(e.line).slice(0,1200),message:String(e.message).slice(0,1200)}));
 return ui;
}
function saveDevCheckpoint(request=null){
 if(!devArchiveEnabled)return Promise.resolve();
 const ui=devDiskState();
 const key=JSON.stringify({...ui,savedAt:0,window:[window.screenX,window.screenY,window.outerWidth,window.outerHeight]});
 if(!request&&key===devSavedKey)return devSaving;
 devSaving=devSaving.catch(()=>{}).then(async()=>{
  await invoke('dev_checkpoint',{ui,request});
  devSavedKey=key;
 });
 return devSaving;
}
function devTime(ms){
 return ms>=1000?(ms/1000).toLocaleString('ru-RU',{maximumFractionDigits:2})+' с':ms+' мс';
}
function devStats(values){
 if(!values.length)return null;
 const sorted=[...values].sort((a,b)=>a-b),mid=Math.floor(values.length/2);
 return {count:values.length,average:Math.round(values.reduce((a,b)=>a+b,0)/values.length),
  median:Math.round((sorted[mid]+sorted[Math.floor((values.length-1)/2)])/2)};
}
const devStages={'git.revision':'Git','git.poll':'Git poll без изменений','git.queue':'Проверка очереди','inputs.identity':'Входные данные','frontend.verify':'Проверка интерфейса',
 'cache.lookup':'Поиск в кэше','cache.existing':'Готовый EXE','cargo.build':'Подготовка и сборка','cargo.warm':'Cargo с существующим target',
 'cargo.cold':'Cargo с пустым target','candidate.publish':'Подготовка EXE','revision.total':'Обработка ревизии','restart.gate':'Перезапуск',
 'restart.verify.initial':'Начальная проверка кандидата','restart.checkpoint':'Сохранение состояния перед перезапуском',
 'restart.verify.final':'Финальная проверка кандидата','restart.health':'Запуск EXE и подтверждение готовности',
 'ui.restore':'Восстановление','ui.backup':'Резервная копия','ui.invalid':'Снимок повреждён','ui.empty':'Первый запуск','ui.css':'Стили','ui.bundle':'Загрузка интерфейса'};
function renderDevHistory(rows){
 const warm=rows.filter(row=>row.cargo?.compiled!==0).flatMap(row=>row.stages.filter(s=>s.stage==='cargo.warm'&&s.status==='ok').map(s=>s.durationMs));
 const stats=devStats(warm);
 const last=rows.find(row=>row.cargo?.compiled>0&&row.stages.some(s=>s.stage==='cargo.warm'&&s.status==='ok'));
 const recent=last?.stages.find(s=>s.stage==='cargo.warm');
 const hits=rows.filter(row=>row.stages.some(s=>s.stage.startsWith('cache.')&&s.cacheHit&&s.status==='ok')).length;
 $('devStats').textContent=(recent?'Последняя сборка Cargo · '+devTime(recent.durationMs)+' · '+last.sha.slice(0,12)+' · ':'')+(stats?'Cargo с существующим target · '+stats.count+' замеров · медиана '+devTime(stats.median)+' · среднее '+devTime(stats.average):'Пока нет сборок с существующим target')+' · готовый EXE из кэша '+hits+' · ревизий '+rows.length;
 const chart=$('devChart');chart.replaceChildren();
 const max=Math.max(1,...warm);
 for(const value of warm.slice(0,40).reverse()){
  const bar=document.createElement('progress');bar.max=max;bar.value=value;bar.title=devTime(value);bar.setAttribute('aria-label',bar.title);chart.append(bar);
 }
 const host=$('devRuns'),scroll=host.scrollTop;
 const expanded=new Set([...host.children].filter(el=>el.open).map(el=>el.dataset.sha));
 host.replaceChildren();
 for(const row of rows){
  const details=document.createElement('details'),label=document.createElement('summary');
  details.dataset.sha=row.sha;details.open=expanded.has(row.sha);
  const error=row.stages.find(s=>s.status==='error');
  details.dataset.result=error?'error':'ok';
  const cargo=row.stages.find(s=>s.stage==='cargo.warm'||s.stage==='cargo.cold');
  const total=row.stages.find(s=>s.stage==='revision.total');
  const hit=row.stages.some(s=>s.stage.startsWith('cache.')&&s.cacheHit&&s.status==='ok');
  const slowest=row.stages.filter(s=>!['revision.total','cargo.build','git.queue'].includes(s.stage)).sort((a,b)=>b.durationMs-a.durationMs)[0];
  const kind=error?'Ошибка · '+(devStages[error.stage]||error.stage):cargo?(devStages[cargo.stage]||cargo.stage)+' '+devTime(cargo.durationMs):hit?'Готовый EXE':'Без замера Cargo';
  label.textContent=[new Date(row.timestamp*1000).toLocaleString('ru-RU'),row.sha.slice(0,12),kind,total?'Обработка '+devTime(total.durationMs):'',slowest?'Дольше всего · '+(devStages[slowest.stage]||slowest.stage):''].filter(Boolean).join(' · ');
  details.append(label);
  if(row.cargo){
   const el=document.createElement('div');
   el.textContent='Компиляций '+row.cargo.compiled+' · строк предупреждений '+row.cargo.warningLines+' · строк ошибок '+row.cargo.errorLines;
   details.append(el);
   if(row.cargo.queuePolls>0){
    const queue=document.createElement('div');
    queue.className='dev-queue-result';
    queue.textContent='Опросов во время сборки '+row.cargo.queuePolls+' · новых ревизий в очереди '+row.cargo.queuedRevisions+' · заменено более свежими '+row.cargo.coalescedRevisions;
    details.append(queue);
   }
  }
  for(const s of row.stages){
   const el=document.createElement('div');
   const breakdown=Number.isFinite(s.networkMs)&&Number.isFinite(s.localMs)?' · сеть '+devTime(s.networkMs)+' · локально '+devTime(s.localMs):'';
   el.textContent=(devStages[s.stage]||s.stage)+' · '+devTime(s.durationMs)+breakdown+' · '+({ok:'готово',error:'ошибка',deferred:'отложено',superseded:'заменено'}[s.status]||s.status);
   details.append(el);
  }
  host.append(details);
 }
 host.scrollTop=scroll;
}
async function refreshDevHistory(force=false){
 if(!devActive()||devSnapshot.project!=='drmBuildManager'||devHistoryBusy||!$('devPerformance')?.open)return;
 if(!force&&Date.now()-devHistoryAt<8000)return;
 devHistoryBusy=true;devHistoryAt=Date.now();
 const root=devSnapshot.sessionRoot;
 try{
  const rows=await invoke('dev_history');
  if(root===devSnapshot?.sessionRoot)renderDevHistory(rows);
 }catch(e){$('devStats').textContent='История недоступна · '+String(e);}
 finally{devHistoryBusy=false;}
}
async function exportDevReport(){
 const button=$('devExport'),result=$('devReport');
 button.disabled=true;result.textContent='Подготовка отчёта…';
 try{result.textContent='Файл сохранён · '+await invoke('dev_export');}
 catch(e){result.textContent='Не удалось сохранить отчёт · '+String(e);}
 finally{button.disabled=false;}
}
function devMetric(stage,sha,durationMs){
 if(!devArchiveEnabled||!sha)return;
 void invoke('dev_ui_metric',{sha,stage,durationMs:Math.max(0,Math.round(durationMs))}).catch(()=>{});
}
if($('devPerformance'))$('devPerformance').ontoggle=()=>void refreshDevHistory(true);
if($('devExport'))$('devExport').onclick=exportDevReport;
setInterval(()=>{
 if(devBooted&&devArchiveEnabled&&!devReloadPending)void saveDevCheckpoint().catch(e=>{if($('devReport'))$('devReport').textContent='Снимок не сохранён · '+String(e);});
},5000);

function devStorageGet(key){try{return window.sessionStorage.getItem(key);}catch{return null;}}
function devStorageSet(key,value){try{if(value===null)window.sessionStorage.removeItem(key);else window.sessionStorage.setItem(key,value);}catch{}}
function captureDevUiState(){
 const scrollOf=id=>{const el=$(id);return el?Math.round(el.scrollTop||0):0;};
 const openOf=id=>{const el=$(id);return el?!!el.open:false;};
 return {
  schema:1,
  performanceOpen:!!$('devPerformance')?.open,
  savedAt:Date.now(),
  devActive:devActive(),
  devBranch:$('devBranch')?.value||'develop',
  devNativeExe:$('devNativeExe')?.value||'',
  devTrustedRoot:$('devTrustedRoot')?.value||'',
  workspace:$('workspace')?.value||'',
  activeWorkspace:active?.workspace||'',
  selectedProfile,
  projectSearch:$('projectSearch')?.value||'',
  revisionChoice:$('revisionChoice')?.value||'',
  remoteTarget,
  remoteWorkspace,
  advancedVersionsOpen:openOf('advancedVersions'),
  revisionHistoryOpen:openOf('revisionHistory'),
  localChangesOpen:openOf('localChanges'),
  devChangesOpen:openOf('devChanges'),
  viewOverviewHidden:$('view-overview')?.hidden??false,
  viewProjectsHidden:$('view-projects')?.hidden??false,
  scrollDetails:scrollOf('details'),
  scrollOverviewEvents:scrollOf('overviewEvents'),
  scrollBuildLiveLog:scrollOf('buildLiveLog'),
  scrollDevEvents:scrollOf('devEvents'),
  scrollPage:Math.round(document.scrollingElement?.scrollTop||document.documentElement?.scrollTop||0),
  journalEntries:journalEntries.slice(-200),
  lastResult,
  buildStartedAt,
  buildFinishedAt,
  building,
  stepTimings:stepTimings.slice(-40),
  buildCacheEvidence:{...buildCacheEvidence},
  devOperationMs
 };
}
function persistDevUiState(){
 if(!devActive()&&!devSnapshot?.active)return;
 const state=captureDevUiState();
 devStorageSet(DEV_UI_STATE_KEY,JSON.stringify(state));
 devStorageSet(DEV_JOURNAL_KEY,JSON.stringify(journalEntries.slice(-200)));
}
function readPersistedDevUiState(){
 const raw=devStorageGet(DEV_UI_STATE_KEY);
 if(!raw)return null;
 try{
  const state=JSON.parse(raw);
  if(!state||state.schema!==1)return null;
  return state;
 }catch{return null;}
}
function clearPersistedDevUiState(){
 devStorageSet(DEV_UI_STATE_KEY,null);
 devStorageSet(DEV_JOURNAL_KEY,null);
}
function restoreDevUiState(state){
 if(!state||state.schema!==1)return;
 if(state.devBranch&&$('devBranch'))$('devBranch').value=state.devBranch;
 if(state.devNativeExe&&$('devNativeExe'))$('devNativeExe').value=state.devNativeExe;
 if(typeof state.devTrustedRoot==='string'&&$('devTrustedRoot'))$('devTrustedRoot').value=state.devTrustedRoot;
 if(state.workspace&&$('workspace'))$('workspace').value=state.workspace;
 if(state.projectSearch&&$('projectSearch'))$('projectSearch').value=state.projectSearch;
 if(state.advancedVersionsOpen!==undefined&&$('advancedVersions'))$('advancedVersions').open=state.advancedVersionsOpen;
 if(state.revisionHistoryOpen!==undefined&&$('revisionHistory'))$('revisionHistory').open=state.revisionHistoryOpen;
 if(state.localChangesOpen!==undefined&&$('localChanges'))$('localChanges').open=state.localChangesOpen;
 if(state.devChangesOpen!==undefined&&$('devChanges'))$('devChanges').open=state.devChangesOpen;
 if(Array.isArray(state.journalEntries)&&state.journalEntries.length){
  for(const entry of state.journalEntries){
   if(!journalEntries.some(existing=>existing.time===entry.time&&existing.message===entry.message)){
    journalEntries.push(entry);
   }
  }
  if(journalEntries.length>300)journalEntries.splice(0,journalEntries.length-300);
  renderJournalEntries();
 }
 if(state.lastResult&&typeof state.lastResult==='string')lastResult=state.lastResult;
 if(Number.isFinite(state.buildStartedAt))buildStartedAt=state.buildStartedAt;
 if(Number.isFinite(state.buildFinishedAt))buildFinishedAt=state.buildFinishedAt;
 if(Array.isArray(state.stepTimings))stepTimings=state.stepTimings.slice(-40);
 if(state.buildCacheEvidence&&typeof state.buildCacheEvidence==='object')buildCacheEvidence={cached:state.buildCacheEvidence.cached||0,skipped:state.buildCacheEvidence.skipped||0};
 if(Number.isFinite(state.devOperationMs))devOperationMs=state.devOperationMs;
 if(state.remoteTarget&&typeof state.remoteTarget==='object'){remoteTarget=state.remoteTarget;remoteWorkspace=state.remoteWorkspace||'';}
 requestAnimationFrame(()=>{
  const scrollTo=(id,top)=>{const el=$(id);if(el&&Number.isFinite(top))el.scrollTop=top;};
  scrollTo('details',state.scrollDetails);
  scrollTo('overviewEvents',state.scrollOverviewEvents);
  scrollTo('buildLiveLog',state.scrollBuildLiveLog);
  scrollTo('devEvents',state.scrollDevEvents);
  if(Number.isFinite(state.scrollPage)){
   try{document.scrollingElement?.scrollTo?.({top:state.scrollPage});}catch{
    if(document.documentElement)document.documentElement.scrollTop=state.scrollPage;
   }
  }
 });
}
let remoteTarget=null,remoteWorkspace='',appRunning=false,releaseAvailable=false,settingsWrite=Promise.resolve();
let clickStarted=0,measurement=null;
let buildCacheEvidence={cached:0,skipped:0};const recentBuildOutcomes=[];
const folderStates=new Map();let profiles=[],active=null,settings={theme:'dark',outputDirectory:'',closeOnSuccess:false,nativeJobs:0,productionBuild:false,previewUpdates:false},busy=false,building=false,lastStep=0,outputInfo=null,lastResult='Ожидание',availableProfiles=[],selectedProfile='',profileError='',buildStartedAt=0,buildFinishedAt=0,stopRequested=false,stepTimings=[],updating=false,appUpdating=false,gitStatusError='';
// Идентичность проекта не меняет путь сборки, профиль или SHA.
const copyOrigins=new Map();
function sourceFolder(p){
 const key=JSON.stringify([p.origin,p.workspace]);
 if(!copyOrigins.has(key)){
  let path;
  try{path=localStorage.getItem('dbm.source.'+key);}catch{}
  copyOrigins.set(key,path||p.workspace);
 }
 return copyOrigins.get(key);
}
function linkCopy(before,after){
 if(!before||before.origin!==after.origin||sameWorkspace(before.workspace,after.workspace))return;
 const key=JSON.stringify([after.origin,after.workspace]),path=sourceFolder(before);
 copyOrigins.set(key,path);
 try{localStorage.setItem('dbm.source.'+key,path);}catch{log('Имя проекта сохранено только до закрытия приложения.');}
}
function projectName(p){
 const source=sourceFolder(p);
 if(source!==p.workspace)return name(source);
 const repo=p.origin?.match(/[/:]([^/:]+?)(?:\.git)?$/)?.[1];
 return repo&&/[\\/]worktrees[\\/]...-[0-9a-f]{8}(-\d+)?$/i.test(p.workspace)?repo:name(p.workspace);
}
function pickerName(p){
 const label=projectName(p);
 if(sourceFolder(p)!==p.workspace||label!==name(p.workspace))return label+' · '+p.sha.slice(0,12)+' · '+name(p.workspace);
 if(profiles.some(q=>q.workspace!==p.workspace&&q.origin===p.origin&&sourceFolder(q)===p.workspace))return label+' · исходная папка · '+p.sha.slice(0,12);
 if(profiles.some(q=>q.workspace!==p.workspace&&projectName(q)===label))return label+' · '+displayPath(p.workspace);
 return label;
}
// A temporary build workspace is never the selected project or the restart target.
const workspaceKey=p=>displayPath(p).replace(/\\/g,'/').replace(/\/$/,'').toLowerCase();
const sameWorkspace=(a,b)=>!!a&&!!b&&workspaceKey(a)===workspaceKey(b);
function remembered(key){try{return localStorage.getItem(key)||'';}catch{return '';}}
function remember(key,value){try{localStorage.setItem(key,value);}catch{}}
function profileKey(project){return 'dbm.profile.v1.'+JSON.stringify([workspaceKey(project.workspace),project.origin]);}
function rememberSelection(){
 if(!active)return;
 const source=sourceFolder(active);
 if(sameWorkspace(source,active.workspace)){
  remember('dbm.lastWorkspace.v1',active.workspace);
  if(selectedProfile)remember(profileKey(active),selectedProfile);
 }
}
function requireWorkspace(project,workspace){
 if(!sameWorkspace(project?.workspace,workspace))throw Error('Ответ Git относится к другой рабочей папке. Выбранный проект сохранён.');
}
function matchingUpstream(project,target){
 return project.branch!=='HEAD'&&target?.ref==='refs/remotes/origin/'+project.branch;
}
let revisionRequest=0,profileRequest=0,outputRequest=0,outputError='Нет подтверждённой сборки текущего SHA',runningRequest=0;
function name(path){return (path||'').split(/[\\/]/).filter(Boolean).pop()||path;}
function stamp(){return new Date().toLocaleTimeString('ru-RU');}
function cleanCompilerOutput(message){
 return String(message).replace(/\x1b\[[0-?]*[ -/]*[@-~]/g,'').split(/\r?\n/).map(line=>{
  const text=line.replace(/^\s*\[llama-cpp-sys-2\s+[^\]]+\]\s*/,'');
  if(/^cargo::?rerun-if-(?:env-)?changed=/.test(text))return '';
  if(text!==line && /^[A-Z0-9_]+ = (?:Some\(.*\)|None)\s*$/.test(text))return '';
  // В исходном файле журнала остаётся строка от Cargo без изменений.
  const note=text.match(/^(.*\(\d+(?:,\d+)?\):\s*note:\s*)(.*)$/i);
  if(note && note[2].includes('\uFFFD')){
   const names=note[2].match(/"[^"\uFFFD]+"|'[^'\uFFFD]+'/g)||[];
   return note[1]+'текст повреждён до получения Builder'+(names.length?' · '+names.join(' '):'');
  }
  return text;
 }).filter(Boolean).join('\n');
}
function readableLogPaths(message){return message.replace(/\\\\\?\\UNC\\/gi,'\\\\').replace(/\\\\\?\\(?=[a-z]:\\)/gi,'');}
function isBuilderOrigin(origin){return /^(?:https:\/\/github\.com\/|ssh:\/\/git@github\.com\/|git@github\.com:)dreamkinru\/drmbuildmanager(?:\.git)?\/?$/i.test(String(origin||'').trim());}
async function selectBuilder(){
 if(busy||building||updating||appUpdating||appRunning||devActive())return;
 closeRepoPicker();
 if(isBuilderOrigin(active?.origin))return;
 lock(true);
 try{
  const candidates=profiles.filter(p=>isBuilderOrigin(p.origin)&&sameWorkspace(sourceFolder(p),p.workspace));
  let workspace=candidates.length===1?candidates[0].workspace:null;
  if(!workspace||!await invoke('folder_exists',{workspace}))workspace=await invoke('choose_workspace');
  if(!workspace)return;
  const project=await invoke('inspect_project',{workspace});
  requireWorkspace(project,workspace);
  if(!isBuilderOrigin(project.origin))throw Error('Выберите исходный Git-репозиторий dreamkinRU/drmBuildManager, а не папку установленного EXE. Если исходников нет: git clone --branch develop https://github.com/dreamkinRU/drmBuildManager.git drmBuildManager-dev (в отдельную папку).');
  profiles=await invoke('save_project',{workspace});
  await show(project);await refreshFolders();navigate('projects');
 }catch(e){hint(String(e));log(String(e));}finally{lock(false);}
}
const journalEntries=[];
function renderJournalEntries(){
 const text=journalEntries.map(entry=>entry.line).join('\n');
 const el=$('details');if(el){el.textContent=text.slice(-90000);el.scrollTop=el.scrollHeight;}
 const overview=$('overviewEvents');if(overview){overview.textContent=text||'Ожидание событий';overview.scrollTop=overview.scrollHeight;}
 const live=$('buildLiveLog');if(live){live.textContent=text.slice(-45000);live.scrollTop=live.scrollHeight;}
}
function log(message,eventTime=null){
 message=readableLogPaths(cleanCompilerOutput(message));
 if(!message)return;
 const line='['+(eventTime==null?stamp():new Date(eventTime*1000).toLocaleTimeString('ru-RU'))+'] '+message;
 const entry={time:eventTime==null?Date.now():eventTime*1000,message,line};
 const last=journalEntries[journalEntries.length-1];
 if(last&&last.message===message&&eventTime==null)return;
 journalEntries.push(entry);
 if(journalEntries.length>300)journalEntries.splice(0,journalEntries.length-300);
 renderJournalEntries();
}
function refreshBuildClock(){if(building&&buildStartedAt){const seconds=Math.floor((Date.now()-buildStartedAt)/1000);$('buildElapsed').textContent=Math.floor(seconds/60)+' мин '+String(seconds%60).padStart(2,'0')+' сек';}else if(buildStartedAt){const seconds=Math.floor(((buildFinishedAt||Date.now())-buildStartedAt)/1000);$('buildElapsed').textContent=Math.floor(seconds/60)+' мин '+String(seconds%60).padStart(2,'0')+' сек';}else $('buildElapsed').textContent='—';}
setInterval(refreshBuildClock,1000);
function hint(message){$('hint').textContent=message;}
function status(value,kind='idle'){$('status').textContent=value;$('status').dataset.state=kind;}
function navigate(page){if(page==='journal')setFullLog(true);}
function setFullLog(on){$('buildLiveLog').scrollIntoView({block:'nearest'});}

function renderAppUpdate(){const dev=devActive()||devBusy;$('appUpdate').disabled=dev||appUpdating||building||busy||updating;$('appUpdate').textContent=dev?'DEV · публичное обновление отключено':appUpdating?'Обновление…':'Обновить приложение';}
function confirmAppUpdate(message,acceptLabel){
 const dialog=$('appUpdateConfirm');
 $('appUpdateConfirmText').textContent=message;
 $('appUpdateAccept').textContent=acceptLabel;
 dialog.returnValue='cancel';
 return new Promise((resolve,reject)=>{
  const closed=()=>resolve(dialog.returnValue==='accept');
  dialog.addEventListener('close',closed,{once:true});
  try{dialog.showModal();$('appUpdateCancel').focus();}
  catch(error){dialog.removeEventListener('close',closed);reject(error);}
 });
}
async function updateApp(){
 if(devActive()||devBusy||appUpdating||building||busy||updating)return;
 appUpdating=true;$('appUpdateStatus').textContent='Проверка…';renderAppUpdate();
 try{
  let check=await invoke('check_app_update',{preview:!!settings.previewUpdates});
  let channel=check.preview?'Preview':'Stable';
  if(check.newerInstalled){$('appUpdateStatus').textContent='Установлена более новая версия';log('App update: установленная v'+check.currentVersion+' новее '+channel+' v'+check.version+'; понижение запрещено');return;}
  if(check.previewCheckError){
   log('App update: Stable v'+check.version+'; не удалось проверить Preview: '+check.previewCheckError);
   if(!check.available){$('appUpdateStatus').textContent='Stable актуален · Preview не проверен';return;}
  }
  if(!check.available){$('appUpdateStatus').textContent='Актуальная версия · '+channel;log('App update: уже установлена актуальная версия '+check.version+' · '+channel+' · '+check.sourceSha.slice(0,12));return;}
  let switching=check.preview&&!settings.previewUpdates;
  const message=(switching?'Stable v'+(check.stableVersion||check.currentVersion)+'. Доступен предварительный канал Preview v'+check.version+'. Перейти на Preview?\n':'Канал '+channel+'. ' )+'Скачать и установить drmBuildManager '+check.version+' ('+check.sourceSha.slice(0,12)+')? Приложение перезапустится. Настройки, проекты и журналы сохранятся. ZIP не требуется.';
  if(!await confirmAppUpdate(message,switching?'Перейти на Preview':'Установить обновление')){
   if(!switching||!check.stableRepair||!await confirmAppUpdate('Остаться на Stable и восстановить файлы версии '+check.stableRepair.version+'? Приложение перезапустится.','Восстановить Stable')){
    $('appUpdateStatus').textContent='Отменено';log('App update: переход или обновление отменены; канал не изменён');return;
   }
   check={...check.stableRepair,preview:false};channel='Stable';switching=false;
  }
  if(devActive()||devBusy){$('appUpdateStatus').textContent='Отменено: активирован DEV';return;}
  if(switching){
   // Persist only after the user explicitly accepts the channel switch.
   settings=await invoke('save_settings',{settings:{...settings,previewUpdates:true}});
   $('previewUpdates').checked=true;
  }
  $('appUpdateStatus').textContent='Загрузка…';log('App update: загрузка '+check.version+' · '+channel+' · '+check.sourceSha);
  const result=await invoke('install_app_update',{confirmed:true,expectedSourceSha:check.sourceSha,expectedManifestId:check.manifestId,preview:check.preview});
  if(!result.started){$('appUpdateStatus').textContent='Актуальная версия';return;}
  $('appUpdateStatus').textContent='Перезапуск…';
 }catch(e){const message=String(e);$('appUpdateStatus').textContent='Ошибка обновления';log('App update failed: '+message);window.alert('Не удалось обновить приложение:\n'+message);}
 finally{appUpdating=false;render();}
}
$('appUpdate').onclick=updateApp;


function renderBuildIntelligence(){
 const summary=$('buildInsightSummary'),list=$('buildInsightHistory');
 if(!summary||!list)return;
 if(!recentBuildOutcomes.length){summary.textContent='Фактические данные появятся после завершённой операции. Прогноз без измерений не строится.';return;}
 const last=recentBuildOutcomes[0];
 summary.textContent=last.result+' · '+last.elapsedMs+' мс от запроса до события завершения · SHA cache hits: '+last.cached+' · пропущено: '+last.skipped+'. Подготовка до команды '+(last.measure?.preparationMs??'—')+' мс · профиль '+(last.measure?.profileMs??'—')+' мс · от клика до окна '+(last.measure?.windowMs??'нет замера')+(last.measure?.windowMs!=null?' мс':'')+(last.measure?.ninja.length?' · '+last.measure.ninja.join(' · '):'');
 list.replaceChildren();
 for(const outcome of recentBuildOutcomes){
  const item=document.createElement('p');
  item.textContent=outcome.result+' · '+outcome.elapsedMs+' мс · cached '+outcome.cached+' / skipped '+outcome.skipped;
  list.append(item);
 }
}
function recordBuildOutcome(result){
 recentBuildOutcomes.unshift({result,measure:measurement,elapsedMs:Math.max(0,buildFinishedAt-buildStartedAt),cached:buildCacheEvidence.cached,skipped:buildCacheEvidence.skipped});
 if(recentBuildOutcomes.length>5)recentBuildOutcomes.length=5;
 renderBuildIntelligence();
}


function verifiedDevCacheRun(choice,proof,pair){
 const sha=proof.project?.sha;
 const rounds=proof.measurements;
 if(!/^[a-f0-9]{40}$/.test(sha)||choice.id!=='drmllmstudio-dev-'+sha||choice.steps!==15||
    proof.profile?.sha!==sha||proof.project.dirty!==false||!Array.isArray(rounds)||rounds.length!==(pair?2:1))return false;
 if(!rounds.every(m=>m.cached===14&&m.skipped===1&&Number.isFinite(m.profileMs)&&m.profileMs>0&&Number.isFinite(m.windowMs)&&m.windowMs>0))return false;
 // Даже первое открытие на CI может получить полностью восстановленные результаты.
 // Все команды должны иметь явное решение графа, шаг Production остаётся отдельным.
 return proof.stepTimings?.length===16&&proof.stepTimings.slice(0,15).every((t,i)=>
  t.step===i+1&&t.message==='Шаг '+(i+1)+'/15: 0 мс ('+(i===12?'пропущен':'кэш')+')');
}

async function observeWindow(sample){
 const limit=Date.now()+30000;
 while(measurement===sample&&Date.now()<limit){
  let visible;
  try{visible=await invoke('launched_window_visible');}catch{return;}
  if(visible==null||measurement!==sample)return;
  if(visible){
   sample.windowMs=Math.max(0,Date.now()-sample.click);
   log('Первое видимое окно Studio через '+sample.windowMs+' мс от клика');
   renderBuildIntelligence();
   return;
  }
  await new Promise(resolve=>setTimeout(resolve,80));
 }
}

async function refreshReleaseChannels(){
 const button=$('releaseChannelRefresh'),status=$('releaseChannelStatus');
 if(button.disabled)return;
 button.disabled=true;status.textContent='Проверяем опубликованные каналы…';
 try{
  const checks=await Promise.all([false,true].map(preview=>invoke('check_app_update',{preview})));
  const lines=checks.map((check,index)=>{
   const requested=index?'Preview':'Stable',resolved=check.preview?'Preview':'Stable';
   const identity=check.version+' · '+check.sourceSha;
   const note=check.newerInstalled?'на компьютере версия новее':check.available?'есть доступное обновление':'обновление не требуется';
   return requested+' → '+resolved+' · '+identity+' · '+note+(check.previewCheckError?' · Preview: '+check.previewCheckError:'');
  });
  status.textContent=lines.join('\n');releaseAvailable=checks.some(check=>check.available&&!check.newerInstalled);$('updatesToggle').classList.toggle('has-update',releaseAvailable);
 }catch(error){status.textContent='Проверка каналов не завершена: '+String(error);releaseAvailable=false;$('updatesToggle').classList.toggle('has-update',false);}
 finally{button.disabled=false;}
}
$('releaseChannelRefresh').onclick=refreshReleaseChannels;

async function refreshPersistedBuildHistory(){
 const list=$('persistedBuildHistory'),summary=$('persistedBuildSummary'),button=$('persistedBuildRefresh');
 if(!list||!summary||!button||button.disabled)return;
 button.disabled=true;summary.textContent='Читаем сохранённые манифесты…';
 try{
  const rows=await invoke('recent_builds',{workspace:active?.workspace||null,limit:5});
  if(!Array.isArray(rows))throw Error('Некорректный ответ истории');
  list.replaceChildren();
  for(const entry of rows){
   const el=document.createElement('p');
   const run=String(entry.runId||'—'),sha=String(entry.sourceSha||'').slice(0,12);
   const slow=entry.slowestStep;
   const longest=slow&&Number.isFinite(slow.durationMs)?' · самый долгий шаг '+Number(slow.number)+': '+Number(slow.durationMs)+' мс':'';
   el.textContent=String(entry.status)+' · '+String(entry.profileId||'')+' · '+sha+
     ' · cache '+Number(entry.cacheHits||0)+' / '+Number(entry.totalSteps||0)+
     ' · skipped '+Number(entry.skippedSteps||0)+longest+' · run '+run;
   const reasons=Array.isArray(entry.cacheDecisions)?entry.cacheDecisions:[];
   for(const decision of reasons.slice(0,12)){
    const row=document.createElement('small');
    row.textContent='Кэш · '+String(decision.component||'')+': '+String(decision.reason||'');
    row.style.display='block';el.append(row);
   }
   list.append(el);
  }
  summary.textContent=rows.length?rows.length+' записей из локальных манифестов. SHA файлов результатов здесь повторно не проверяются; для запуска применяется отдельная проверка.':'Подходящих сохранённых сборок нет.';
 }catch(error){summary.textContent='История недоступна: '+String(error);}
 finally{button.disabled=false;}
}
$('persistedBuildRefresh').onclick=refreshPersistedBuildHistory;


const doctorRecoveryGuidance=Object.freeze({
 git:'Установите Git for Windows или проверьте PATH. Ничего не удаляйте из рабочих копий.',
 rustc:'Проверьте Rust toolchain в профиле. Для сборки используйте штатную подготовку Portable Toolchain.',
 cargo:'Проверьте Cargo/Rust и версию, закреплённую профилем. Повторно устанавливать инструменты без проверки кэша не нужно.',
 node:'Проверьте установленный Node.js и версию в файле профиля Studio.',
 npm:'Проверьте комплектность установки Node.js и доступность npm.cmd в PATH.',
 python:'Проверьте установленный Python и путь к python.exe.',
 cmake:'Проверьте CMake в PATH или кэше Portable Toolchain.',
 ninja:'Проверьте ninja.exe в PATH или подготовленном Portable Toolchain.',
 nsis:'Не требуется для Portable-only; устанавливать NSIS не нужно.',
 msvc:'Проверьте C++ Build Tools, MSVC x64 и наличие vswhere. Не заменяйте компоненты вслепую.',
 'windows-sdk':'Проверьте Windows 10 SDK, Include и Lib для выбранной архитектуры.',
 webview2:'Проверьте наличие установленного WebView2 Runtime. Это компонент для интерфейса Builder.',
 libclang:'Проверьте libclang.dll и путь LIBCLANG_PATH для нативного профиля.',
 'vulkan-sdk':'Проверьте Vulkan SDK: headers, vulkan-1.lib и glslc.exe. Не путайте SDK с установленным GPU-драйвером.'
});
function doctorRecoveryHint(check){
 if(check.status==='OK'||(check.tool==='nsis'&&check.status!=='MISSING'))return '';
 return doctorRecoveryGuidance[check.tool]||'Проверьте путь инструмента и закреплённые версии в профиле.';
}

async function refreshEnvironmentDoctor(){
 const button=$('doctorRefresh'),summary=$('doctorSummary'),root=$('doctorChecks');
 if(button.disabled)return;
 button.disabled=true;summary.textContent='Проверяем установленные инструменты…';
 try{
  const checks=await invoke('doctor');
  if(!Array.isArray(checks)||!checks.length)throw Error('Диагностика не вернула список инструментов');
  root.replaceChildren();
  const identity=document.createElement('div'),identityTitle=document.createElement('strong'),identityDetail=document.createElement('small');
  identityTitle.textContent='Запущенный EXE';
  identityDetail.textContent='Вычисление SHA-256…';
  identity.append(identityTitle,identityDetail);root.append(identity);
  const copyReport=document.createElement('button');
  copyReport.type='button';copyReport.className='secondary';copyReport.textContent='Копировать диагностический JSON';copyReport.disabled=true;
  identity.append(copyReport);
  const provenanceButton=document.createElement('button'),provenanceDetail=document.createElement('small');
  provenanceButton.type='button';provenanceButton.className='secondary';provenanceButton.textContent='Сверить с Stable / Preview';provenanceButton.disabled=true;
  identity.append(provenanceButton,provenanceDetail);
  void invoke('builder_self_diagnostics').then(info=>{
   copyReport.disabled=false;
   provenanceButton.disabled=false;
   provenanceButton.onclick=async()=>{
    provenanceButton.disabled=true;provenanceDetail.textContent='Проверяем публичные манифесты…';
    try{
     const result=await invoke('builder_public_provenance');
     info.publicProvenance=result;
     const matches=result.matches.map(x=>x.channel+' '+x.version+' · '+x.sourceSha);
     provenanceDetail.textContent=[matches.length?'Совпадение EXE: '+matches.join('; '):'Совпадений с доступными манифестами нет',result.unavailable.length?'Недоступны: '+result.unavailable.join(', '):''].filter(Boolean).join(' · ');
    }catch(error){delete info.publicProvenance;provenanceDetail.textContent='Проверка недоступна: '+String(error);}
    finally{provenanceButton.disabled=false;}
   };
   copyReport.onclick=async()=>{
    try{
     await navigator.clipboard.writeText(JSON.stringify({schemaVersion:1,builderDiagnostics:info,tools:checks,smartFast:'NOT_RUN',physicalAcceptance:'NOT_RUN'},null,2));
     copyReport.textContent='JSON скопирован';
    }catch(error){copyReport.textContent='Ошибка копирования: '+String(error);}
   };
   identityDetail.textContent=[info.version,info.path,'SHA-256: '+info.sha256,info.devSession?'Нативный DEV':info.devActive?'DEV активен в хосте':'Нет DEV-сессии','Канал: не подтверждён'].join(' · ');
  }).catch(error=>{identityDetail.textContent='Диагностика EXE недоступна: '+String(error);});
  for(const check of checks){
   const item=document.createElement('div'),heading=document.createElement('strong'),description=document.createElement('small');
   const ok=check.status==='OK',optional=check.tool==='nsis'&&check.status==='MISSING';
   const state=ok?'OK':optional?'не требуется для Portable':check.status==='TIMEOUT'?'превышено время ожидания':check.status==='ERROR'?'ошибка проверки':'не найден';
   heading.textContent=(ok?'✓ ':optional?'— ':'! ')+check.tool+' · '+state;
   description.textContent=[check.version,check.detail,check.path,doctorRecoveryHint(check)].filter(Boolean).join(' · ')||'Инструмент найден';
   item.append(heading,description);root.append(item);
  }
  const attention=checks.filter(check=>check.status!=='OK'&&!(check.tool==='nsis'&&check.status==='MISSING'));
  const toggle=$('doctorToggle');
  toggle.setAttribute?.('data-health',attention.length?'warning':'ok');
  toggle.setAttribute?.('data-tooltip',attention.length?'Требуют внимания: '+attention.map(x=>x.tool).join(', '):'Все инструменты проверены');
  summary.textContent=attention.length?checks.length+' инструментов проверено; '+attention.length+' требуют внимания. Это диагностика без установки и изменения кэшей.':checks.length+' инструментов проверено: все OK. Это проверка среды, не гарантия успешной сборки.';
 }catch(error){$('doctorToggle').setAttribute?.('data-health','warning');summary.textContent='Ошибка диагностики: '+String(error);}
 finally{button.disabled=false;}
}
function showDoctor(open){
 $('doctorPanel').hidden=!open;
 $('doctorToggle').setAttribute?.('aria-expanded',String(open));
 if(open)$('updatesClose').onclick();
}
$('doctorToggle').onclick=()=>showDoctor($('doctorPanel').hidden);
$('doctorRefresh').onclick=refreshEnvironmentDoctor;
$('doctorRefresh').addEventListener?.('click',()=>showDoctor(true));
document.addEventListener('keydown',e=>{if(e.key==='Escape')showDoctor(false);});
document.addEventListener('click',e=>{if(!e.target.closest?.('#environmentDoctor'))showDoctor(false);});

function formatCommitDate(value){if(!value)return 'Дата неизвестна';const date=new Date(value);return Number.isNaN(date.getTime())?'Дата неизвестна':date.toLocaleString('ru-RU',{dateStyle:'short',timeStyle:'short'});}
function formatRevisionVersion(value){return value?' · '+(String(value).startsWith('v')?'':'v')+value:' · версия неизвестна';}
function devActive(){return devSnapshot?.active===true;}
function isStudioOrigin(origin){
 const normalized=String(origin||'').trim().replace(/\/+$/,'').replace(/\.git$/i,'').replace(/\/+$/,'').toLowerCase();
 return ['https://github.com/dreamkinru/drmllmstudio','http://github.com/dreamkinru/drmllmstudio','ssh://git@github.com/dreamkinru/drmllmstudio','git@github.com:dreamkinru/drmllmstudio'].includes(normalized);
}
const DEV_PHASE_LABELS=Object.freeze({
 stable:'Стабильный режим',
 starting:'Запуск DEV',
 updating:'Обнаружены изменения · загрузка',
 building:'Компиляция',
 restarting:'Ожидание безопасного перезапуска',
 ready:'Актуально',
 pending:'Ожидание',
 failed:'Ошибка',
 stopped:'Остановлен'
});
function devPhaseLabel(phase){return DEV_PHASE_LABELS[phase]||phase||'—';}
function devLastCheckText(snap){
 if(!snap?.operation)return '';
 const match=String(snap.operation).match(/UNIX (\d+)/);
 if(!match)return '';
 return 'Последняя проверка GitHub: '+new Date(Number(match[1])*1000).toLocaleTimeString('ru-RU');
}
function devDisplayPhase(snap){
 if(!snap||snap.phase==='failed')return snap?.phase||'stable';
 if(snap.restartDeferredReason)return 'restarting';
 if(snap.phase==='ready'&&snap.queue?.pendingSha)return 'pending';
 return snap.phase||'stable';
}
function devQueueText(snap){
 const queue=snap?.queue;
 const fields=[];
 if(queue?.buildingSha)fields.push('Сборка '+queue.buildingSha.slice(0,12));
 if(queue?.pendingSha)fields.push('В очереди '+queue.pendingSha.slice(0,12));
 if(queue?.coalescedCount)fields.push('Объединено ревизий '+queue.coalescedCount);
 if(snap?.restartDeferredReason&&!snap.operation?.includes(snap.restartDeferredReason))fields.push(snap.restartDeferredReason);
 return fields.join(' · ');
}
function renderDevCompact(snap,enabled){
 const bar=$('devCompactBar');
 if(!bar)return;
 bar.hidden=!enabled;
 if(!enabled)return;
 const phase=devDisplayPhase(snap);
 bar.dataset.state=phase;
 $('devCompactState').textContent=devPhaseLabel(phase);
 $('devCompactSha').textContent=snap?.sha?snap.sha.slice(0,12):'—';
 $('devCompactBranch').textContent=snap?.branch||'—';
 const check=devLastCheckText(snap);
 $('devCompactCheck').textContent=check||'';
 $('devCompactCheck').hidden=!check;
}
function renderDev(){
 const snap=devSnapshot,enabled=devActive();
 $('devPanel').dataset.state=devDisplayPhase(snap);
 document.documentElement.dataset.devMode=enabled?(snap.mode||'dev'):'stable';
 $('devModeBadge').textContent=enabled?(snap.canReturnStable?'DEV':'DEV · Stable host'):'Stable';
 $('devModeBadge').dataset.state=devDisplayPhase(snap);
 $('devToggle').textContent=devBusy?'DEV…':enabled?(snap.canReturnStable?'Вернуться к Stable':'Остановить DEV'):'DEV';
 $('devToggle').disabled=devBusy||building||updating||appUpdating||appRunning||(!enabled&&!active);
 $('devSwitch').hidden=!enabled;$('devSwitch').disabled=devBusy||!enabled||$('devBranch').value.trim()===(snap?.branch||'');
 $('devBranch').disabled=devBusy;
 $('devState').textContent=snap?((snap.project?snap.project+' · ':'')+devPhaseLabel(devDisplayPhase(snap))):'Stable';
 const studio=isStudioOrigin(active?.origin);$('devNativeRow').hidden=!studio;$('devNativeExe').disabled=devBusy||enabled||!studio;
 $('devTrustedRow').hidden=!studio;$('devTrustedRoot').disabled=$('devTrustedBrowse').disabled=devBusy||enabled||!studio;
 $('devRevision').textContent=snap?.sha?(snap.sha+'\nRunning: '+(snap.runningSha||'—')+(snap.project==='drmLLMstudio'?'\nPublished: '+(snap.publishedSha||'—'):'')):'—';
 $('devVersion').textContent=snap?.sha?(formatCommitDate(snap.commitDate)+formatRevisionVersion(snap.version)):'—';
 $('devClassification').textContent=snap?(snap.classification+(snap.cacheHit?' · Core cache hit':' · кэш не использован')+' · сборок за сессию '+(snap.compileCount??0)+' · публикаций '+(snap.publicationCount??0)):'—';
 $('devOperation').textContent=(snap?.operation||'DEV не запущен. Stable и его данные не изменяются.').replace(/UNIX (\d+)/g,(_,seconds)=>new Date(Number(seconds)*1000).toLocaleTimeString('ru-RU'));
 const queueText=devQueueText(snap);
 if(queueText)$('devOperation').textContent+=' · '+queueText;
 const lastCheck=devLastCheckText(snap);
 $('devLastCheck').textContent=lastCheck;
 $('devLastCheck').hidden=!lastCheck;
 $('devActions').textContent=(snap?.actions||[]).join('\n');
 $('devDuration').textContent=snap?.lastDurationMs!=null?'Последняя операция DEV · '+devTime(snap.lastDurationMs):'';
 if(devOperationMs!=null)$('devDuration').textContent+=(snap?.lastDurationMs!=null?' · ':'')+'Отклик команды DEV: '+devOperationMs+' мс · цель ≤1000 мс, не физическая приёмка';
 if(Number.isFinite(snap?.activeOperation?.elapsedMs))$('devDuration').textContent+=' · Текущий этап '+snap.activeOperation.elapsedMs+' мс';
 $('devEndpoint').textContent=snap?.endpointUrl?'Studio loopback endpoint: '+snap.endpointUrl:'';
 $('devRecovery').hidden=!snap?.recovery;$('devRecovery').textContent=snap?.recovery||'';
 $('devChanges').hidden=!snap?.changedPaths?.length;displayRows('devChangeRows',snap?.changedPaths||[]);
 $('devEvents').textContent=(snap?.events||[]).slice(-20).map(event=>'['+new Date(event.timestamp*1000).toLocaleTimeString('ru-RU')+'] '+event.kind+' · '+event.message+(event.durationMs!=null?' · '+event.durationMs+' мс':'')).join('\n')||'События DEV появятся после запуска.';
 if($('devPerformance'))$('devPerformance').hidden=!enabled||snap.project!=='drmBuildManager';
 renderDevCompact(snap,enabled);
 renderAppUpdate();
}
const devCssRequests=new Set();
async function applyDevCss(snap){
 if(!snap.canReturnStable||snap.phase!=='ready'||snap.classification!=='frontend-css'||!snap.sha||devCssSha===JSON.stringify([snap.sessionRoot,snap.branch,snap.sha]))return;
 const key=JSON.stringify([snap.sessionRoot,snap.branch,snap.sha]);
 if(devCssRequests.has(key))return;
 devCssRequests.add(key);
 try{
 const cssStarted=devClock();
 const css=await invoke('dev_frontend_asset',{asset:'style.css',expectedSha:snap.sha});
 if(devBusy||devSnapshot?.phase!=='ready'||JSON.stringify([devSnapshot.sessionRoot,devSnapshot.branch,devSnapshot.sha])!==key)return;
 if(typeof CSSStyleSheet==='undefined'||!document.adoptedStyleSheets)throw Error('WebView не поддерживает обновление стилей DEV');
 const sheet=new CSSStyleSheet();
 sheet.replaceSync(css);
 if(!sheet.cssRules.length)throw Error('DEV CSS не содержит применимых правил');
 document.adoptedStyleSheets=[...document.adoptedStyleSheets.filter(item=>item!==devStyleSheet),sheet];
 devStyleSheet=sheet;
 devCssSha=key;devMetric('ui.css',snap.sha,devClock()-cssStarted);log('Builder DEV: CSS hot apply без Core-сборки · '+snap.sha.slice(0,12));
 }finally{devCssRequests.delete(key);}
}
async function requestDevBundle(snap){
 if(!snap.canReturnStable||snap.phase!=='ready'||!['frontend-js','frontend-html'].includes(snap.classification)||!snap.sha||window.__DBM_DEV_RUNTIME_SHA__===snap.sha||devBundleSha===snap.sha||devReloadPending||window.__DBM_DEV_FAILED_SHA__===snap.sha)return;
 if(building||busy||updating||appUpdating||appRunning)return;
 devBundleSha=snap.sha;
 try{
  const bundle=await invoke('dev_frontend_bundle',{expectedSha:snap.sha});
  // A build or branch switch can start while the native bundle is in flight.
  if(devSnapshot?.sha!==snap.sha||!devSnapshot.canReturnStable||devSnapshot.phase!=='ready'||
     devSnapshot.branch!==snap.branch||devSnapshot.sessionRoot!==snap.sessionRoot||
     building||busy||updating||appUpdating||appRunning||devBusy){
   if(devBundleSha===snap.sha)devBundleSha='';
   return;
  }
  if(typeof DBMDevRuntime==='undefined')throw Error('DEV runtime недоступен');
  DBMDevRuntime.validateBundle(bundle,snap.sha);
  window.sessionStorage.setItem(DBMDevRuntime.pendingKey,JSON.stringify(bundle));
  persistDevUiState();
  devStorageSet("dbm.dev.bundle-start",JSON.stringify({sha:snap.sha,at:Date.now()}));
  devReloadPending=true;log('Builder DEV: JS/HTML bundle проверен; frontend reload без Rust · '+snap.sha.slice(0,12));
  window.location.assign('?dev='+snap.sha);
 }catch(error){devBundleSha='';devReloadPending=false;if(devSnapshot)devSnapshot.recovery=String(error);log('DEV bundle не применён: '+String(error));renderDev();}
}
let devUpdateNoticeTimer=0;
function showDevUpdateNotice(snap,previousSha){
 const notice=$('devUpdateNotice');
 if(!notice)return;
 const changed=(snap.changedPaths||[]).slice(0,10);
 const classification=snap.classification||'изменения';
 notice.textContent='Обновление DEV · '+devPhaseLabel(devDisplayPhase(snap))+' · '+String(snap.sha||'').slice(0,12)+(previousSha&&previousSha!==snap.sha?' (было '+String(previousSha).slice(0,12)+')':'')+(changed.length?'\nИзменённые компоненты:\n'+changed.join('\n'):'');
 notice.hidden=false;
 clearTimeout(devUpdateNoticeTimer);
 devUpdateNoticeTimer=setTimeout(()=>{notice.hidden=true;},8000);
}
function isRepetitivePollMessage(message){
 const text=String(message||'');
 if(/^Отслеживание GitHub · интервал \d+ с · последняя проверка UNIX \d+$/.test(text))return true;
 if(/^GitHub poll: no change/.test(text))return true;
 return false;
}
async function pollDev(){
 if(devBusy)return;
 const request=++devPoll,previous=devSnapshot;
 try{
  const snap=await invoke('dev_status');
  if(request!==devPoll)return;
  const previousSha=previous?.sha||'';
  devSnapshot=snap;renderDev();
  if(devRestoreMetric&&snap?.canReturnStable&&(snap.runningSha||snap.sha)){
   devMetric(devRestoreMetric.stage,devRestoreMetric.sha||snap.runningSha||snap.sha,devRestoreMetric.ms);
   devRestoreMetric=null;
  }
  void refreshDevHistory();
  if(previous&&previous.sessionRoot!==snap?.sessionRoot){
   $('devReport').textContent='';$('devRuns').replaceChildren();$('devChart').replaceChildren();$('devStats').textContent='Ожидание замеров';devHistoryAt=0;
  }
  if(snap?.sha&&snap.sha!==previousSha&&previous&&snap.phase!=='stable'&&snap.phase!=='starting'){
   showDevUpdateNotice(snap,previousSha);
  }
  for(const event of (snap.events||[])){
   const key=[event.timestamp,event.kind,event.message].join('|');if(devSeenEvents.has(key))continue;
   devSeenEvents.add(key);if(!previous)continue;
   if(isRepetitivePollMessage(event.message))continue;
   log('DEV '+event.kind+': '+event.message+(event.durationMs!=null?' · '+event.durationMs+' мс':''),event.timestamp);
  }
  await applyDevCss(snap);
  await requestDevBundle(snap);
 }catch(error){if(devActive())$('devOperation').textContent='Статус DEV временно недоступен: '+String(error);}
}
async function beginDev(branch,cacheOnly=false){
 const name=String(branch||'').trim();
 if(devBusy||building||updating||appUpdating||appRunning||!active)return;
 devBusy=true;const started=Date.now();renderDev();
 try{
  const studio=isStudioOrigin(active.origin);
  const trustedStudioRoot=studio?$('devTrustedRoot').value.trim()||null:null;
  if(studio)remember('dbm.studioTrustedRoot.v1',trustedStudioRoot||'');
  const snap=await invoke('dev_start',{workspace:active.workspace,branch:name,nativeExe:studio?$('devNativeExe').value.trim()||null:null,trustedStudioRoot,cacheOnly});
  devOperationMs=Math.max(0,Date.now()-started);devSnapshot=snap;devCssSha='';devBundleSha='';devReloadPending=false;window.__DBM_DEV_FAILED_SHA__='';log('DEV команда принята за '+devOperationMs+' мс · '+name);
 }catch(error){devSnapshot={active:false,mode:'stable',phase:'failed',branch:name,operation:String(error),events:[],actions:[],changedPaths:[]};log('DEV не запущен: '+String(error));}
 finally{devBusy=false;renderDev();}
}
async function stopDev(){
 if(devBusy||building||updating||appUpdating||appRunning)return;
 devBusy=true;renderDev();
 try{const snap=await invoke('dev_stop');devSnapshot=snap;log(snap.canReturnStable?'DEV остановлен; выполнен проверенный возврат к Stable.':'DEV остановлен; Stable и его данные не изменены.');}
 catch(error){log('Возврат к Stable не выполнен: '+String(error));if(devSnapshot)devSnapshot.recovery=String(error);}
 finally{devBusy=false;renderDev();}
}
$('devTrustedRoot').value=remembered('dbm.studioTrustedRoot.v1');
$('devTrustedRoot').onchange=()=>remember('dbm.studioTrustedRoot.v1',$('devTrustedRoot').value.trim());
$('devTrustedBrowse').onclick=async()=>{
 if(devBusy||devActive()||!isStudioOrigin(active?.origin))return;
 try{const selected=await invoke('choose_workspace');if(selected&&!devBusy&&!devActive()&&isStudioOrigin(active?.origin)){$('devTrustedRoot').value=selected;remember('dbm.studioTrustedRoot.v1',selected);}}
 catch(error){log('Studio A1 runtime: '+String(error));}
};
$('devToggle').onclick=()=>devActive()?stopDev():beginDev($('devBranch').value);
$('devSwitch').onclick=()=>beginDev($('devBranch').value);
async function showSavedDevSessions(){
 const button=$('devSavedRefresh'),list=$('devSavedList');
 if(devActive()||devBusy||!active)return;
 const workspace=active.workspace,origin=active.origin;
 button.disabled=true;list.textContent='Проверка сохранённых сессий…';
 try{
  const rows=await invoke('dev_saved_sessions');
  if(active?.workspace!==workspace||active?.origin!==origin||devActive()){list.textContent='Проект или режим изменился. Повторите проверку.';return;}
  const project=isBuilderOrigin(origin)?'drmBuildManager':isStudioOrigin(origin)?'drmLLMstudio':'';
  const matches=rows.filter(row=>row.project===project);
  list.replaceChildren();
  if(!matches.length){list.textContent='Нет подходящих сохранённых сессий.';return;}
  for(const row of matches){
   const item=document.createElement('button');item.type='button';item.className='secondary';
   item.textContent=row.branch+' · '+(row.runningSha||row.lastGoodSha||'—').slice(0,12)+' · '+row.phase;
   item.onclick=()=>{
    if(active?.workspace!==workspace||active?.origin!==origin||devActive()||devBusy)return;
    $('devBranch').value=row.branch;
    log('Выбрана сохранённая ветка DEV: '+row.branch+'. Для входа нажмите DEV.');
   };
   list.append(item);
   if(project==='drmBuildManager'){
    const restore=document.createElement('button');restore.type='button';restore.className='secondary';restore.textContent='Восстановить из кэша · '+row.branch;
    restore.onclick=()=>{if(active?.workspace!==workspace||active?.origin!==origin||devActive()||devBusy)return; $('devBranch').value=row.branch;return beginDev(row.branch,true);};
    list.append(restore);
   }
  }
 }catch(error){list.textContent='Список DEV недоступен: '+String(error);}
 finally{button.disabled=false;}
}
if($('devSavedRefresh'))$('devSavedRefresh').onclick=showSavedDevSessions;
setInterval(()=>{if(devBooted)void pollDev();},1000);
// Сохранённые результаты служат только для чтения. Они не задают remoteTarget.
const revisionCache=new Map();
function historyKey(project){
 const origin=(project.origin||'').replace(/^(https?:\/\/).*@/i,'$1').split(/[?#]/)[0];
 return 'dbm.revisions.v1.'+JSON.stringify([project.workspace,origin]);
}
function revisionHistory(project){
 const key=historyKey(project);
 if(!revisionCache.has(key)){
  let rows=[];
  try{
   const data=JSON.parse(localStorage.getItem(key));
   if(Array.isArray(data))rows=data.filter(x=>x&&typeof x.ref==='string'&&typeof x.sha==='string'&&/^[a-f0-9]{40}$/i.test(x.sha)&&typeof x.checkedAt==='string').slice(0,5);
  }catch{}
  revisionCache.set(key,rows);
 }
 return revisionCache.get(key);
}
function recordCheck(project,target){
 const {ref,sha,date,version}=target,key=historyKey(project);
 const rows=[{ref,sha,date,version,checkedAt:new Date().toISOString()},...revisionHistory(project)].slice(0,5);
 revisionCache.set(key,rows);
 try{localStorage.setItem(key,JSON.stringify(rows));}catch{log('История проверок доступна только в текущем сеансе.');}
}
function displayRows(id,lines){
 const root=$(id);
 root.replaceChildren(...lines.map(line=>{const p=document.createElement('p');p.textContent=line;return p;}));
}
function renderVersions(){
 const root=$('versionCards');root.replaceChildren();
 $('revisionHistory').hidden=true;$('localChanges').hidden=true;
 if(!active){$('profileMark').hidden=true;return;}
 const card=(title,lines)=>{const el=document.createElement('article');el.className='version-card';const strong=document.createElement('strong');strong.textContent=title;el.append(strong);for(const line of lines){const p=document.createElement('p');p.textContent=line;el.append(p);}root.append(el);return el;};
 const history=revisionHistory(active),last=history[0];
 $('revisionHistory').hidden=!last;
 displayRows('historyRows',history.map(x=>formatCommitDate(x.checkedAt)+' · '+x.ref.replace('refs/remotes/origin/','')+' · '+x.sha.slice(0,12)+formatRevisionVersion(x.version)));
 $('localChanges').hidden=!active.dirty;
 displayRows('changeRows',active.dirty?['Первые 10 путей по данным Git',...(active.changedPaths||[])]:[]);
 const selected=remoteWorkspace===active.workspace?remoteTarget:null;
 card(selected&&selected.ref.startsWith('refs/heads/')?'Выбранная локальная ветка':'GitHub',selected?['Ветка: '+selected.ref.replace(/^refs\/remotes\/origin\//,'').replace(/^refs\/tags\//,''),'SHA: '+selected.sha.slice(0,12),formatCommitDate(selected.date)+formatRevisionVersion(selected.version),selected.sha===active.sha?'Актуальная ревизия':'Доступна другая ревизия']:last?['Ветка: '+last.ref.replace('refs/remotes/origin/',''),'SHA: '+last.sha.slice(0,12),formatCommitDate(last.date)+formatRevisionVersion(last.version),'Проверено '+formatCommitDate(last.checkedAt)+' · проверьте снова']:['Нажмите «Проверить новые ревизии»','Цель ещё не проверена']);
 card('Локальная копия',['Ветка: '+active.branch,'SHA: '+active.sha.slice(0,12),formatCommitDate(active.commitDate)+formatRevisionVersion(active.version),gitStatusError?'Состояние Git не проверено':active.dirty?'Есть локальные изменения':'Чистая рабочая копия']);
 $('updateProject').textContent=updating?'Обновление…':'Обновить рабочую копию';
 $('quickUpdate').textContent=updating?'Обновление…':'Обновить версию';
 const mark=$('profileMark');mark.hidden=false;const compatible=availableProfiles.some(p=>p.id===selectedProfile&&p.compatible);mark.textContent=compatible?'✓':'×';mark.classList.toggle('missing',!compatible);mark.dataset.tooltip=compatible?'Профиль совместим с текущим SHA':'Профиль не совместим с текущим SHA';

}
function profileTarget(profile){return profile?.sourceRef||profile?.sourceSha||'';}
function compatibleProfile(){
 return active&&availableProfiles.find(p=>p.id===selectedProfile&&p.compatible&&p.sourceSha?.toLowerCase()===active.sha.toLowerCase());
}
// Build intent is the displayed local SHA, never the source of a mismatched release profile.
function updateCandidate(){return active?.dirty?compatibleProfile()||null:null;}
function renderBuildActions(){
 const ready=!!compatibleProfile()&&!profileError&&!gitStatusError;
 const candidate=updateCandidate();
 for(const id of ['overviewBuildOnly','runBuild','quickBuild','projectBuild','buildOnly']){
  const el=$(id),only=id==='overviewBuildOnly'||id==='buildOnly';
  el.disabled=busy||building||updating||appUpdating||appRunning||devActive()||!ready;
  el.textContent=candidate?(only?'Собрать в отдельной копии':'Собрать и запустить в отдельной копии'):(only?'Только собрать':'Собрать и запустить');
 }
 if(candidate)$('buildProfileHint').textContent='Локальный SHA '+active.sha.slice(0,12)+'. Сборка этой же ревизии в отдельной папке после подтверждения.';
}
async function buildPreparation(label,operation){
 const started=Date.now();
 lastResult='Подготовка: '+label;$('buildCurrentOperation').textContent=lastResult;log(lastResult);render();
 const timer=setInterval(()=>{const seconds=Math.floor((Date.now()-started)/1000);$('buildCurrentOperation').textContent=label+' · '+seconds+' сек';log('Подготовка: '+label+' · '+seconds+' сек');},12000);
 try{const result=await operation();log(label+': завершено за '+(Date.now()-started)+' мс');return result;}
 catch(e){lastResult='Ошибка подготовки';$('buildCurrentOperation').textContent=label+': '+String(e);log(label+': '+String(e));throw e;}
 finally{clearInterval(timer);render();}
}
function cancelPreparation(message){lastResult='Подготовка отменена';$('buildCurrentOperation').textContent=message;log(message);render();}
// A dirty project can be built from a separate clean checkout of the SAME commit.
// Changing to another commit is exclusively an explicit source-update action.
async function buildWithUpdate(launch=true){
 if(busy||building||updating||appUpdating||appRunning||devActive()||!active)return;
 $('buildLiveLog').textContent='';lock(true);
 try{
  if(!await buildPreparation('Проверка локального Git',refreshGitSnapshot))return;
  const candidate=compatibleProfile();
  if(!candidate||profileError){cancelPreparation('Нет профиля для локального SHA '+active.sha.slice(0,12)+'. Обновите профиль или явно выберите нужную ревизию исходников.');return;}
  if(!active.dirty){
   log('Local First: сборка SHA '+active.sha.slice(0,12)+' по выбранному профилю; сеть для проверки актуальности не используется.');
   lock(false);return runBuild(launch);
  }
  const workspace=active.workspace,expectedSha=active.sha,original=active;
  if(!window.confirm('Создать отдельную чистую копию этой же ревизии '+expectedSha+' и '+(launch?'собрать и запустить':'собрать')+'? Исходная папка '+displayPath(workspace)+' останется выбранной; только сборка будет выполняться в отдельной копии.')){cancelPreparation('Создание отдельной рабочей копии не подтверждено.');return;}
  const updated=await invoke('update_project',{workspace,expectedSha,expectedDirty:true,allowWorktree:true,target:expectedSha,confirmed:true});
  if(updated.sha!==expectedSha||updated.dirty||updated.origin!==original.origin||sameWorkspace(updated.workspace,workspace)||active!==original)throw Error('Отдельная копия не соответствует подтверждённому проекту и SHA.');
  log('Git worktree для сборки: '+updated.workspace+' @ '+updated.sha);
  hint('Сборка в отдельной копии. Исходная папка остаётся выбранной.');
  lock(false);return runBuild(launch,updated,candidate.id);
 }catch(e){hint('Подготовка не выполнена: '+String(e));log(String(e));}
 finally{lock(false);}
}
function render(){renderVersions();renderDev();
 $('projectCount').textContent=String(profiles.length);
 $('currentName').textContent=active?projectName(active):'Не выбран';
 $('currentBranch').textContent=active?active.branch:'—';
 $('emptyOverview').hidden=!!active;$('activeOverview').hidden=!active;
 $('activeName').textContent=active?projectName(active):'—';
 $('activePath').textContent=displayPath(active?.workspace);
 $('buildProject').textContent=active?projectName(active)+' · '+active.branch:'Выберите репозиторий во вкладке «Проекты»';
 $('overviewPath').textContent=displayPath(active?.workspace);$('overviewBranch').textContent=active?.branch||'—';$('overviewSha').textContent=active?.sha||'—';$('overviewOrigin').textContent=active?.origin||'—';$('overviewDirty').textContent=active?(gitStatusError?'Состояние Git не проверено':active.dirty?'Есть изменения':'Чистая рабочая копия'):'—';
 const ready=!!active&&!!selectedProfile&&!profileError;const current=availableProfiles.find(p=>p.id===selectedProfile);$('profileSummary').textContent=current?.name||'Не выбран';$('profileCount').textContent=availableProfiles.length+' доступно';
 $('buildProfileHint').textContent=profileError||(!active?'Выберите проект.':ready?`Локальный SHA ${active.sha.slice(0,12)} · ${current.steps} шагов · без синхронизации`:'Выберите совместимый профиль сборки.');
 for(const id of ['overviewBuildOnly','runBuild','quickBuild'])$(id).disabled=!ready||busy||building||devActive();
 $('overviewStop').disabled=!building||stopRequested;
 renderAppUpdate();if(devActive())$('appUpdate').disabled=true;
 syncProfileSelectors();
 $('projectProfileHint').textContent=profileError|| (ready?'Профиль совместим с текущим SHA.':'Проверка профиля…');
 const updateDisabled=!active||sourceFolder(active)!==active.workspace||busy||building||updating||appUpdating||appRunning||devActive()||remoteWorkspace!==active?.workspace||!remoteTarget||(remoteTarget.sha===active?.sha&&(!remoteTarget.ref?.startsWith('refs/remotes/origin/')||matchingUpstream(active,remoteTarget)));
 const temporary=active&&sourceFolder(active)!==active.workspace;
 $('returnSource').hidden=!temporary;$('returnSource').disabled=busy||building||updating||appUpdating||appRunning||devActive();
 $('openCopy').hidden=!active||temporary||!remoteTarget||remoteWorkspace!==active?.workspace||remoteTarget.sha===active?.sha||(!active.dirty&&matchingUpstream(active,remoteTarget));
 $('openCopy').disabled=updateDisabled||temporary;
 $('updateProject').disabled=updateDisabled;
 $('quickUpdate').disabled=updateDisabled;
 $('refreshRevisions').disabled=!active||busy||building||updating||appUpdating||devActive();$('sourceSync').disabled=!active||busy||building||updating||appUpdating||devActive();
 
 $('projectBuild').disabled=!active||devActive();
 $('runBuild').disabled=!active||!selectedProfile||!!profileError||busy||building||devActive();

 $('buildStatus').textContent=building?(stopRequested?'Остановка…':'Выполняется'):active?(lastResult==='Ожидание'?'Готов к запуску':lastResult):'Проект не выбран';
 $('buildSummary').textContent=building?'Выполняется':lastResult;
 $('buildHint').textContent=profileError||(active?'Выберите профиль, совместимый с SHA проекта.':'Сначала подключите Git-проект.');
 for(const id of ['new','overviewAdd','heroBrowse','browse','inspect','save','workspace'])$(id).disabled=busy||building||devActive();
 const picker=$('headerProject');picker.replaceChildren(new Option('Выберите проект',''));for(const p of profiles){const o=new Option(pickerName(p),p.workspace);o.dataset&&(o.dataset.tooltip=p.workspace);picker.add(o);}picker.add(new Option('＋ Новый проект','@new'));picker.add(new Option('Открыть папку','@folder'));picker.value=active?.workspace||'';picker.disabled=busy||building||updating||devActive();renderRepoPicker();syncInlineControls();const sidebar=$('projects'),cards=$('projectCards');updateFooter();sidebar.replaceChildren();cards.replaceChildren();
 if(!profiles.length){sidebar.textContent='Нет проектов';cards.textContent='Добавьте первый проект через выбор папки.';}
 for(const p of profiles.filter(p=>pickerName(p).toLowerCase().includes($('projectSearch').value.toLowerCase()))){
   const b=document.createElement('button');b.className='saved-project'+(active?.workspace.toLowerCase()===p.workspace.toLowerCase()?' active':'');
   const icon=document.createElement('span');icon.className='small-project-icon';icon.textContent='⌘';
   const label=document.createElement('span');label.textContent=pickerName(p);b.append(icon,label);b.dataset.tooltip=p.workspace;b.onclick=()=>loadProject(p.workspace);sidebar.append(b);
   const card=document.createElement('button');card.className='project-card';
   const t=document.createElement('b');t.textContent=pickerName(p);const branch=document.createElement('span');branch.textContent=p.branch+' · '+p.sha.slice(0,8);
   const path=document.createElement('small');path.textContent=displayPath(p.workspace);const mark=document.createElement('span');mark.className='folder-status';setMark(mark,folderStates.get(p.workspace));card.classList.toggle('active',active?.workspace.toLowerCase()===p.workspace.toLowerCase());card.append(t,path,mark);card.onclick=()=>loadProject(p.workspace);cards.append(card);
 }
}
async function show(project,preferredProfile=remembered(profileKey(project))){if(active?.workspace!==project.workspace){remoteTarget=null;remoteWorkspace='';revisionRequest++;}$('advancedVersions').open=true;$('revisionChoice').replaceChildren(new Option('Выберите ветку или тег',''));active=project;gitStatusError='';outputInfo=null;selectedProfile='';profileError='';availableProfiles=[];$('workspace').value=project.workspace;$('title').textContent=projectName(project);$('branch').textContent=project.branch;$('sha').textContent=project.sha;$('origin').textContent=project.origin;status(project.dirty?'Изменённые файлы':'Чистая рабочая копия',project.dirty?'dirty':'clean');hint('Репозиторий проверен. Исходный код не изменён.');render();await refreshProfiles(preferredProfile);rememberSelection();}
async function showUpdatedWorkspace(updated,preferredProfile=''){
 linkCopy(active,updated);
 const previousTarget=remoteWorkspace===active?.workspace?remoteTarget:null;
 const refs=[...$('revisionChoice').options].map(option=>({text:option.textContent,value:option.value}));
 const selected=$('revisionChoice').value,opened=$('advancedVersions').open,origin=active?.origin;
 await show(updated,preferredProfile);
 if(previousTarget&&updated.origin===origin){
  $('revisionChoice').replaceChildren(...refs.map(option=>new Option(option.text,option.value)));
  $('revisionChoice').value=selected;remoteWorkspace=updated.workspace;remoteTarget=previousTarget;
 }
 $('advancedVersions').open=opened;render();
}
// A UI snapshot is never a substitute for the engine's Source Guard.
async function refreshGitSnapshot(){
 const before=active;if(!before)return false;
 let project;
 try{project=await invoke('inspect_project',{workspace:before.workspace});}
 catch(e){
  if(active!==before)return false;
  gitStatusError=String(e);outputInfo=null;status('Git не проверен','error');hint('Не удалось проверить Git: '+gitStatusError);log('Git inspection failed: '+gitStatusError);render();return false;
 }
 if(active!==before)return false;
 if(!sameWorkspace(project.workspace,before.workspace)||project.origin!==before.origin){gitStatusError='Git вернул другой проект';outputInfo=null;hint(gitStatusError);render();return false;}
 gitStatusError='';
 const identityChanged=project.sha!==before.sha||project.branch!==before.branch;
 const preferredProfile=selectedProfile;
 active=project;
 profiles=profiles.map(p=>p.workspace===before.workspace?project:p);
 $('branch').textContent=project.branch;$('sha').textContent=project.sha;$('origin').textContent=project.origin;
 status(project.dirty?'Изменённые файлы':'Чистая рабочая копия',project.dirty?'dirty':'clean');
 if(project.dirty!==before.dirty){outputInfo=null;outputRequest++;outputError=project.dirty?'Рабочая копия содержит локальные изменения':'Проверяется результат сборки текущего SHA';log('Git status: '+(project.dirty?'обнаружены локальные изменения':'рабочая копия чистая'));}
 if(identityChanged){
  remoteTarget=null;remoteWorkspace='';outputInfo=null;availableProfiles=[];selectedProfile='';profileError='';
  await refreshProfiles(preferredProfile);
  hint('Ревизия или репозиторий изменились. Проверьте профиль и повторите действие.');
  log('Git identity changed: '+before.sha+' → '+project.sha);render();return false;
 }
 render();return true;
}
async function reconcileBuildError(){
 lock(true);
 try{await refreshGitSnapshot();}
 finally{lock(false);}
}
function lock(value){if(value){revisionRequest++;runningRequest++;}busy=value;render();}
async function inspect(save=false){if(busy||building||updating||appUpdating||appRunning||devActive())return;const workspace=$('workspace').value.trim();if(!workspace){navigate('projects');$('workspace').focus();return;}lock(true);status('Проверка…','busy');try{const project=await invoke('inspect_project',{workspace});if(save){profiles=await invoke('save_project',{workspace});log('Проект сохранён: '+workspace);}await show(project,sameWorkspace(active?.workspace,project.workspace)?selectedProfile||remembered(profileKey(project)):remembered(profileKey(project)));log('Git inspection: '+project.branch+' @ '+project.sha.slice(0,12));}catch(e){hint(String(e));status('Ошибка','error');log('Ошибка проверки: '+String(e));}finally{lock(false);}}
async function loadProject(workspace){if(busy||building||updating||appUpdating||appRunning||devActive())return;$('workspace').value=workspace;await inspect(false);await refreshFolders();navigate('projects');}
async function browse(){if(busy||building||updating||appUpdating||appRunning||devActive())return;lock(true);try{const workspace=await invoke('choose_workspace');if(workspace){lock(false);$('workspace').value=workspace;navigate('projects');await inspect(true);await refreshFolders();}}catch(e){log('Ошибка диалога: '+String(e));}finally{lock(false);}}
async function chooseOutput(){try{const output=await invoke('choose_output');if(output)$('output').value=output;}catch(e){$('settingsHint').textContent=String(e);}}
async function runBuild(launch=true,execution=active,executionProfile=selectedProfile){if(!active||!selectedProfile||profileError||building||busy||updating||appUpdating||appRunning||devActive())return;building=true;outputInfo=null;outputRequest++;outputError='Сборка выполняется';stopRequested=false;buildStartedAt=Date.now();measurement={click:clickStarted||buildStartedAt,preparationMs:Math.max(0,buildStartedAt-(clickStarted||buildStartedAt)),profileMs:null,windowMs:null,ninja:[],watchWindow:launch&&selectedProfile.startsWith('drmllmstudio')};buildFinishedAt=0;stepTimings=[];buildCacheEvidence={cached:0,skipped:0};lastResult='Запуск сборки';lastStep=0;navigate('build');$('buildCurrentOperation').textContent='Подготовка · '+projectName(active);$('buildStatus').textContent='Подготовка сборки…';log('Запрос сборки: '+execution.workspace+' · '+executionProfile+' · SHA '+execution.sha+formatRevisionVersion(execution.version));$('stepLabel').textContent='Проверка среды';$('overviewProgress').style.width='3%';refreshBuildClock();render();try{await invoke('start_build',{workspace:execution.workspace,profileId:executionProfile,launch:launch,expectedSha:execution.sha});log('Команда принята движком; ожидаем события компилятора.');render();}catch(e){building=false;buildFinishedAt=Date.now();lastResult='Ошибка запуска';$('buildCurrentOperation').textContent='Ошибка: '+String(e);log('Запуск не удался: '+String(e));await reconcileBuildError();render();navigate('build');}}
async function stopBuild(){if(!building){if(appRunning){try{await invoke('stop_launched_app');appRunning=false;render();log('Запущенное приложение остановлено');}catch(e){log(String(e));}}return;}if(stopRequested)return;stopRequested=true;$('buildCurrentOperation').textContent='Останавливаем текущий процесс и дочерние процессы…';render();try{await invoke('stop_build');log('Запрошена остановка процесса; ожидаем завершения Job Object.');}catch(e){stopRequested=false;log('Ошибка Stop: '+String(e));$('buildCurrentOperation').textContent='Ошибка остановки: '+String(e);render();}}
function applyTheme(){document.documentElement.dataset.theme=settings.theme==='system'?'dark':settings.theme;}
async function saveSettings(){settings={theme:$('theme').value,outputDirectory:$('output').value.trim(),closeOnSuccess:$('closeOnSuccess').checked,nativeJobs:Number($('nativeJobs').value),productionBuild:$('productionBuild').checked,previewUpdates:$('previewUpdates').checked};try{await invoke('save_settings',{settings});applyTheme();$('settingsHint').textContent='Настройки сохранены.';}catch(e){$('settingsHint').textContent=String(e);}}
$('settingsOpen').onclick=()=>persistSettings({theme:settings.theme==='light'?'dark':'light'});
for(const id of ['new','overviewAdd','heroBrowse'])$(id).onclick=browse;
$('browse').onclick=browse;$('project-form').onsubmit=e=>{e.preventDefault();inspect(false);};$('save').onclick=()=>inspect(true);
$('workspace').oninput=()=>{hint('Нажмите «Проверить», чтобы загрузить введённый проект.');};
$('quickInspect').onclick=()=>active&&loadProject(active.workspace);
$('quickBuild').onclick=()=>{buildWithUpdate(true);};
$('projectBuild').onclick=()=>buildWithUpdate(true);
$('revisionChoice').onchange=async()=>{if(!active||busy||building||updating||appUpdating||devActive())return;const snapshot=active,workspace=active.workspace,ref=$('revisionChoice').value,request=++revisionRequest;remoteTarget=null;render();if(!ref)return;try{const result=await invoke('revision_details',{workspace,target:ref});if(request===revisionRequest&&active===snapshot&&$('revisionChoice').value===ref&&!busy){remoteWorkspace=workspace;remoteTarget=result;render();}}catch(e){if(request===revisionRequest&&active===snapshot)hint(String(e));}};
async function syncSources(){if(!active||busy||building||updating||appUpdating||appRunning||devActive())return;const workspace=active.workspace,preferredProfile=selectedProfile,opened=$('advancedVersions').open;remoteTarget=null;lock(true);try{log('Git fetch: '+workspace);const refs=await invoke('git_revisions',{workspace});if(isStudioOrigin(active.origin)){try{log('Проверка профилей Studio: '+await invoke('sync_release_profile',{workspace}));}catch(e){log('Профиль не обновлён: '+String(e));}}const latest=await invoke('latest_remote_revision',{workspace});const project=await invoke('inspect_project',{workspace});requireWorkspace(project,workspace);if(project.origin!==active.origin)throw Error('Origin изменился. Выберите проект явно.');await show(project,preferredProfile);$('revisionChoice').replaceChildren(new Option('Выберите ветку или тег',''),...refs.map(ref=>new Option(ref.replace(/^refs\//,''),ref)));if(latest&&refs.includes(latest.ref)){$('revisionChoice').value=latest.ref;remoteTarget=latest;remoteWorkspace=project.workspace;recordCheck(project,latest);}$('advancedVersions').open=opened;hint('Исходники проверены. Рабочая копия не переключалась.'+(profileError?' '+profileError:''));log('Git fetch: '+refs.length+' refs');}catch(e){hint('Синхронизация не выполнена: '+String(e));log(String(e));}finally{lock(false);}}
$('sourceSync').onclick=syncSources;$('refreshRevisions').onclick=syncSources;
async function updateVersion(mode='inPlace'){
 if(!active||busy||building||updating||appUpdating||appRunning||devActive())return;
 const checked=remoteWorkspace===active.workspace?remoteTarget:null;
 if(!checked){hint('Сначала проверьте новые ревизии и выберите цель.');return;}
 lock(true);try{if(!await refreshGitSnapshot())return;}finally{lock(false);}
 const workspace=active.workspace,expectedSha=active.sha,dirty=active.dirty;
 const separate=mode==='separate';
 const targetBranch=checked.ref?.startsWith('refs/remotes/origin/')?checked.ref.slice('refs/remotes/origin/'.length):'';
 const switching=!separate&&!matchingUpstream(active,checked)&&!!targetBranch&&targetBranch!=='HEAD';
 if(sourceFolder(active)!==active.workspace){hint('Это временная копия. Вернитесь к исходному проекту.');return;}
 if(!separate&&!matchingUpstream(active,checked)&&!switching){hint('Текущая ветка сохранена. Для тега или иной ревизии явно откройте отдельную копию.');return;}
 if(switching&&dirty){hint('Для смены ветки сохраните локальные изменения. Исходная папка не изменена.');return;}
 updating=true;lock(true);
 try{
  const target=await invoke('resolve_project_revision',{workspace,target:checked.sha});
  if(target!==checked.sha)throw Error('Целевая ревизия изменилась. Проверьте новые ревизии ещё раз.');
  if(target===expectedSha&&!switching){await refreshProfiles(selectedProfile);log('Git update: already at '+target);hint('Уже установлена актуальная версия '+target.slice(0,12)+'.');return;}
  if(dirty&&!separate){
   const matches=await invoke('check_staged_update',{workspace,expectedSha,target,targetRef:checked.ref});
   if(!matches){
    $('localChanges').open=true;
    const message='Папка не изменена: локальные изменения не совпадают с целевой ревизией. Сохраните их в Git и проверьте ревизии снова либо явно откройте отдельную копию.';
    hint(message);log(message+' '+workspace+' · '+(active.changedPaths||[]).join('; '));return;
   }
   log('Git: добавленные локальные файлы уже совпадают с целевой ревизией; доступно безопасное обновление на месте.');
  }
  const action=separate?'Временно открыть отдельную чистую рабочую копию в Builder':switching?'Переключить ветку '+active.branch+' → '+targetBranch+' в текущей папке':'Обновить текущую папку и ветку (только fast-forward)';
  const preservation=separate?'Исходная папка '+displayPath(workspace)+' останется без изменений. При перезапуске откроется исходный проект.':switching?'Путь '+displayPath(workspace)+' останется прежним. Исходная ветка и её коммиты сохраняются. Целевая ветка обновляется только fast-forward.':'Папка и ветка останутся прежними.'+(dirty?' Добавленные файлы уже совпадают с целевой ревизией и будут приняты Git без потери содержимого.':'');
  const compatible=availableProfiles.some(p=>p.sourceSha?.toLowerCase()===target.toLowerCase());
  if(!window.confirm(action+' с '+expectedSha.slice(0,12)+' на '+target+formatRevisionVersion(checked.version)+'? '+preservation+(compatible?'':' Для этой ревизии пока нет профиля сборки; исходники можно обновить, но сборка будет заблокирована.')))return;
  const preferred=selectedProfile;
  const updated=await invoke('update_project',{workspace,expectedSha,expectedDirty:dirty,allowWorktree:separate,switchBranch:switching,target,targetRef:checked.ref,confirmed:true});
  if(updated.sha!==target||updated.dirty||updated.origin!==active.origin)throw Error('Обновлённая копия не соответствует подтверждённому проекту и SHA.');
  if(!separate){requireWorkspace(updated,workspace);if(updated.branch!==(switching?targetBranch:active.branch))throw Error('Обновление изменило ветку не по подтверждённому выбору.');}
  else if(sameWorkspace(updated.workspace,workspace))throw Error('Отдельная копия совпала с исходной папкой.');
  profiles=await invoke('list_projects');await showUpdatedWorkspace(updated,preferred);
  log('Git update: '+expectedSha+' -> '+updated.sha+' · '+updated.workspace);
  const copied=!sameWorkspace(updated.workspace,workspace);
  hint((copied?'Создана отдельная рабочая копия '+displayPath(updated.workspace)+'. Исходная папка сохранена.':'Версия обновлена: '+expectedSha.slice(0,12)+' → '+updated.sha.slice(0,12)+'.')+(compatibleProfile()?' Профиль совместим.':' Нет профиля для этого SHA; сборка не будет переключать исходники.'));
 }catch(e){await refreshGitSnapshot();hint('Обновление не выполнено: '+String(e));log(String(e));}finally{updating=false;lock(false);}
}
$('openCopy').onclick=()=>updateVersion('separate');
$('returnSource').onclick=()=>active&&loadProject(sourceFolder(active));
$('updateProject').onclick=()=>updateVersion();
$('quickUpdate').onclick=()=>updateVersion();

$('overviewInspect').onclick=()=>active&&loadProject(active.workspace).then(()=>navigate('overview'));
$('overviewBuildOnly').onclick=()=>buildWithUpdate(false);
$('overviewStop').onclick=stopBuild;$('overviewLogs').onclick=()=>setFullLog($('details').hidden);
$('buildProfileSelect').onchange=e=>{if(busy||building||updating||appUpdating||devActive()||!active)return;profileRequest++;selectedProfile=e.target.value;outputInfo=null;outputRequest++;rememberSelection();profileError='';const p=availableProfiles.find(p=>p.id===selectedProfile);if(p&&!p.compatible)profileError='Профиль привязан к другой ревизии проекта.';refreshOutput();render();};
async function removeListedProject(workspace){if(busy||building||updating||appUpdating||appRunning)return;const dialog=$('removeDialog');$('removeName').textContent=name(workspace);dialog.returnValue='cancel';const accepted=await new Promise(resolve=>{dialog.addEventListener('close',()=>resolve(dialog.returnValue==='accept'),{once:true});dialog.showModal();});if(!accepted||busy||building||updating||appUpdating||appRunning)return;lock(true);try{profiles=await invoke('remove_project',{workspace});folderStates.delete(workspace);log('Удалён из списка: '+workspace);if(sameWorkspace(active?.workspace,workspace)){remember('dbm.lastWorkspace.v1','@none');active=null;remoteTarget=null;remoteWorkspace='';outputInfo=null;availableProfiles=[];selectedProfile='';profileError='';$('workspace').value='';lastResult='Ожидание';for(const id of ['title','branch','sha','origin'])$(id).textContent='—';status('Не выбран');}closeRepoPicker();render();}catch(e){log(String(e));}finally{lock(false);}}
async function cleanupServiceProjects(){
 if(busy||building||updating||appUpdating||appRunning)return;
 if(!window.confirm('Очистить список от старых служебных записей? Исходные проекты будут сохранены. Ни одна папка, файл, кэш или Git worktree не будет удалён.'))return;
 lock(true);try{profiles=await invoke('cleanup_service_projects',{confirmed:true});log('Служебные записи очищены; каталоги и кэши сохранены.');closeRepoPicker();}catch(e){hint(String(e));}finally{lock(false);}
}
function closeRepoPicker(){$('repoOptions').hidden=true;$('repoTrigger').setAttribute?.('aria-expanded','false');}
function renderRepoPicker(){const list=$('repoOptions'),trigger=$('repoTrigger');trigger.textContent=(active?projectName(active):'Выберите проект')+' ▾';trigger.disabled=busy||building||updating||appUpdating||appRunning||devActive();if(trigger.disabled)closeRepoPicker();const self=$('builderProject');self.disabled=trigger.disabled;self.setAttribute('aria-pressed',String(isBuilderOrigin(active?.origin)));list.replaceChildren();for(const p of profiles){const row=document.createElement('div');row.className='repo-row';const choose=document.createElement('button');choose.className='secondary repo-select';choose.textContent=pickerName(p);choose.dataset.tooltip=p.workspace;choose.onclick=()=>{closeRepoPicker();loadProject(p.workspace);};const remove=document.createElement('button');remove.className='repo-delete';remove.textContent='';remove.className+=' trash-icon';remove.dataset.tooltip='Удалить из списка (файлы останутся)';remove.setAttribute?.('aria-label','Удалить '+pickerName(p)+' из списка');remove.onclick=()=>removeListedProject(p.workspace);row.append(choose,remove);list.append(row);}const add=document.createElement('button');add.className='secondary';add.textContent='＋ Новый проект';add.onclick=()=>{closeRepoPicker();browse();};list.append(add);const cleanup=document.createElement('button');cleanup.className='secondary';cleanup.textContent='Очистить служебные записи';cleanup.onclick=cleanupServiceProjects;list.append(cleanup);}
$('builderProject').onclick=selectBuilder;
$('repoTrigger').onclick=()=>{const panel=$('repoOptions');panel.hidden=!panel.hidden;$('repoTrigger').setAttribute?.('aria-expanded',String(!panel.hidden));if(!panel.hidden){const box=$('repoTrigger').getBoundingClientRect();panel.style.left=box.left+'px';panel.style.top=box.bottom+4+'px';}};

$('runBuild').onclick=()=>buildWithUpdate(true);$('showLogs').onclick=()=>navigate('journal');
$('openResult').onclick=async()=>{if(!active)return;try{const path=await invoke('output_location',{workspace:active.workspace,profileId:selectedProfile});await invoke('open_output',{path});}catch(e){log(String(e));navigate('journal');}};
$('copy').onclick=async()=>{try{await navigator.clipboard.writeText(journalEntries.map(entry=>entry.line).join('\n'));}catch(e){log('Ошибка копирования: '+e);}};
$('clear').onclick=()=>{journalEntries.length=0;renderJournalEntries();};
$('browseOutput').onclick=chooseOutput;$('saveSettings').onclick=saveSettings;
$('theme').onchange=()=>{settings.theme=$('theme').value;applyTheme();};
async function restoreBootProject(persistedState){
 if(!building){
   const persistedWorkspace=persistedState?.activeWorkspace;
   const last=typeof persistedWorkspace==='string'?(persistedWorkspace||'@none'):remembered('dbm.lastWorkspace.v1');
   const restored=last==='@none'?null:last?profiles.find(p=>sameWorkspace(p.workspace,last)):profiles[0];
   // Restore by read-only inspection, not by a user action blocked in Live DEV.
   const workspace=restored?.workspace||(persistedWorkspace&&last!=='@none'?persistedWorkspace:'');
   if(workspace){
    try{
     const project=await invoke('inspect_project',{workspace});
     requireWorkspace(project,workspace);
     await show(project,persistedState?.selectedProfile||remembered(profileKey(project)));
    }catch(error){hint('Последний выбранный проект недоступен. Выберите исходную папку явно.');log('Восстановление проекта: '+String(error));}
   }
   else if(last&&last!=='@none')hint('Последний выбранный проект недоступен. Выберите исходную папку явно.');
  }
}
async function init(){
 lock(true);
 try{
  const restoring=devClock();
  const hot=readPersistedDevUiState();
  const disk=await invoke('dev_restore',{hot:!!hot}).catch(error=>{log('Снимок DEV недоступен · '+String(error));return null;});
  devArchiveEnabled=!!disk;
  const persistedState=hot||disk?.ui;
  if(devArchiveEnabled&&window.__TAURI__.event?.listen){
   await window.__TAURI__.event.listen('dev-checkpoint',({payload})=>void saveDevCheckpoint(payload).catch(e=>log('Ошибка сохранения DEV · '+String(e))));
  }
  const loaded=await Promise.allSettled([invoke('list_projects'),invoke('load_settings'),invoke('runtime_info'),invoke('build_state'),invoke('app_version')]);
  if(loaded[0].status==='fulfilled')profiles=loaded[0].value;else log('Проекты: '+loaded[0].reason);
  if(loaded[1].status==='fulfilled')settings=loaded[1].value;else log('Настройки: '+loaded[1].reason);
  if(loaded[2].status==='fulfilled')$('runtime').textContent='Portable · '+loaded[2].value;
  if(loaded[3].status==='fulfilled')building=loaded[3].value;
  if(loaded[4].status==='fulfilled')$('footerVersion').textContent='v'+loaded[4].value;try{const seconds=await invoke('app_build_timestamp');if(seconds)$('footerVersion').textContent+=' · '+formatCommitDate(Number(seconds)*1000);}catch{}
  $('theme').value=settings.theme;$('output').value=settings.outputDirectory;$('closeOnSuccess').checked=settings.closeOnSuccess;$('nativeJobs').value=String(settings.nativeJobs||0);$('productionBuild').checked=!!settings.productionBuild;$('previewUpdates').checked=!!settings.previewUpdates;
  applyTheme();if(typeof window.innerWidth==='number'&&!settings.nativeJobs)await persistSettings({nativeJobs:2});syncInlineControls();await refreshFolders();
  const listen=window.__TAURI__.event?.listen;
  if(listen)await listen('builder-event',async({payload:e})=>{
   log(e.message);
    if(measurement&&building){
     const ms=e.message.match(/^Performance: complete profile (\d+) ms$/);
     if(ms&&e.kind==='timing')measurement.profileMs=Number(ms[1]);
     if(e.kind==='ninja')measurement.ninja.push(e.message);
     if(e.kind==='step'&&measurement.firstStepMs==null)measurement.firstStepMs=Date.now()-measurement.click;
     if(e.kind==='info'&&e.message.startsWith('Запущен ')&&measurement.watchWindow)void observeWindow(measurement);
    }
    if(e.kind==='cached')buildCacheEvidence.cached++;
    if(e.kind==='skipped')buildCacheEvidence.skipped++;
   if(e.kind==='step'){lastStep=e.step;const count=availableProfiles.find(p=>p.id===selectedProfile)?.steps||1;$('stepLabel').textContent=e.step+' / '+count;$('buildCurrentOperation').textContent=e.message;const percent=Math.min(95,5+Math.floor((e.step-1)*90/count));$('overviewProgress').style.width=percent+'%';}
    if(e.kind==='timing'&&!e.message.startsWith('Performance:'))stepTimings.push({step:e.step,message:e.message});
     if(e.kind==='heartbeat'){$('buildCurrentOperation').textContent=e.message;}
    if(e.kind==='info'&&e.step===0&&building){$('buildCurrentOperation').textContent=e.message;}
   if(e.kind==='done'||e.kind==='error'){building=false;buildFinishedAt=Date.now();stopRequested=false;lastResult=e.kind==='done'?'Готово':'Ошибка';refreshBuildClock();if(e.kind==='error'){outputInfo=null;outputRequest++;outputError='Последняя сборка завершилась ошибкой';await reconcileBuildError();}else refreshOutput();$('buildSummary').textContent=e.kind==='done'?'Успешно':'Ошибка';$('buildCurrentOperation').textContent=e.kind==='done'?'Сборка и запуск завершены.':e.message;if(e.kind==='done')$('overviewProgress').style.width='100%';navigate('build');recordBuildOutcome(lastResult);render();void refreshPersistedBuildHistory();}
  });
  render();navigate('overview');await restoreBootProject(persistedState);
  // Restore scroll positions and drafts only after project rendering has finished.
  if(persistedState){
   restoreDevUiState(persistedState);
   if(persistedState.performanceOpen&&$('devPerformance'))$('devPerformance').open=true;
   if(typeof persistedState.outputDraft==='string')$('output').value=persistedState.outputDraft;
   if(typeof persistedState.nativeJobsDraft==='string')$('nativeJobs').value=persistedState.nativeJobsDraft;
   clearPersistedDevUiState();
  }
  if(disk&&!hot){
   const stage={restored:'ui.restore',backup:'ui.backup',empty:'ui.empty',invalid:'ui.invalid'}[disk.status];
   if(stage)devRestoreMetric={stage,ms:devClock()-restoring};
   if(disk.status==='backup'||disk.status==='invalid')log(disk.status==='backup'?'DEV восстановлен из резервной копии':'Снимок DEV повреждён, применены исходные настройки');
  }
  if(hot){
   const timing=devStorageGet('dbm.dev.bundle-start');
   devStorageSet('dbm.dev.bundle-start',null);
   try{const item=JSON.parse(timing);if(item?.sha&&item.sha===window.__DBM_DEV_RUNTIME_SHA__)devRestoreMetric={stage:'ui.bundle',sha:item.sha,ms:Date.now()-item.at};}catch{}
  }
  if(loaded[0].status==='fulfilled'&&loaded[1].status==='fulfilled'&&loaded[4].status==='fulfilled')await invoke('update_boot_ready');
 }catch(e){log(String(e));}finally{devBooted=true;lock(false);if(typeof window.innerWidth==='number')refreshReleaseChannels();}
}
function displayPath(p){const bs=String.fromCharCode(92),prefix=bs+bs+'?'+bs;return p?.startsWith(prefix+'UNC'+bs)?bs+bs+p.slice(8):p?.startsWith(prefix)?p.slice(4):p||'—';}
function setMark(el,valid){el.hidden=valid===undefined;el.textContent=valid?'✓':'×';el.classList.toggle('missing',valid===false);el.dataset.tooltip=valid?'Папка существует':'Папка недоступна';}
async function refreshFolders(){for(const p of profiles){try{folderStates.set(p.workspace,await invoke('folder_exists',{workspace:p.workspace}));}catch{folderStates.delete(p.workspace);}}render();}
function syncProfileSelectors(){
 const el=$('buildProfileSelect'),value=selectedProfile;
 const label=p=>p.name+(p.compatible?'':p.resolutionError?' · SHA не разрешён':' · SHA не совпадает');
 if(el.options.length!==availableProfiles.length+1||[...el.options].slice(1).some((o,i)=>o.value!==availableProfiles[i].id||o.textContent!==label(availableProfiles[i]))){
  el.replaceChildren();el.add(new Option('Выберите профиль',''));
  for(const p of availableProfiles){const option=new Option(label(p),p.id);option.disabled=!p.compatible;option.title=p.sourceSha||p.resolutionError||'';el.add(option);}
 }
 el.value=value;el.disabled=!active||busy||building||devActive();
}
async function refreshProfiles(preferredProfile=''){
 const snapshot=active,workspace=active?.workspace,request=++profileRequest;if(!workspace)return;outputInfo=null;outputRequest++;outputError='Проверяется профиль текущей ревизии';
 try{
  const all=await invoke('list_build_profiles',{workspace});if(active!==snapshot||request!==profileRequest)return;
  availableProfiles=all;selectedProfile=all.find(p=>p.compatible&&p.id===preferredProfile)?.id||all.find(p=>p.compatible&&!p.id.startsWith('drmllmstudio-history')&&p.id!=='drmllmstudio-historical')?.id||'';
  const resolutionIssue=all.find(p=>p.resolutionError);
  profileError=selectedProfile?'':resolutionIssue?.resolutionError||(all.length?('Нет профиля для локального SHA '+active.sha.slice(0,12)+'. Исторические профили не меняют исходники. '+(isStudioOrigin(active.origin)?'Нажмите «Проверить новые ревизии» для получения проверенного профиля Studio.':'Для Live DEV используйте кнопку DEV.')):'Профили не найдены рядом с EXE.');
 }catch(e){if(active===snapshot&&request===profileRequest){availableProfiles=[];selectedProfile='';profileError=String(e);log('Профили: '+profileError);}else return;}
 render();
 if(selectedProfile){hint('Профиль совместим с SHA '+active.sha.slice(0,12)+'.');await refreshOutput();}
 else if(profileError)hint(profileError);
}
function updateFooter(){ $('displayPath').textContent=displayPath(active?.workspace);setMark($('folderStatus'),active?folderStates.get(active.workspace):undefined);$('footerState').textContent=building?'Сборка':lastResult;$('footerProject').textContent='Проект: '+(active?projectName(active):'—');$('footerTasks').textContent=building?'1 задача':'0 задач';$('footerMode').textContent='Режим: '+(outputInfo?.mode||'—');$('footerSize').textContent='Размер: '+(outputInfo?.bytes!=null?(outputInfo.bytes/1048576).toFixed(2)+' МиБ':'—');$('launchOnly').disabled=!launchReady()||building||busy||updating||appUpdating||appRunning;$('buildOnly').disabled=!active||!selectedProfile||!!profileError||building||busy||devActive();$('projectBuild').disabled=!active||!selectedProfile||!!profileError||building||busy||devActive();renderBuildActions();}
$('projectSearch').oninput=render;$('importProject').onclick=browse;$('changeFolder').onclick=browse;$('openFolder').onclick=()=>active&&invoke('open_output',{path:active.workspace}).catch(e=>log(String(e)));$('buildOnly').onclick=()=>buildWithUpdate(false);
async function refreshOutput(){const snapshot=active,workspace=active?.workspace,profileId=selectedProfile,request=++outputRequest;outputInfo=null;outputError='Нет подтверждённой сборки текущего SHA';if(!workspace||!compatibleProfile()||snapshot.dirty){render();return;}const current=()=>active===snapshot&&selectedProfile===profileId&&request===outputRequest;try{const info=await invoke('output_info',{workspace,profileId});if(current()){outputInfo=info;outputError='';}}catch(e){if(current()){outputInfo=null;outputError=String(e);}}render();}
function launchReady(){return !devActive()&&!!compatibleProfile()&&!profileError&&!gitStatusError&&!active?.dirty&&outputInfo?.bytes!=null;}
$('launchOnly').onclick=async()=>{if(!launchReady()||busy||building||updating||appUpdating||appRunning)return;lock(true);try{if(!await refreshGitSnapshot()||!launchReady()){hint('Запуск недоступен: проверьте ревизию и соберите текущий SHA.');return;}await invoke('launch_existing',{workspace:active.workspace,profileId:selectedProfile,expectedSha:active.sha});appRunning=true;log('Приложение запущено');lastResult='Запущено';}catch(e){outputInfo=null;outputRequest++;outputError=String(e);log(String(e));hint('Запуск не выполнен: '+outputError);lastResult='Ошибка запуска';navigate('journal');}finally{lock(false);}};

async function persistSettings(patch){const next={...settings,...patch};settings=next;applyTheme();syncInlineControls();settingsWrite=settingsWrite.catch(()=>{}).then(async()=>{try{await invoke('save_settings',{settings:next});}catch(e){log('Настройки не сохранены: '+String(e));}});return settingsWrite;}
function syncInlineControls(){const locked=busy||building||updating||appUpdating||devActive();for(const prefix of ['top','local']){const jobs=$(prefix+'Jobs'),production=$(prefix+'Production'),launch=$(prefix+'Launch'),build=$(prefix+'Build');jobs.value=String(settings.nativeJobs||2);production.classList.toggle('selected',!!settings.productionBuild);production.setAttribute?.('aria-pressed',String(!!settings.productionBuild));jobs.disabled=production.disabled=locked;launch.disabled=locked||appRunning||!launchReady();build.disabled=locked||appRunning||!compatibleProfile()||!!profileError||!!gitStatusError;launch.dataset.tooltip=launch.disabled?(profileError||gitStatusError||(active?.dirty?'Есть локальные изменения':outputError)||'Действие недоступно во время операции'):'Запустить проверенный EXE текущего SHA без сборки';build.dataset.tooltip=build.disabled?(profileError||gitStatusError||'Действие недоступно во время операции'):'Собрать и запустить текущий SHA';}const stop=$('topStop');stop.hidden=!building&&!appRunning;stop.disabled=stopRequested;$('localOnly').disabled=locked||appRunning||!compatibleProfile()||!!profileError||!!gitStatusError;$('localOnly').dataset.tooltip=$('localOnly').disabled?(profileError||gitStatusError||'Действие недоступно во время операции'):'Собрать текущий SHA без запуска';$('channelChoice').value=settings.previewUpdates?'preview':'stable';$('channelChoice').disabled=appUpdating;}
for(const prefix of ['top','local']){$(prefix+'Jobs').onchange=e=>persistSettings({nativeJobs:Number(e.target.value)});$(prefix+'Production').onclick=()=>persistSettings({productionBuild:!settings.productionBuild});$(prefix+'Launch').onclick=()=>$('launchOnly').onclick();$(prefix+'Build').onclick=async()=>{await settingsWrite;buildWithUpdate(true);};}
$('topStop').onclick=stopBuild;
$('localOnly').onclick=async()=>{await settingsWrite;buildWithUpdate(false);};
$('channelChoice').onchange=async e=>{await persistSettings({previewUpdates:e.target.value==='preview'});refreshReleaseChannels();};
$('updatesToggle').onclick=()=>{const panel=$('releaseControlCenter');panel.hidden=!panel.hidden;$('updatesToggle').setAttribute?.('aria-expanded',String(!panel.hidden));if(!panel.hidden)refreshReleaseChannels();};
$('updatesClose').onclick=()=>{$('releaseControlCenter').hidden=true;$('updatesToggle').setAttribute?.('aria-expanded','false');};
setInterval(()=>{if(!building&&!busy&&!updating&&!appUpdating)refreshReleaseChannels();},300000);
setInterval(async()=>{if(building||busy||updating||appUpdating)return;const request=++runningRequest;try{const running=await invoke('launched_app_running');if(request===runningRequest&&!building&&!busy&&!updating&&!appUpdating&&appRunning!==running){appRunning=running;render();}}catch{}},1000);
function hideTooltip(){$('customTooltip').hidden=true;}
function showTooltip(target){const text=target?.dataset?.tooltip||target?.getAttribute?.('aria-label')||target?.textContent?.trim();if(!text)return;const el=$('customTooltip');el.textContent=text;el.hidden=false;const rect=target.getBoundingClientRect(),width=el.offsetWidth,height=el.offsetHeight;el.style.left=Math.max(5,Math.min(rect.left,window.innerWidth-width-5))+'px';el.style.top=(rect.bottom+height+8<window.innerHeight?rect.bottom+6:Math.max(4,rect.top-height-6))+'px';}
document.addEventListener('pointerover',e=>{const target=e.target.closest?.('[data-tooltip],button,select');if(target)showTooltip(target);});
document.addEventListener('pointerout',e=>{const target=e.target.closest?.('[data-tooltip],button,select');if(target&&!target.contains(e.relatedTarget))hideTooltip();});
document.addEventListener('focusin',e=>{const target=e.target.closest?.('[data-tooltip],button,select');if(target)showTooltip(target);});
document.addEventListener('focusout',hideTooltip);
document.addEventListener('click',e=>{hideTooltip();if(!e.target.closest?.('.repository-picker,#repoOptions,#removeDialog'))closeRepoPicker();if(!e.target.closest?.('#releaseControlCenter,#updatesToggle'))$('updatesClose').onclick();});
document.addEventListener('keydown',e=>{if(e.key==='Escape'){hideTooltip();closeRepoPicker();$('updatesClose').onclick();}});
/* CI-only desktop automation: use the actual UI handlers and rendered event log.
 * Activated by Rust only when CI=true and a local Git fixture is supplied. */
window.__DBM_CI_AUTORUN=async({workspace,requestedProfile})=>{
 const versionCase=window.__DBM_CI_VERSION_CASE===true;
 const matchingStagedCase=window.__DBM_CI_MATCHING_STAGED_CASE===true;
 const proof={pass:false,scenario:versionCase?'native-version-manager-git-update-build':'native-webview-git-profile-build-launch-events',workspace};
 const until=async(predicate,label,timeout=90000)=>{
  const deadline=Date.now()+timeout;
  while(Date.now()<deadline){
   if(predicate())return;
   await new Promise(resolve=>setTimeout(resolve,150));
  }
  throw new Error('GUI timeout: '+label);
 };
 try{
  await until(()=>!busy,'initial app readiness',20000);
  if(window.__DBM_CI_PROFILE_READY_CASE){
    proof.scenario='studio-release-profile-ready';
    if(window.__DBM_CI_PROFILE_READY_CASE==='initial'){
      $('workspace').value=workspace;$('save').click();
    }
    await until(()=>!busy&&sameWorkspace(active?.workspace,workspace)&&availableProfiles.length>0,'Studio profile inspection',60000);
    const profile=compatibleProfile();
    proof.sha=active.sha;proof.branch=active.branch;proof.workspace=active.workspace;proof.profile=selectedProfile;proof.version=active.version;proof.dirty=active.dirty;
    proof.buildEnabled=!$('topBuild').disabled&&!$('localBuild').disabled&&!$('localOnly').disabled;
    proof.launchBlocked=$('topLaunch').disabled&&$('localLaunch').disabled;
    proof.pass=active.sha==='a65e58277d190c470e196ac12db78b3e630fcf2b'&&active.branch==='main'&&active.version==='0.1.42'&&!active.dirty&&
      profile?.id==='drmllmstudio-release-'+active.sha&&proof.buildEnabled&&proof.launchBlocked;
    if(!proof.pass)throw Error('Studio release profile not ready: '+profileError);
    await invoke('ci_gui_evidence',{evidence:JSON.stringify(proof,null,2)});return;
  }
  if(window.__DBM_CI_RESTART_CHECK===true){
    proof.scenario='workspace-lock-restart';
    if(!sameWorkspace(active?.workspace,workspace)||active.branch!=='main'||!active.dirty||profiles.length!==2||profiles.some(p=>sourceFolder(p)!==p.workspace||/[\\/]worktrees[\\/]/i.test(p.workspace)))throw Error('Restart did not recover the primary workspace');
    proof.workspace=active.workspace;proof.sha=active.sha;proof.branch=active.branch;proof.profile=selectedProfile;proof.historyBefore=revisionHistory(active).length;
    if(!proof.historyBefore||!$('updateProject').disabled)throw Error('Restart history or checked-target isolation failed');
    $('sourceSync').click();
    await until(()=>!busy&&remoteWorkspace===active?.workspace&&!!remoteTarget,'restart remote check',70000);
    $('updateProject').click();
    await until(()=>!busy&&!updating&&$('localChanges').open,'restart dirty guard',20000);
    proof.pass=sameWorkspace(active.workspace,workspace)&&active.sha===proof.sha&&active.branch==='main'&&active.dirty&&selectedProfile===proof.profile&&revisionHistory(active).length>=proof.historyBefore;
    if(!proof.pass)throw Error('Workspace changed after restart');
    await invoke('ci_gui_evidence',{evidence:JSON.stringify(proof,null,2)});return;
  }
  if(versionCase){
    const original=await invoke('inspect_project',{workspace});
    if(original.dirty&&!matchingStagedCase){
      const recovered=await invoke('list_projects');
      if(recovered.length!==2||!recovered.some(p=>sameWorkspace(p.workspace,workspace))||recovered.some(p=>/[\\/]worktrees[\\/]/i.test(p.workspace)))throw Error('Legacy project recovery failed');
      proof.recoveredProjects=recovered.map(p=>p.workspace);
    }
  }
  $('workspace').value=workspace;
  $('save').click(); // Real Save-project UI handler, no direct project-state injection.
  if(versionCase){
    navigate('projects');
    await until(()=>!busy&&active?.workspace&&availableProfiles.length>0,'version manager initial profile');
    proof.before={sha:active.sha,branch:active.branch,dirty:active.dirty};proof.beforeWorkspace=active.workspace;
    proof.initialMismatch=!selectedProfile&&!!profileError;
    proof.initialCards=[...$('versionCards').querySelectorAll('.version-card strong')].map(e=>e.textContent);
    proof.technicalRefsExpanded=$('advancedVersions').open;
    const before=active.sha;
    proof.updateRequiresCheck=$('updateProject').disabled;
    $('sourceSync').click(); // Actual visible source check button; local fixture origin only.
    await until(()=>!busy&&remoteWorkspace===active?.workspace&&!!remoteTarget,'checked remote revision',70000);
    proof.checkedReadOnly=active.sha===before&&active.workspace===proof.beforeWorkspace&&active.dirty===proof.before.dirty;
    const requestedTarget=profileTarget(availableProfiles[0]);
    const target=await invoke('resolve_project_revision',{workspace:active.workspace,target:requestedTarget});
    proof.remote={ref:remoteTarget.ref,sha:remoteTarget.sha,date:remoteTarget.date,status:'Локальный Git origin: внешний GitHub API не используется'};
    proof.resolvedTarget=target;
    const cards=[...$('versionCards').querySelectorAll('.version-card')];
    proof.checkedTargetShown=cards.length===2&&cards[0].textContent.includes(target.slice(0,12))&&cards[1].textContent.includes(before.slice(0,12))&&!!remoteTarget.date&&!!active.commitDate;
    if(!proof.initialMismatch||active.sha===target||remoteTarget.sha!==target||!proof.checkedReadOnly||!proof.checkedTargetShown||!proof.updateRequiresCheck)throw new Error('Remote/local comparison or read-only source check failed');
    let staleShaRejected=false;
    try{await invoke('update_project',{workspace,expectedSha:'0'.repeat(40),target,confirmed:true});}catch(e){staleShaRejected=String(e).includes('SHA устарел');}
    proof.staleShaRejected=staleShaRejected;
    if(!staleShaRejected)throw new Error('Stale expected SHA was not rejected');
    const previousConfirm=window.confirm;
    let confirms=0,cancelConfirmations=0;
    try{
      navigate('overview');
      proof.oneClickEnabled=!$('updateProject').disabled;
      proof.oneClickLabel=$('updateProject').textContent;
      if(!proof.oneClickEnabled||proof.oneClickLabel!=='Обновить рабочую копию')throw new Error('Dashboard working-copy update button unavailable');
      const updateButton=active.dirty&&!matchingStagedCase?$('openCopy'):$('updateProject');
      if(active.dirty&&!matchingStagedCase){
       $('updateProject').click();
       await until(()=>!busy&&!updating&&$('localChanges').open,'dirty in-place guard',70000);
       if(active.workspace!==workspace||active.sha!==before||updateButton.hidden||updateButton.disabled)throw Error('Dirty source guard failed');
      }
      window.confirm=()=>{cancelConfirmations++;return false;};
      updateButton.click();
      await until(()=>cancelConfirmations===1&&!busy&&!updating&&active?.sha===before,'cancelled update completion',70000);
      proof.cancelledWithoutChanges=active.sha===before&&active.workspace===workspace&&!selectedProfile;
      window.confirm=()=>{confirms++;return true;};
      updateButton.click();
      await until(()=>!busy&&!updating&&active?.sha===target&&selectedProfile,'confirmed Git revision change',70000);
      const settledSha=active.sha,settledWorkspace=active.workspace;
      // Dirty updates switch to a new worktree; check its remote again through the visible UI.
      $('sourceSync').click();
      await until(()=>!busy&&remoteWorkspace===settledWorkspace&&remoteTarget?.sha===settledSha&&selectedProfile,'recheck updated working copy',70000);
      proof.noOpDisabled=$('updateProject').disabled;
      $('updateProject').click();
      await new Promise(resolve=>setTimeout(resolve,250));
      proof.noOpWithoutConfirmation=proof.noOpDisabled&&confirms===1&&!busy&&!updating&&active?.sha===settledSha&&active?.workspace===settledWorkspace;
    }finally{window.confirm=previousConfirm;}
    proof.confirmations=confirms;proof.cancelConfirmations=cancelConfirmations;
    proof.after={sha:active.sha,branch:active.branch,dirty:active.dirty};
    proof.buildWorkspace=displayPath(active.workspace);
    if(proof.before.dirty&&!matchingStagedCase){const original=await invoke('inspect_project',{workspace});proof.originalAfter={sha:original.sha,branch:original.branch,dirty:original.dirty};if(original.sha!==before||original.branch!==proof.before.branch||!original.dirty||active.workspace===original.workspace)throw new Error('Original dirty workspace not preserved');}
    if(matchingStagedCase){
      proof.matchingStagedAccepted=proof.before.dirty&&!active.dirty&&sameWorkspace(active.workspace,workspace)&&active.branch==='main'&&active.sha===target;
      if(!proof.matchingStagedAccepted)throw Error('Matching staged addition did not update original main');
    }
    proof.profileAfter=selectedProfile;
    proof.postUpdateCompatible=availableProfiles.some(v=>v.compatible&&v.sourceSha===target);
    proof.cardsAfter=[...$('versionCards').querySelectorAll('.version-card strong')].map(e=>e.textContent);
    if(confirms!==1||cancelConfirmations!==1||!proof.cancelledWithoutChanges||!proof.staleShaRejected||before===active.sha||!proof.postUpdateCompatible)throw new Error('Revision switch, cancellation, stale SHA rejection or profile unblocking failed');
    navigate('overview');
  }
  await until(()=>!busy&&active?.workspace&&selectedProfile,'Git connection and pinned profile');
  if(requestedProfile){const select=$('buildProfileSelect');select.value=requestedProfile;select.dispatchEvent(new Event('change'));if(selectedProfile!==requestedProfile)throw Error('Requested profile was not selected');}
  const bar=document.querySelector('.topbar').getBoundingClientRect(),brand=document.querySelector('.topbar .brand').getBoundingClientRect();
  proof.headerGeometry={barHeight:bar.height,brandOffset:brand.left-bar.left,selectors:['repoTrigger','buildProfileSelect'].map(id=>{const b=$(id).getBoundingClientRect();return {id:id==='repoTrigger'?'headerProject':id,height:b.height,inside:b.top>=bar.top&&b.bottom<=bar.bottom&&b.left>=bar.left&&b.right<=bar.right};})};
  if(proof.headerGeometry.brandOffset>12||proof.headerGeometry.selectors.some(x=>!x.inside||x.height>24||x.height<=0))throw new Error('Compact header geometry failed');
  const choice=availableProfiles.find(p=>p.id===selectedProfile);
  if(!choice?.compatible)throw new Error('Pinned build profile was not selected');
  proof.project={name:projectName(active),workspace:active.workspace,branch:active.branch,sha:active.sha,origin:active.origin,dirty:active.dirty};
  proof.profile={id:selectedProfile,sha:choice.sourceSha,steps:choice.steps,compatible:choice.compatible};
  proof.projectCount=$('projectCount').textContent;
  const modularCase=['drmllmstudio-modular-745','drmllmstudio-modular-local'].includes(choice.id);
  const previousConfirm=window.confirm;
  try{
   // A selected compatible profile is explicit local build intent. No remote freshness dialog.
   window.confirm=()=>{throw new Error('Unexpected confirmation during compatible local build');};
   const pair=window.__DBM_CI_WARM_PAIR===true;
   proof.measurements=[];
   for(let round=0;round<(pair?2:1);round++){
   const previous=measurement;
   $('topBuild').click();
   await until(()=>measurement!==previous||lastResult==='Ошибка запуска','start new measurement');
   await until(()=>building||['Готово','Ошибка','Ошибка запуска'].includes(lastResult),'GUI build start');
   await until(()=>lastResult==='Готово'||lastResult==='Ошибка'||lastResult==='Ошибка запуска','build terminal event',3500000);
   if(!pair&&lastResult==='Готово'&&choice.id==='drmllmstudio-dev-'+proof.project.sha&&
      buildCacheEvidence.cached===14&&buildCacheEvidence.skipped===1){
    await until(()=>measurement.windowMs!=null,'visible cached Studio window',32000);
   }
   if(pair&&lastResult==='Готово'){
    await until(()=>measurement.windowMs!=null,'visible Studio window',32000);
    if(measurement.profileMs==null||buildCacheEvidence.cached+buildCacheEvidence.skipped!==choice.steps)throw Error('Missing warm proof');
    if(round===0){
     await invoke('stop_launched_app');appRunning=false;render();
    }
   }
   proof.measurements.push({...measurement,...buildCacheEvidence});
   if(lastResult!=='Готово')break;
   }
  }finally{window.confirm=previousConfirm;}
  const eventLog=$('details').textContent;
  proof.status=lastResult;proof.progress=$('overviewProgress').style.width;
  proof.liveLog=!!$('buildLiveLog').textContent.trim()&&$('buildLiveLog').textContent.includes('Результат:');
  proof.buildScreen=!$('view-overview').hidden&&!!$('buildLiveLog').offsetParent;
  proof.elapsedVisible=$('buildElapsed').textContent.includes('сек');
  proof.elapsedMs=buildFinishedAt-buildStartedAt;proof.stepTimings=stepTimings.slice();
  proof.events=eventLog.split('\n').slice(-80);
  proof.overviewEvents=$('overviewEvents').textContent;
  proof.profileShown=$('profileSummary').textContent;
  proof.projectShown=$('currentName').textContent;
  proof.appUpdateLabel=$('appUpdate').textContent;
  proof.eventStepCount=(eventLog.match(modularCase?/ · process python\b/g:/ · process (rustc|cargo|npm)/g)||[]).length;
  const processEvents=proof.eventStepCount>=1||verifiedDevCacheRun(choice,proof,window.__DBM_CI_WARM_PAIR===true)||
   ['drmllmstudio','drmllmstudio-modular-local','drmllmstudio-stable-037','drmllmstudio-stable-038','drmllmstudio-local-8028501f','drmllmstudio-local-4cddb241'].includes(choice.id)||choice.id.startsWith('drmllmstudio-release-');
  proof.pass=lastResult==='Готово'&&proof.progress==='100%'&&proof.liveLog&&proof.buildScreen&&proof.elapsedVisible&&proof.elapsedMs>=0&&proof.stepTimings.length===choice.steps+1&&
   eventLog.includes('Сборка завершена успешно')&&eventLog.includes('Запущен ')&&
   eventLog.includes('Результат:')&&processEvents&&
   proof.overviewEvents.includes('Сборка завершена успешно')&&proof.appUpdateLabel==='Обновить приложение'&&
   proof.projectCount!=='0'&&proof.projectShown===proof.project.name&&(!versionCase||(proof.oneClickEnabled&&proof.initialMismatch&&proof.technicalRefsExpanded&&proof.updateRequiresCheck&&proof.checkedReadOnly&&proof.checkedTargetShown&&proof.noOpDisabled&&proof.confirmations===1&&proof.cancelConfirmations===1&&proof.cancelledWithoutChanges&&proof.staleShaRejected&&proof.noOpWithoutConfirmation&&proof.postUpdateCompatible&&proof.initialCards.join('|')==='GitHub|Локальная копия'&&proof.cardsAfter.join('|')==='GitHub|Локальная копия'));
  if(!proof.pass){
   const checks={result:lastResult==='Готово',progress:proof.progress==='100%',liveLog:proof.liveLog,buildScreen:proof.buildScreen,elapsedVisible:proof.elapsedVisible,elapsed:proof.elapsedMs>=0,stepTimings:proof.stepTimings.length===choice.steps+1,done:eventLog.includes('Сборка завершена успешно'),launch:eventLog.includes('Запущен '),output:eventLog.includes('Результат:'),processEvents,overview:proof.overviewEvents.includes('Сборка завершена успешно'),updateLabel:proof.appUpdateLabel==='Обновить приложение',projectCount:proof.projectCount!=='0',projectName:proof.projectShown===proof.project.name,versionCase:!versionCase||(proof.oneClickEnabled&&proof.initialMismatch&&proof.technicalRefsExpanded&&proof.updateRequiresCheck&&proof.checkedReadOnly&&proof.checkedTargetShown&&proof.noOpDisabled&&proof.confirmations===1&&proof.cancelConfirmations===1&&proof.cancelledWithoutChanges&&proof.staleShaRejected&&proof.noOpWithoutConfirmation&&proof.postUpdateCompatible&&proof.initialCards.join('|')==='GitHub|Локальная копия'&&proof.cardsAfter.join('|')==='GitHub|Локальная копия')};
   proof.failedChecks=Object.keys(checks).filter(key=>!checks[key]);
   proof.error='GUI evidence assertions failed: '+proof.failedChecks.join(', ');
  }
  if(versionCase){navigate('projects');document.querySelector('.content').scrollTop=0;proof.captureView='projects';}
 }catch(error){proof.error=String(error)}
 try{await invoke('ci_gui_evidence',{evidence:JSON.stringify(proof,null,2)});}
 catch(error){console.error('CI GUI evidence write failed',error,proof);}
};

init();

// Native window chrome: drag only empty layout surfaces, never interactive controls or text.
for(const [id,action] of [['winMin','minimize'],['winMax','toggle_maximize'],['winClose','close']]) $(id).onclick=async()=>{try{if(action==='close')await saveDevCheckpoint();await invoke('window_action',{action});}catch(e){log(String(e));}};
document.addEventListener('mousedown',e=>{if(e.button!==0||e.target.closest('button,input,select,textarea,a,label,pre,code,[role=log]'))return;if(!e.target.matches('body,main,.sidebar,.topbar,.content,.view,.page-heading,.brand,.top-actions,.window-controls'))return;invoke('window_action',{action:e.detail===2?'toggle_maximize':'drag'}).catch(e=>log(String(e)));});

for(const card of document.querySelectorAll('[data-card]')){const activate=()=>{const id={projects:'projectSearch',project:'overviewPath',engine:'buildCurrentOperation',profile:'buildProfileSelect'}[card.dataset.card];const target=$(id);target.scrollIntoView({block:'nearest'});if(target.matches('input,select'))target.focus();else{target.tabIndex=-1;target.focus();}};card.onclick=activate;card.onkeydown=e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();activate();}};}

$('headerProject').onchange=async e=>{const value=e.target.value;e.target.value=active?.workspace||'';if(value==='@new')await browse();else if(value==='@folder'){if(active)await invoke('open_output',{path:active.workspace}).catch(e=>log(String(e)));else await browse();}else if(value)await loadProject(value);};
