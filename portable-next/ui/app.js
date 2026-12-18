const $=id=>document.getElementById(id);
const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
const folderStates=new Map();let profiles=[],active=null,settings={theme:'dark',outputDirectory:'',closeOnSuccess:false,nativeJobs:0},busy=false,building=false,lastStep=0,outputInfo=null,lastResult='Ожидание',availableProfiles=[],selectedProfile='',profileError='',buildStartedAt=0,buildFinishedAt=0,stopRequested=false,stepTimings=[];
function name(path){return (path||'').split(/[\\/]/).filter(Boolean).pop()||path;}
function stamp(){return new Date().toLocaleTimeString('ru-RU');}
function log(message){const line='['+stamp()+'] '+message;const el=$('details');el.textContent=(el.textContent+'\n'+line).trim().slice(-90000);el.scrollTop=el.scrollHeight;const overview=$('overviewEvents');overview.textContent=el.textContent.split('\n').slice(-9).join('\n')||'Ожидание событий';overview.scrollTop=overview.scrollHeight;const live=$('buildLiveLog');live.textContent=(live.textContent+'\n'+line).trim().slice(-45000);live.scrollTop=live.scrollHeight;}
function refreshBuildClock(){if(building&&buildStartedAt){const seconds=Math.floor((Date.now()-buildStartedAt)/1000);$('buildElapsed').textContent='Выполняется '+Math.floor(seconds/60)+' мин '+String(seconds%60).padStart(2,'0')+' сек';}else if(buildStartedAt){const seconds=Math.floor(((buildFinishedAt||Date.now())-buildStartedAt)/1000);$('buildElapsed').textContent='Последняя операция: '+seconds+' сек';}else $('buildElapsed').textContent='—';}
setInterval(refreshBuildClock,1000);
function hint(message){$('hint').textContent=message;}
function status(value,kind='idle'){$('status').textContent=value;$('status').dataset.state=kind;}
function navigate(page){const changed=$('view-'+page).hidden;if(changed)document.querySelector('.content').scrollTop=0;document.querySelectorAll('.view').forEach(el=>el.hidden=el.id!=='view-'+page);document.querySelectorAll('.nav-link').forEach(b=>b.classList.toggle('selected',b.dataset.view===page));$('projectMenu').hidden=page!=='projects';}
const studioPrUrl='https://github.com/dreamkinRU/drmLLMstudio/pull/193';
let remoteVersion=null,remoteVersionStatus='Не обновлялось';
async function refreshRemoteVersion(){const workspace=active?.workspace;if(!workspace||remoteVersionStatus==='Запрос GitHub…')return;remoteVersionStatus='Запрос GitHub…';render();try{const result=await invoke('studio_remote_versions');if(active?.workspace!==workspace)return;remoteVersion=result;remoteVersionStatus='Получено из GitHub';}catch(e){if(active?.workspace!==workspace)return;remoteVersion=null;remoteVersionStatus='GitHub недоступен: '+String(e);}render();}
function renderVersions(){
 const root=$('versionCards');root.replaceChildren();
 if(!active)return;
 const studio=/github\.com[/:]dreamkinRU\/drmLLMstudio(?:\.git)?$/i.test(active.origin||'');
 const card=(title,lines,links=[])=>{const el=document.createElement('article');el.className='version-card';const strong=document.createElement('strong');strong.textContent=title;el.append(strong);for(const line of lines){const p=document.createElement('p');p.textContent=line;el.append(p);}for(const [label,url] of links){const p=document.createElement('p');p.textContent=label+': '+url;el.append(p);}root.append(el);return el;};
 if(studio){const b=document.createElement('button');b.className='secondary';b.textContent='Обновить сведения GitHub';b.disabled=remoteVersionStatus==='Запрос GitHub…';b.onclick=refreshRemoteVersion;root.append(b);if(!remoteVersion?.pr)card('Состояние GitHub',[remoteVersionStatus]);if(remoteVersion?.pr){const p=remoteVersion.pr;const result=remoteVersion.runs;const runs=result?.workflow_runs||[];const success=runs.filter(v=>v.conclusion==='success').length;const ci=result?(runs.length?('CI: '+success+'/'+(result.total_count??runs.length)+' успешных'+((result.total_count??runs.length)>runs.length?' · частичный список':'')):'CI для SHA ещё не найден'):'CI недоступен';const prCard=card('Текущий PR #193',[remoteVersionStatus,p.title,p.head.ref,p.head.sha,(p.draft?'Draft · ':'')+p.state,availableProfiles.some(v=>v.sourceSha===p.head.sha)?'Профиль доступен':'Для новой ревизии нет профиля',ci],[['PR',studioPrUrl]]);if(runs.length){const details=document.createElement('details');const summary=document.createElement('summary');summary.textContent='Подробнее: '+runs.length+' проверок';details.append(summary);for(const v of runs){const p=document.createElement('p');p.textContent=v.name+': '+(v.conclusion||v.status);details.append(p);}prCard.append(details);}}}
 const recommended=availableProfiles.find(p=>p.compatible)||availableProfiles[0];
 if(recommended){const current=studio&&remoteVersion?.pr?.head?.sha===recommended.sourceSha;card('Версия профиля: '+recommended.name,[recommended.compatible?'Совместима · установлена':'Доступна для переключения',recommended.sourceSha,...(current?['Совпадает с актуальным PR #193']:studio?['Закреплённая версия профиля; актуальность проверяется через GitHub']:[])],studio?[['PR',studioPrUrl]]:[]);}
 card('Текущая рабочая копия',[active.branch+' · '+active.sha.slice(0,12),active.dirty?'Есть локальные изменения; при сборке в отдельной копии они сохранятся': 'Чистая рабочая копия',availableProfiles.some(p=>p.compatible)?'Профиль совместим':'Совместимого профиля нет']);
 if(studio&&remoteVersion?.pr?.base?.sha&&active.sha!==remoteVersion.pr.base.sha)card('Основная ветка '+remoteVersion.pr.base.ref,[remoteVersion.pr.base.sha.slice(0,12),'Базовая ревизия PR; не обязательно совместима с профилем']);
 $('updateProject').textContent=active.dirty?'Создать отдельную копию для сборки':$('revisionChoice').value?'Переключить выбранную ревизию':'Обновить до версии профиля';
}
function updateCandidate(){if(!active||availableProfiles.some(p=>p.compatible))return null;const studio=/github\.com[/:]dreamkinRU\/drmLLMstudio(?:\.git)?$/i.test(active.origin||'');return studio?availableProfiles.find(p=>p.id==='drmllmstudio')||null:availableProfiles.length===1?availableProfiles[0]:null;}
function renderBuildActions(){const ready=!!active&&!!selectedProfile&&!profileError;const candidate=updateCandidate();for(const id of ['overviewBuild','overviewBuildOnly','runBuild','quickBuild','projectBuild','buildOnly']){const el=$(id),only=id==='overviewBuildOnly'||id==='buildOnly';el.disabled=busy||building||(!ready&&!candidate);el.textContent=candidate?(active.dirty?(only?'Собрать в отдельной копии':'Собрать и запустить в отдельной копии'):(only?'Обновить и собрать':'Обновить, собрать и запустить')):(only?'Только собрать':'Собрать и запустить');}if(candidate)$('overviewProfileHint').textContent='Локальный SHA '+active.sha.slice(0,12)+' → профиль '+candidate.sourceSha.slice(0,12)+ (active.dirty?'. Локальные изменения сохранятся; сборка в отдельной папке.':'. Обновление после подтверждения.');}
async function buildWithUpdate(launch=true){if(busy||building||!active)return;if(selectedProfile&&!profileError)return runBuild(launch);const candidate=updateCandidate();if(!candidate)return;const target=candidate.sourceSha,workspace=active.workspace,expectedSha=active.sha;if(!window.confirm(active.dirty?'Создать отдельную чистую копию ревизии '+target+' и '+(launch?'собрать и запустить':'собрать')+'? Все локальные файлы и текущая ветка останутся на месте.':'Переключить чистую рабочую копию с '+expectedSha+' на '+target+' и '+(launch?'собрать и запустить':'собрать')+'? Текущая ветка сохранится.'))return;let ready=false;lock(true);try{const updated=await invoke('update_project',{workspace,expectedSha,target,confirmed:true});profiles=await invoke('list_projects');await show(updated);ready=active?.sha===target&&availableProfiles.some(p=>p.id===candidate.id&&p.compatible);if(!ready)throw Error('После обновления профиль не совместим');selectedProfile=candidate.id;profileError='';log('Git update: '+updated.sha);hint(updated.workspace!==workspace?'Создана отдельная рабочая копия. Исходная папка сохранена.':'Ревизия обновлена, профиль совместим.');}catch(e){hint('Обновление не выполнено: '+String(e));log(String(e));}finally{lock(false);}if(ready)await runBuild(launch);}
function render(){renderVersions();
 $('projectCount').textContent=String(profiles.length);
 $('currentName').textContent=active?name(active.workspace):'Не выбран';
 $('currentBranch').textContent=active?active.branch:'—';
 $('emptyOverview').hidden=!!active;$('activeOverview').hidden=!active;
 $('activeName').textContent=active?name(active.workspace):'—';
 $('activePath').textContent=displayPath(active?.workspace);
 $('buildProject').textContent=active?name(active.workspace)+' · '+active.branch:'Выберите репозиторий во вкладке «Проекты»';
 $('overviewPath').textContent=displayPath(active?.workspace);$('overviewBranch').textContent=active?.branch||'—';$('overviewSha').textContent=active?.sha||'—';$('overviewOrigin').textContent=active?.origin||'—';$('overviewDirty').textContent=active?(active.dirty?'Есть изменения':'Чистая рабочая копия'):'—';
 const ready=!!active&&!!selectedProfile&&!profileError;const current=availableProfiles.find(p=>p.id===selectedProfile);$('profileSummary').textContent=current?.name||'Не выбран';$('profileCount').textContent=availableProfiles.length+' доступно';
 $('overviewProfileHint').textContent=$('buildProfileHint').textContent=profileError||(!active?'Выберите проект.':ready?`Проверен SHA ${active.sha.slice(0,12)} · ${current.steps} шагов`:'Выберите совместимый профиль сборки.');
 for(const id of ['overviewBuild','overviewBuildOnly','runBuild','quickBuild'])$(id).disabled=!ready||busy||building;
 $('overviewStop').disabled=!building||stopRequested;$('overviewState').textContent=building?'Выполняется':lastResult;$('overviewStep').textContent=building?'Шаг '+lastStep:lastResult;
 syncProfileSelectors();
 $('projectProfileHint').textContent=profileError?(profileError+' '+(availableProfiles[0]?'Требуемый SHA: '+availableProfiles[0].sourceSha:'')):ready?'Профиль совместим с текущим SHA.':'Проверка профиля…';
 $('updateProject').disabled=!active||busy||building||(!availableProfiles.length&&!$('revisionChoice').value)||(!$('revisionChoice').value&&!!availableProfiles.find(p=>p.compatible));$('refreshRevisions').disabled=!active||busy||building;
 $('removeProject').disabled=!active||building;
 $('projectBuild').disabled=!active;
 $('runBuild').disabled=!active||!selectedProfile||!!profileError||busy||building;
 $('stopBuild').disabled=!building||stopRequested;
 $('buildStatus').textContent=building?(stopRequested?'Остановка…':'Выполняется'):active?(lastResult==='Ожидание'?'Готов к запуску':lastResult):'Проект не выбран';
 $('buildSummary').textContent=building?'Выполняется':lastResult;
 $('buildHint').textContent=profileError||(active?'Выберите профиль, совместимый с SHA проекта.':'Сначала подключите Git-проект.');
 for(const id of ['new','overviewAdd','heroBrowse','browse','inspect','save','workspace'])$(id).disabled=busy||building;
 const sidebar=$('projects'),cards=$('projectCards');updateFooter();sidebar.replaceChildren();cards.replaceChildren();
 if(!profiles.length){sidebar.textContent='Нет проектов';cards.textContent='Добавьте первый проект через выбор папки.';}
 for(const p of profiles.filter(p=>name(p.workspace).toLowerCase().includes($('projectSearch').value.toLowerCase()))){
   const b=document.createElement('button');b.className='saved-project'+(active?.workspace.toLowerCase()===p.workspace.toLowerCase()?' active':'');
   const icon=document.createElement('span');icon.className='small-project-icon';icon.textContent='⌘';
   const label=document.createElement('span');label.textContent=name(p.workspace);b.append(icon,label);b.title=p.workspace;b.onclick=()=>loadProject(p.workspace);sidebar.append(b);
   const card=document.createElement('button');card.className='project-card';
   const t=document.createElement('b');t.textContent=name(p.workspace);const branch=document.createElement('span');branch.textContent=p.branch+' · '+p.sha.slice(0,8);
   const path=document.createElement('small');path.textContent=displayPath(p.workspace);const mark=document.createElement('span');mark.className='folder-status';setMark(mark,folderStates.get(p.workspace));card.classList.toggle('active',active?.workspace.toLowerCase()===p.workspace.toLowerCase());card.append(t,path,mark);card.onclick=()=>loadProject(p.workspace);cards.append(card);
 }
}
async function show(project){$('advancedVersions').open=false;$('revisionChoice').replaceChildren(new Option('Ревизия профиля',''));if(active?.workspace!==project.workspace){remoteVersion=null;remoteVersionStatus='Не обновлялось';}active=project;outputInfo=null;selectedProfile='';profileError='';availableProfiles=[];$('workspace').value=project.workspace;$('title').textContent=name(project.workspace);$('branch').textContent=project.branch;$('sha').textContent=project.sha;$('origin').textContent=project.origin;status(project.dirty?'Изменённые файлы':'Чистая рабочая копия',project.dirty?'dirty':'clean');hint('Репозиторий проверен. Исходный код не изменён.');render();await refreshProfiles();}
function lock(value){busy=value;render();}
async function inspect(save=false){const workspace=$('workspace').value.trim();if(!workspace){navigate('projects');$('workspace').focus();return;}lock(true);status('Проверка…','busy');try{const project=await invoke('inspect_project',{workspace});if(save){profiles=await invoke('save_project',{workspace});log('Проект сохранён: '+workspace);}await show(project);log('Git inspection: '+project.branch+' @ '+project.sha.slice(0,12));}catch(e){hint(String(e));status('Ошибка','error');log('Ошибка проверки: '+String(e));}finally{lock(false);}}
async function loadProject(workspace){if(busy||building)return;$('workspace').value=workspace;await inspect(false);await refreshFolders();navigate('projects');}
async function browse(){if(busy||building)return;try{const workspace=await invoke('choose_workspace');if(workspace){$('workspace').value=workspace;navigate('projects');await inspect(true);await refreshFolders();}}catch(e){log('Ошибка диалога: '+String(e));}}
async function chooseOutput(){try{const output=await invoke('choose_output');if(output)$('output').value=output;}catch(e){$('settingsHint').textContent=String(e);}}
async function runBuild(launch=true){if(!active||!selectedProfile||profileError||building||busy)return;building=true;stopRequested=false;buildStartedAt=Date.now();buildFinishedAt=0;stepTimings=[];lastResult='Запуск сборки';lastStep=0;navigate('build');$('buildLiveLog').textContent='';$('buildCurrentOperation').textContent='Подготовка · '+name(active.workspace);$('buildStatus').textContent='Подготовка сборки…';log('Запрос сборки: '+active.workspace+' · '+selectedProfile);$('stepLabel').textContent='Проверка среды';$('progressBar').style.width='3%';$('overviewProgress').style.width='3%';refreshBuildClock();render();try{await invoke('start_build',{workspace:active.workspace,profileId:selectedProfile,launch:launch});log('Команда принята движком; ожидаем события компилятора.');render();}catch(e){building=false;buildFinishedAt=Date.now();lastResult='Ошибка запуска';$('buildCurrentOperation').textContent='Ошибка: '+String(e);log('Запуск не удался: '+String(e));render();navigate('build');}}
async function stopBuild(){if(!building||stopRequested)return;stopRequested=true;$('buildCurrentOperation').textContent='Останавливаем текущий процесс и дочерние процессы…';render();try{await invoke('stop_build');log('Запрошена остановка процесса; ожидаем завершения Job Object.');}catch(e){stopRequested=false;log('Ошибка Stop: '+String(e));$('buildCurrentOperation').textContent='Ошибка остановки: '+String(e);render();}}
function applyTheme(){document.documentElement.dataset.theme=settings.theme==='system'?'dark':settings.theme;}
async function saveSettings(){settings={theme:$('theme').value,outputDirectory:$('output').value.trim(),closeOnSuccess:$('closeOnSuccess').checked,nativeJobs:Number($('nativeJobs').value)};try{await invoke('save_settings',{settings});applyTheme();$('settingsHint').textContent='Настройки сохранены.';}catch(e){$('settingsHint').textContent=String(e);}}
document.querySelectorAll('.nav-link').forEach(b=>b.onclick=()=>navigate(b.dataset.view));
for(const id of ['new','overviewAdd','heroBrowse'])$(id).onclick=browse;
$('browse').onclick=browse;$('project-form').onsubmit=e=>{e.preventDefault();inspect(false);};$('save').onclick=()=>inspect(true);
$('workspace').oninput=()=>{hint('Нажмите «Проверить», чтобы загрузить введённый проект.');};
$('quickInspect').onclick=()=>active&&loadProject(active.workspace);
$('quickBuild').onclick=()=>{buildWithUpdate(true);};
$('projectBuild').onclick=()=>buildWithUpdate(true);
$('revisionChoice').onchange=render;
$('refreshRevisions').onclick=async()=>{if(!active||busy||building)return;lock(true);try{const refs=await invoke('git_revisions',{workspace:active.workspace});$('revisionChoice').replaceChildren(new Option('Ревизия профиля',''),...refs.map(ref=>new Option(ref,ref)));}catch(e){hint(String(e));}finally{lock(false);}};
$('updateProject').onclick=async()=>{if(!active||busy||building)return;const target=$('revisionChoice').value||(availableProfiles.find(p=>p.compatible)||availableProfiles[0])?.sourceSha;if(!target)return;if(!window.confirm(active.dirty?'Создать отдельную чистую рабочую копию '+target+'? Локальные изменения останутся на месте.':'Получить данные origin и переключить рабочую копию на '+target+'? Текущая ветка сохранится, HEAD будет отсоединён.'))return;lock(true);try{const updated=await invoke('update_project',{workspace:active.workspace,expectedSha:active.sha,target,confirmed:true});profiles=await invoke('list_projects');await show(updated);log('Git update: '+updated.sha);hint('Ревизия обновлена: '+updated.sha.slice(0,12));}catch(e){hint('Обновление не выполнено: '+String(e));log(String(e));}finally{lock(false);}};

