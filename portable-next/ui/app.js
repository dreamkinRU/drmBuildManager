const $=id=>document.getElementById(id);
const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
const folderStates=new Map();let profiles=[],active=null,settings={theme:'dark',outputDirectory:'',closeOnSuccess:false},busy=false,building=false,lastStep=0,outputInfo=null,lastResult='Ожидание';
function name(path){return (path||'').split(/[\\/]/).filter(Boolean).pop()||path;}
function stamp(){return new Date().toLocaleTimeString('ru-RU');}
function log(message){const el=$('details');el.textContent=(el.textContent+'\n['+stamp()+'] '+message).trim().slice(-90000);el.scrollTop=el.scrollHeight;}
function hint(message){$('hint').textContent=message;}
function status(value,kind='idle'){$('status').textContent=value;$('status').dataset.state=kind;}
function navigate(page){document.querySelectorAll('.view').forEach(el=>el.hidden=el.id!=='view-'+page);document.querySelectorAll('.nav-link').forEach(b=>b.classList.toggle('selected',b.dataset.view===page));$('projectMenu').hidden=page!=='projects';}
function render(){
 $('projectCount').textContent=String(profiles.length);
 $('currentName').textContent=active?name(active.workspace):'Не выбран';
 $('currentBranch').textContent=active?active.branch:'—';
 $('emptyOverview').hidden=!!active;$('activeOverview').hidden=!active;
 $('activeName').textContent=active?name(active.workspace):'—';
 $('activePath').textContent=active?active.workspace:'—';
 $('buildProject').textContent=active?name(active.workspace)+' · '+active.branch:'Выберите репозиторий во вкладке «Проекты»';
 $('removeProject').disabled=!active||building;
 $('projectBuild').disabled=!active;
 $('runBuild').disabled=!active||busy||building;
 $('stopBuild').disabled=!building;
 $('buildStatus').textContent=building?'Выполняется':active?(lastResult==='Ожидание'?'Готов к запуску':lastResult):'Проект не выбран';
 $('buildSummary').textContent=building?'Выполняется':lastResult;
 $('buildHint').textContent=active?'Требуется profile.json в папке profiles/drmllmstudio рядом с EXE.':'Сначала подключите Git-проект.';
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
function show(project){active=project;outputInfo=null;refreshOutput();$('workspace').value=project.workspace;$('title').textContent=name(project.workspace);$('branch').textContent=project.branch;$('sha').textContent=project.sha;$('origin').textContent=project.origin;status(project.dirty?'Изменённые файлы':'Чистая рабочая копия',project.dirty?'dirty':'clean');hint('Репозиторий проверен. Исходный код не изменён.');render();}
function lock(value){busy=value;render();}
async function inspect(save=false){const workspace=$('workspace').value.trim();if(!workspace){navigate('projects');$('workspace').focus();return;}lock(true);status('Проверка…','busy');try{const project=await invoke('inspect_project',{workspace});if(save){profiles=await invoke('save_project',{workspace});log('Проект сохранён: '+workspace);}show(project);log('Git inspection: '+project.branch+' @ '+project.sha.slice(0,12));}catch(e){hint(String(e));status('Ошибка','error');log('Ошибка проверки: '+String(e));}finally{lock(false);}}
async function loadProject(workspace){if(busy||building)return;const p=profiles.find(p=>p.workspace===workspace);if(p)show(p);$('workspace').value=workspace;await inspect(false);await refreshFolders();navigate('projects');}
async function browse(){if(busy||building)return;try{const workspace=await invoke('choose_workspace');if(workspace){$('workspace').value=workspace;navigate('projects');await inspect(true);await refreshFolders();}}catch(e){log('Ошибка диалога: '+String(e));}}
async function chooseOutput(){try{const output=await invoke('choose_output');if(output)$('output').value=output;}catch(e){$('settingsHint').textContent=String(e);}}
async function runBuild(launch=true){if(!active||building||busy)return;building=true;lastResult='Ожидание';lastStep=0;$('stepLabel').textContent='Начало';$('progressBar').style.width='4%';navigate('build');render();try{await invoke('start_build',{workspace:active.workspace,launch:launch});log('Запущена сборка: '+active.workspace);render();}catch(e){building=false;lastResult='Ошибка запуска';render();log('Запуск не удался: '+String(e));$('buildStatus').textContent='Ошибка запуска';navigate('journal');}}
async function stopBuild(){try{await invoke('stop_build');log('Отправлена команда Stop');$('buildStatus').textContent='Остановка…';}catch(e){log(String(e));}}
function applyTheme(){document.documentElement.dataset.theme=settings.theme==='system'?'dark':settings.theme;}
async function saveSettings(){settings={theme:$('theme').value,outputDirectory:$('output').value.trim(),closeOnSuccess:$('closeOnSuccess').checked};try{await invoke('save_settings',{settings});applyTheme();$('settingsHint').textContent='Настройки сохранены.';}catch(e){$('settingsHint').textContent=String(e);}}
document.querySelectorAll('.nav-link').forEach(b=>b.onclick=()=>navigate(b.dataset.view));
for(const id of ['new','overviewAdd','heroBrowse'])$(id).onclick=browse;
$('browse').onclick=browse;$('project-form').onsubmit=e=>{e.preventDefault();inspect(false);};$('save').onclick=()=>inspect(true);
$('workspace').oninput=()=>{hint('Нажмите «Проверить», чтобы загрузить введённый проект.');};
$('quickInspect').onclick=()=>active&&loadProject(active.workspace);
$('quickBuild').onclick=()=>{navigate('build');runBuild();};
$('projectBuild').onclick=()=>runBuild(true);
$('removeProject').onclick=async()=>{if(!active||building)return;try{profiles=await invoke('remove_project',{workspace:active.workspace});log('Удалён из списка: '+active.workspace);active=null;outputInfo=null;$('workspace').value='';lastResult='Ожидание';for(const id of ['title','branch','sha','origin'])$(id).textContent='—';status('Не выбран');render();}catch(e){log(String(e));}};
$('runBuild').onclick=()=>runBuild(true);$('stopBuild').onclick=stopBuild;$('showLogs').onclick=()=>navigate('journal');
$('openResult').onclick=async()=>{if(!active&&!settings.outputDirectory)return;try{const path=settings.outputDirectory||await invoke('output_location',{workspace:active.workspace});await invoke('open_output',{path});}catch(e){log(String(e));navigate('journal');}};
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
  $('theme').value=settings.theme;$('output').value=settings.outputDirectory;$('closeOnSuccess').checked=settings.closeOnSuccess;
  applyTheme();await refreshFolders();
  const listen=window.__TAURI__.event?.listen;
  if(listen)await listen('builder-event',({payload:e})=>{
   log(e.message);
   if(e.kind==='step'){lastStep=e.step;$('stepLabel').textContent='Шаг '+e.step;$('progressBar').style.width=Math.min(92,5+e.step*8)+'%';}
   if(e.kind==='done'||e.kind==='error'){building=false;lastResult=e.kind==='done'?'Готово':'Ошибка';refreshOutput();$('buildStatus').textContent=e.kind==='done'?'Готово':'Ошибка';$('buildSummary').textContent=e.kind==='done'?'Успешно':'Ошибка';$('progressBar').style.width=e.kind==='done'?'100%':'0%';if(e.kind==='error'||!settings.closeOnSuccess)navigate('journal');render();}
  });
  render();navigate('overview');if(profiles.length&&!building){lock(false);await loadProject(profiles[0].workspace);navigate('overview');}
 }catch(e){log(String(e));}finally{lock(false);}
}
function displayPath(p){const bs=String.fromCharCode(92),prefix=bs+bs+'?'+bs;return p?.startsWith(prefix+'UNC'+bs)?bs+bs+p.slice(8):p?.startsWith(prefix)?p.slice(4):p||'—';}
function setMark(el,valid){el.hidden=valid===undefined;el.textContent=valid?'✓':'×';el.classList.toggle('missing',valid===false);el.title=valid?'Папка существует':'Папка недоступна';}
async function refreshFolders(){for(const p of profiles){try{folderStates.set(p.workspace,await invoke('folder_exists',{workspace:p.workspace}));}catch{folderStates.delete(p.workspace);}}render();}
function updateFooter(){ $('displayPath').textContent=displayPath(active?.workspace);setMark($('folderStatus'),active?folderStates.get(active.workspace):undefined);$('footerState').textContent=building?'Сборка':lastResult;$('footerProject').textContent='Проект: '+(active?name(active.workspace):'—');$('footerTasks').textContent=building?'1 задача':'0 задач';$('footerMode').textContent='Режим: '+(outputInfo?.mode||'—');$('footerSize').textContent='Размер: '+(outputInfo?.bytes!=null?(outputInfo.bytes/1048576).toFixed(2)+' МиБ':'—');$('launchOnly').disabled=!active||building||busy||outputInfo?.bytes==null;$('buildOnly').disabled=!active||building||busy;$('projectBuild').disabled=!active||building||busy;}
$('projectSearch').oninput=render;$('importProject').onclick=browse;$('changeFolder').onclick=browse;$('openFolder').onclick=()=>active&&invoke('open_output',{path:active.workspace}).catch(e=>log(String(e)));$('buildOnly').onclick=()=>runBuild(false);
async function refreshOutput(){const workspace=active?.workspace;if(!workspace)return;try{const info=await invoke('output_info',{workspace});if(active?.workspace===workspace)outputInfo=info;}catch{if(active?.workspace===workspace)outputInfo=null;}render();}
$('launchOnly').onclick=async()=>{if(!active||busy||building)return;lock(true);try{await invoke('launch_existing',{workspace:active.workspace});log('Приложение запущено');lastResult='Запущено';}catch(e){log(String(e));lastResult='Ошибка запуска';navigate('journal');}finally{lock(false);}};
init();

// Native window chrome: drag only empty layout surfaces, never interactive controls or text.
for(const [id,action] of [['winMin','minimize'],['winMax','toggle_maximize'],['winClose','close']]) $(id).onclick=()=>invoke('window_action',{action}).catch(e=>log(String(e)));
document.addEventListener('mousedown',e=>{if(e.button!==0||e.target.closest('button,input,select,textarea,a,label,pre,code,[role=log]'))return;if(!e.target.matches('body,main,.sidebar,.topbar,.content,.view,.page-heading,.brand,.top-actions,.window-controls'))return;invoke('window_action',{action:e.detail===2?'toggle_maximize':'drag'}).catch(e=>log(String(e)));});
