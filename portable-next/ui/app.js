const $=id=>document.getElementById(id);
const invoke=(name,args)=>window.__TAURI__.core.invoke(name,args);
let busy=false, profiles=[], active='';
function status(text,state='idle'){$('status').textContent=text;$('status').dataset.state=state;}
function log(text){const el=$('details');el.textContent=(el.textContent+'\n'+new Date().toLocaleTimeString()+'  '+text).trim().slice(-16000);el.scrollTop=el.scrollHeight;}
function name(path){return path.split(/[\\/]/).filter(Boolean).pop()||path;}
function reset(){active='';$('title').textContent='Выберите проект';for(const k of ['origin','branch','sha'])$(k).textContent='—';status('Ожидание проверки');render();}
function show(p){active=p.workspace;$('workspace').value=p.workspace;$('title').textContent=name(p.workspace);for(const k of ['origin','branch','sha'])$(k).textContent=p[k];status(p.dirty?'Есть локальные изменения':'Рабочая копия чистая',p.dirty?'dirty':'clean');render();}
function render(){const el=$('projects');el.replaceChildren();if(!profiles.length){const p=document.createElement('p');p.textContent='Нет сохранённых проектов';el.append(p);}for(const p of profiles){const b=document.createElement('button');b.textContent=name(p.workspace);b.title=p.workspace;b.disabled=busy;b.setAttribute('aria-current',String(active===p.workspace));b.onclick=()=>{$('workspace').value=p.workspace;reset();inspect(false);};el.append(b);}}
function lock(value){busy=value;for(const k of ['workspace','inspect','save','new'])$(k).disabled=value;render();}
async function inspect(save){if(busy)return;const workspace=$('workspace').value.trim();if(!workspace){$('workspace').focus();return;}reset();lock(true);status('Проверка…','busy');try{if(save){profiles=await invoke('save_project',{workspace});log('Профиль сохранён');}show(await invoke('inspect_project',{workspace}));log('Git проверен: '+workspace);}catch(e){status('Ошибка','error');log(String(e));}finally{lock(false);}}
$('project-form').onsubmit=e=>{e.preventDefault();inspect(false);};$('save').onclick=()=>inspect(true);$('workspace').oninput=reset;$('new').onclick=()=>{$('workspace').value='';reset();$('workspace').focus();};$('clear').onclick=()=>{$('details').textContent='';};
lock(true);Promise.allSettled([invoke('list_projects').then(p=>{profiles=p;}),invoke('runtime_info').then(s=>{$('runtime').textContent='Native Portable · '+s;})]).then(results=>{for(const r of results)if(r.status==='rejected')log(String(r.reason));lock(false);});