$('overviewInspect').onclick=()=>active&&loadProject(active.workspace).then(()=>navigate('overview'));
$('overviewBuild').onclick=()=>buildWithUpdate(true);$('overviewBuildOnly').onclick=()=>buildWithUpdate(false);
$('overviewStop').onclick=stopBuild;$('overviewLogs').onclick=()=>navigate('journal');$('overviewResult').onclick=()=>$('openResult').click();
for(const id of ['overviewProfile','buildProfileSelect'])$(id).onchange=e=>{selectedProfile=e.target.value;profileError='';const p=availableProfiles.find(p=>p.id===selectedProfile);if(p&&!p.compatible)profileError='Профиль привязан к другой ревизии проекта.';refreshOutput();render();};
$('removeProject').onclick=async()=>{if(!active||building)return;try{profiles=await invoke('remove_project',{workspace:active.workspace});log('Удалён из списка: '+active.workspace);active=null;outputInfo=null;availableProfiles=[];selectedProfile='';profileError='';$('workspace').value='';lastResult='Ожидание';for(const id of ['title','branch','sha','origin'])$(id).textContent='—';status('Не выбран');render();}catch(e){log(String(e));}};
$('runBuild').onclick=()=>buildWithUpdate(true);$('stopBuild').onclick=stopBuild;$('showLogs').onclick=()=>navigate('journal');
$('openResult').onclick=async()=>{if(!active&&!settings.outputDirectory)return;try{const path=settings.outputDirectory||await invoke('output_location',{workspace:active.workspace,profileId:selectedProfile});await invoke('open_output',{path});}catch(e){log(String(e));navigate('journal');}};
$('copy').onclick=async()=>{try{await navigator.clipboard.writeText($('details').textContent);}catch(e){log('Ошибка копирования: '+e);}};
$('clear').onclick=()=>{$('details').textContent='';};
$('browseOutput').onclick=chooseOutput;$('saveSettings').onclick=saveSettings;
$('theme').onchange=()=>{settings.theme=$('theme').value;applyTheme();};
async function init(){
 lock(true);
 try{
  const loaded=await Promise.allSettled([invoke('list_projects'),invoke('load_settings'),invoke('runtime_info'),invoke('build_state')]);
  if(loaded[0].status==='fulfilled')profiles=loaded[0].value;else log('Проекты: '+loaded[0].reason);
  if(loaded[1].status==='fulfilled')settings=loaded[1].value;else log('Настройки: '+loaded[1].reason);
  if(loaded[2].status==='fulfilled')$('runtime').textContent='Portable · '+loaded[2].value;
  if(loaded[3].status==='fulfilled')building=loaded[3].value;
  $('theme').value=settings.theme;$('output').value=settings.outputDirectory;$('closeOnSuccess').checked=settings.closeOnSuccess;$('nativeJobs').value=String(settings.nativeJobs||0);
  applyTheme();await refreshFolders();
  const listen=window.__TAURI__.event?.listen;
  if(listen)await listen('builder-event',({payload:e})=>{
   log(e.message);
   if(e.kind==='step'){lastStep=e.step;const count=availableProfiles.find(p=>p.id===selectedProfile)?.steps||1;$('stepLabel').textContent='Шаг '+e.step+' / '+count;$('buildCurrentOperation').textContent=e.message;const percent=Math.min(95,5+Math.floor((e.step-1)*90/count));$('progressBar').style.width=percent+'%';$('overviewProgress').style.width=$('progressBar').style.width;}
    if(e.kind==='timing')stepTimings.push({step:e.step,message:e.message});
     if(e.kind==='heartbeat'){$('buildCurrentOperation').textContent=e.message;}
    if(e.kind==='info'&&e.step===0&&building){$('buildCurrentOperation').textContent=e.message;}
   if(e.kind==='done'||e.kind==='error'){building=false;buildFinishedAt=Date.now();stopRequested=false;lastResult=e.kind==='done'?'Готово':'Ошибка';refreshBuildClock();refreshOutput();$('buildSummary').textContent=e.kind==='done'?'Успешно':'Ошибка';$('buildCurrentOperation').textContent=e.kind==='done'?'Сборка и запуск завершены.':e.message;$('progressBar').style.width=e.kind==='done'?'100%':$('progressBar').style.width;$('overviewProgress').style.width=$('progressBar').style.width;navigate('build');render();}
  });
  render();navigate('overview');if(profiles.length&&!building){lock(false);await loadProject(profiles[0].workspace);navigate('overview');}
 }catch(e){log(String(e));}finally{lock(false);}
}
function displayPath(p){const bs=String.fromCharCode(92),prefix=bs+bs+'?'+bs;return p?.startsWith(prefix+'UNC'+bs)?bs+bs+p.slice(8):p?.startsWith(prefix)?p.slice(4):p||'—';}
function setMark(el,valid){el.hidden=valid===undefined;el.textContent=valid?'✓':'×';el.classList.toggle('missing',valid===false);el.title=valid?'Папка существует':'Папка недоступна';}
async function refreshFolders(){for(const p of profiles){try{folderStates.set(p.workspace,await invoke('folder_exists',{workspace:p.workspace}));}catch{folderStates.delete(p.workspace);}}render();}
function syncProfileSelectors(){for(const id of ['overviewProfile','buildProfileSelect']){const el=$(id),value=selectedProfile;if(el.options.length!==availableProfiles.length+1||[...el.options].slice(1).some((o,i)=>o.value!==availableProfiles[i].id)){el.replaceChildren();el.add(new Option('Выберите профиль',''));for(const p of availableProfiles)el.add(new Option(p.name+(p.compatible?'':' · SHA не совпадает'),p.id));}el.value=value;el.disabled=!active||busy||building;}}
async function refreshProfiles(){const workspace=active?.workspace;if(!workspace)return;try{const all=await invoke('list_build_profiles',{workspace});if(active?.workspace!==workspace)return;availableProfiles=all;selectedProfile=all.find(p=>p.compatible)?.id||'';profileError=selectedProfile?'':all.length?(active.dirty?'Есть локальные изменения и несовпадение SHA. Соберите в отдельной копии — исходные файлы сохранятся.':'Текущая версия не совпадает с профилем. Выберите рекомендованную версию ниже.'):'Профили не найдены рядом с EXE.';}catch(e){if(active?.workspace===workspace){profileError=String(e);log('Профили: '+profileError);}}render();if(selectedProfile){hint('Профиль совместим с SHA '+active.sha.slice(0,12)+'.');await refreshOutput();}}
function updateFooter(){ $('displayPath').textContent=displayPath(active?.workspace);setMark($('folderStatus'),active?folderStates.get(active.workspace):undefined);$('footerState').textContent=building?'Сборка':lastResult;$('footerProject').textContent='Проект: '+(active?name(active.workspace):'—');$('footerTasks').textContent=building?'1 задача':'0 задач';$('footerMode').textContent='Режим: '+(outputInfo?.mode||'—');$('footerSize').textContent='Размер: '+(outputInfo?.bytes!=null?(outputInfo.bytes/1048576).toFixed(2)+' МиБ':'—');$('launchOnly').disabled=!active||!selectedProfile||!!profileError||building||busy||outputInfo?.bytes==null;$('buildOnly').disabled=!active||!selectedProfile||!!profileError||building||busy;$('projectBuild').disabled=!active||!selectedProfile||!!profileError||building||busy;renderBuildActions();}
$('projectSearch').oninput=render;$('importProject').onclick=browse;$('changeFolder').onclick=browse;$('openFolder').onclick=()=>active&&invoke('open_output',{path:active.workspace}).catch(e=>log(String(e)));$('buildOnly').onclick=()=>buildWithUpdate(false);
async function refreshOutput(){const workspace=active?.workspace;if(!workspace)return;try{const info=await invoke('output_info',{workspace,profileId:selectedProfile});if(active?.workspace===workspace)outputInfo=info;}catch{if(active?.workspace===workspace)outputInfo=null;}render();}
$('launchOnly').onclick=async()=>{if(!active||busy||building)return;lock(true);try{await invoke('launch_existing',{workspace:active.workspace,profileId:selectedProfile});log('Приложение запущено');lastResult='Запущено';}catch(e){log(String(e));lastResult='Ошибка запуска';navigate('journal');}finally{lock(false);}};

/* CI-only desktop automation: use the actual UI handlers and rendered event log.
 * Activated by Rust only when CI=true and a local Git fixture is supplied. */
window.__DBM_CI_AUTORUN=async({workspace})=>{
 const versionCase=window.__DBM_CI_VERSION_CASE===true;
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
  $('workspace').value=workspace;
  $('save').click(); // Real Save-project UI handler, no direct project-state injection.
  if(versionCase){
    navigate('projects');
    await until(()=>!busy&&active?.workspace&&availableProfiles.length>0,'version manager initial profile');
    proof.before={sha:active.sha,branch:active.branch,dirty:active.dirty};
    proof.initialMismatch=!selectedProfile&&!!profileError;
    proof.initialCards=[...$('versionCards').querySelectorAll('.version-card strong')].map(e=>e.textContent);
    proof.technicalRefsCollapsed=!$('advancedVersions').open;
    const projectOrigin=active.origin||'';
    const isStudio=/github\.com[/:]dreamkinRU\/drmLLMstudio(?:\.git)?$/i.test(projectOrigin);
    if(isStudio){
      const refresh=[...$('versionCards').querySelectorAll('button')].find(e=>e.textContent.includes('GitHub'));
      if(!refresh)throw new Error('GitHub refresh button missing');
      refresh.click();
      await until(()=>remoteVersionStatus!=='Запрос GitHub…'&&remoteVersionStatus!=='Не обновлялось','GitHub API response',50000);
      proof.remote={status:remoteVersionStatus,sha:remoteVersion?.pr?.head?.sha||null,branch:remoteVersion?.pr?.head?.ref||null};
      if(!remoteVersion?.pr?.head?.sha)throw new Error('Live GitHub PR metadata unavailable');
    }else{
      proof.remote={status:'Local fixture: GitHub network not applicable'};
    }
    const target=availableProfiles[0].sourceSha;
    if(!proof.initialMismatch||active.sha===target)throw new Error('Initial SHA mismatch required');
    const before=active.sha;
    const previousConfirm=window.confirm;
    let confirms=0;
    window.confirm=()=>{confirms++;return true;};
    try{
      navigate('overview');
      proof.oneClickEnabled=!$('overviewBuild').disabled;
      proof.oneClickLabel=$('overviewBuild').textContent;
      if(!proof.oneClickEnabled||!proof.oneClickLabel.includes(proof.before.dirty?'отдельной копии':'Обновить'))throw new Error('Dashboard update/build button unavailable');
      $('overviewBuild').click();
      await until(()=>!busy&&active?.sha===target&&selectedProfile,'confirmed Git revision change',70000);
    }finally{window.confirm=previousConfirm;}
    proof.confirmations=confirms;
    proof.after={sha:active.sha,branch:active.branch,dirty:active.dirty};
    proof.buildWorkspace=displayPath(active.workspace);
    if(proof.before.dirty){const original=await invoke('inspect_project',{workspace});proof.originalAfter={sha:original.sha,branch:original.branch,dirty:original.dirty};if(original.sha!==before||original.branch!==proof.before.branch||!original.dirty||active.workspace===original.workspace)throw new Error('Original dirty workspace not preserved');}
    proof.profileAfter=selectedProfile;
    proof.postUpdateCompatible=availableProfiles.some(v=>v.compatible&&v.sourceSha===target);
    proof.cardsAfter=[...$('versionCards').querySelectorAll('.version-card strong')].map(e=>e.textContent);
    if(confirms!==1||before===active.sha||!proof.postUpdateCompatible)throw new Error('Revision switch or profile unblocking failed');
    navigate('overview');
  }
  await until(()=>!busy&&active?.workspace&&selectedProfile,'Git connection and pinned profile');
  const choice=availableProfiles.find(p=>p.id===selectedProfile);
  if(!choice?.compatible)throw new Error('Pinned build profile was not selected');
  proof.project={name:name(active.workspace),branch:active.branch,sha:active.sha,origin:active.origin,dirty:active.dirty};
  proof.profile={id:selectedProfile,sha:choice.sourceSha,steps:choice.steps,compatible:choice.compatible};
  proof.projectCount=$('projectCount').textContent;
  if(!versionCase)$('overviewBuild').click(); // Version case already clicked the combined action.
  await until(()=>building||['Готово','Ошибка','Ошибка запуска'].includes(lastResult),'GUI build start');
  await until(()=>lastResult==='Готово'||lastResult==='Ошибка'||lastResult==='Ошибка запуска','build terminal event',3500000);
  const eventLog=$('details').textContent;
  proof.status=lastResult;proof.progress=$('overviewProgress').style.width;
  proof.liveLog=!!$('buildLiveLog').textContent.trim()&&$('buildLiveLog').textContent.includes('Результат:');
  proof.buildScreen=!$('view-build').hidden;
  proof.elapsedVisible=$('buildElapsed').textContent.includes('сек');
  proof.elapsedMs=buildFinishedAt-buildStartedAt;proof.stepTimings=stepTimings.slice();
  proof.events=eventLog.split('\n').slice(-80);
  proof.overviewEvents=$('overviewEvents').textContent;
  proof.profileShown=$('profileSummary').textContent;
  proof.projectShown=$('currentName').textContent;
  proof.eventStepCount=(eventLog.match(/ · process (rustc|cargo|npm)/g)||[]).length;
  proof.pass=lastResult==='Готово'&&proof.progress==='100%'&&proof.liveLog&&proof.buildScreen&&proof.elapsedVisible&&proof.elapsedMs>=0&&proof.stepTimings.length===choice.steps+1&&
   eventLog.includes('Сборка завершена успешно')&&eventLog.includes('Запущен ')&&
   eventLog.includes('Результат:')&&(proof.eventStepCount>=1||choice.id==='drmllmstudio')&&
   proof.overviewEvents.includes('Сборка завершена успешно')&&
   proof.projectCount!=='0'&&proof.projectShown===proof.project.name&&(!versionCase||(proof.oneClickEnabled&&proof.initialMismatch&&proof.technicalRefsCollapsed&&proof.confirmations===1&&proof.postUpdateCompatible&&proof.initialCards.length>=2&&proof.cardsAfter.length>=2));
  if(!proof.pass)proof.error='GUI evidence assertions failed';
  if(versionCase){navigate('projects');document.querySelector('.content').scrollTop=0;proof.captureView='projects';}
 }catch(error){proof.error=String(error)}
 try{await invoke('ci_gui_evidence',{evidence:JSON.stringify(proof,null,2)});}
 catch(error){console.error('CI GUI evidence write failed',error,proof);}
};

init();

// Native window chrome: drag only empty layout surfaces, never interactive controls or text.
for(const [id,action] of [['winMin','minimize'],['winMax','toggle_maximize'],['winClose','close']]) $(id).onclick=()=>invoke('window_action',{action}).catch(e=>log(String(e)));
document.addEventListener('mousedown',e=>{if(e.button!==0||e.target.closest('button,input,select,textarea,a,label,pre,code,[role=log]'))return;if(!e.target.matches('body,main,.sidebar,.topbar,.content,.view,.page-heading,.brand,.top-actions,.window-controls'))return;invoke('window_action',{action:e.detail===2?'toggle_maximize':'drag'}).catch(e=>log(String(e)));});
