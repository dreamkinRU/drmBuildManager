use crate::{external_path,file_sha256,AppState};
use serde::{Deserialize,Serialize};
use std::{io::Read,path::{Path,PathBuf},process::{Command,Stdio},time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
use tauri::{AppHandle,State};

const UPDATE_BASE:&str="https://github.com/dreamkinRU/drmBuildManager/releases/download/latest/";
const PREVIEW_BASE:&str="https://github.com/dreamkinRU/drmBuildManager/releases/download/preview/";
fn base(preview:bool)->&'static str{if preview{PREVIEW_BASE}else{UPDATE_BASE}}
const INSTALL_SCRIPT:&str=include_str!("app_update_helper.ps1");
const UPDATE_FILES:[(&str,&str,u64);3]=[
    ("drmbuildmanager.exe","drmbuildmanager.exe",20_000_000),
    ("profile-drmbuildmanager.json","profiles/drmbuildmanager/profile.json",1_000_000),
    ("profile-drmllmstudio.json","profiles/drmllmstudio/profile.json",1_000_000),
];

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
struct UpdateFile { asset:String, path:String, sha256:String, bytes:u64 }
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
struct UpdateManifest { schema_version:u32, version:String, source_sha:String, files:Vec<UpdateFile> }
fn null_default<'de,D,T>(deserializer:D)->Result<T,D::Error>
where D:serde::Deserializer<'de>,T:Deserialize<'de>+Default{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
fn string_list<'de,D>(deserializer:D)->Result<Vec<String>,D::Error>
where D:serde::Deserializer<'de>{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany{One(String),Many(Vec<String>)}
    Ok(match Option::<OneOrMany>::deserialize(deserializer)?{
        None=>Vec::new(),
        Some(OneOrMany::One(value))=>vec![value],
        Some(OneOrMany::Many(values))=>values,
    })
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
struct UpdateJournal{
    #[serde(default,deserialize_with="null_default")]
    schema_version:u32,
    phase:String,
    #[serde(default,deserialize_with="null_default")]
    owner_pid:u32,
    #[serde(default,deserialize_with="null_default")]
    helper_pid:u32,
    #[serde(default,deserialize_with="string_list")]
    files:Vec<String>,
    #[serde(default,deserialize_with="string_list")]
    touched:Vec<String>,
    #[serde(default,deserialize_with="null_default")]
    existed:std::collections::HashMap<String,bool>,
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct AppUpdateCheck {
    available:bool, current_version:String, version:String, source_sha:String, manifest_id:String,
    preview:bool, newer_installed:bool, stable_version:Option<String>, preview_check_error:Option<String>,
    stable_repair:Option<UpdateOffer>
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
struct UpdateOffer { version:String, source_sha:String, manifest_id:String }
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct AppUpdateInstall { started:bool, version:String, source_sha:String }

fn nonce()->u128{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()}
fn app_root()->Result<PathBuf,String>{
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    Ok(external_path(exe.parent().ok_or("Не найдена папка приложения")?))
}
fn powershell(script:&str)->Command{
    let mut command=Command::new("powershell.exe");
    command.args(["-NoProfile","-NonInteractive","-Command",script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}
fn update_helper_command(stage:&Path, mode:&str)->Result<Command,String>{
    let script=stage.join("update-helper.ps1");
    std::fs::write(&script,INSTALL_SCRIPT).map_err(|e|format!("Запись helper обновления: {e}"))?;
    let mut command=powershell("& $env:DBM_UPDATE_SCRIPT");
    command.env("DBM_UPDATE_SCRIPT",&script)
        .env("DBM_UPDATE_MODE",mode)
        .env_remove("DBM_UPDATE_HEALTH_FILE");
    Ok(command)
}
fn asset_url(preview:bool,asset:&str)->Result<String,String>{
    if asset.is_empty()||asset.len()>128||!asset.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-')){
        return Err("Недопустимое имя файла обновления".into())
    }
    Ok(format!("{}{asset}",base(preview)))
}
fn http_error(error:&reqwest::Error)->String{
    // Redirect URLs may contain signed credentials. Never persist them.
    format!("HTTP transport: timeout={}, connect={}, status={:?}",error.is_timeout(),error.is_connect(),error.status())
}
fn update_trace(message:&str){
    use std::io::Write;
    if let Ok(root)=app_root(){
        let logs=root.join("logs");
        if std::fs::create_dir_all(&logs).is_ok(){
            if let Ok(mut file)=std::fs::OpenOptions::new().create(true).append(true).open(logs.join("app-update-download.log")){
                let _=writeln!(file,"{} pid={} {}",nonce(),std::process::id(),message);
            }
        }
    }
}
#[cfg(windows)]
fn download_with_curl(url:&str,partial:&Path,max_bytes:u64)->Result<(),String>{
    let mut command=Command::new("curl.exe");
    command
        .args(["-fsSL","--proto","=https","--tlsv1.2","--connect-timeout","10","--max-time","45","--retry","0","--max-filesize"])
        .arg((max_bytes.saturating_add(1)).to_string())
        .arg("-o").arg(partial).arg(url);
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output=command
        .output()
        .map_err(|e|format!("Запуск curl.exe: {e}"))?;
    if !output.status.success(){
        return Err(format!("curl.exe завершился с кодом {}",output.status))
    }
    Ok(())
}
fn download_with_reqwest(url:&str,partial:&Path,max_bytes:u64)->Result<(),String>{
    let client=reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::custom(|attempt|{
            if attempt.url().scheme()!="https"{attempt.error("Отклонён не-HTTPS redirect")}else if attempt.previous().len()>=5{attempt.error("Слишком много redirects")}else{attempt.follow()}
        }))
        .user_agent(concat!("drmBuildManager/",env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e|format!("Загрузка {url}: {}",http_error(&e)))?;
    let response=client.get(url).send().map_err(|e|format!("Загрузка {url}: {}",http_error(&e)))?;
    let status=response.status();
    if !status.is_success(){return Err(format!("Загрузка {url}: HTTP {status}"))}
    if response.content_length().is_some_and(|length|length>max_bytes){return Err(format!("Загрузка {url}: файл превышает лимит {max_bytes} байт"))}
    let mut file=std::fs::File::create(partial).map_err(|e|format!("Создание {}: {e}",partial.display()))?;
    let mut limited=response.take(max_bytes.saturating_add(1));
    let written=std::io::copy(&mut limited,&mut file).map_err(|e|format!("Запись {}: {e}",partial.display()))?;
    if written>max_bytes{return Err(format!("Загрузка {url}: файл превышает лимит {max_bytes} байт"))}
    Ok(())
}
fn download(url:&str,destination:&Path,max_bytes:u64)->Result<(),String>{
    if !url.starts_with(UPDATE_BASE)&&!url.starts_with(PREVIEW_BASE){return Err("Отклонён адрес вне канала обновления".into())}
    let parent=destination.parent().ok_or("Не найден каталог загрузки")?;
    std::fs::create_dir_all(parent).map_err(|e|format!("Создание каталога загрузки: {e}"))?;
    let mut partial=destination.as_os_str().to_os_string();
    partial.push(".part");
    let partial=PathBuf::from(partial);
    let asset=url.rsplit('/').next().unwrap_or("unknown");
    let started=Instant::now();
    update_trace(&format!("asset={asset} transport=reqwest phase=start limit={max_bytes}"));
    let result=download_with_reqwest(url,&partial,max_bytes);
    #[cfg(windows)]
    let result=match result{
        Ok(())=>Ok(()),
        Err(reqwest_error)=>{
            let _=std::fs::remove_file(&partial);
            update_trace(&format!("asset={asset} transport=reqwest phase=failed elapsed_ms={}",started.elapsed().as_millis()));
            update_trace(&format!("asset={asset} transport=curl phase=start"));
            match download_with_curl(url,&partial,max_bytes){
                Ok(())=>Ok(()),
                Err(curl_error)=>Err(format!("{reqwest_error}; fallback curl.exe: {curl_error}")),
            }
        }
    };
    if let Err(error)=result{
        update_trace(&format!("asset={asset} phase=failed elapsed_ms={}",started.elapsed().as_millis()));
        let _=std::fs::remove_file(&partial);
        return Err(error)
    }
    let bytes=std::fs::metadata(&partial).map(|m|m.len()).unwrap_or(0);
    std::fs::rename(&partial,destination).map_err(|e|format!("Финализация {}: {e}",destination.display()))?;
    update_trace(&format!("asset={asset} phase=downloaded bytes={bytes} elapsed_ms={}",started.elapsed().as_millis()));
    Ok(())
}
fn valid_sha(value:&str)->bool{value.len()==64&&value.bytes().all(|b|b.is_ascii_hexdigit())}
fn valid_source_sha(value:&str)->bool{value.len()==40&&value.bytes().all(|b|b.is_ascii_hexdigit())}
fn parse_manifest(bytes:&[u8])->Result<UpdateManifest,String>{
    if bytes.len()>65_536{return Err("Manifest обновления слишком большой".into())}
    let bytes=bytes.strip_prefix(&[0xEF,0xBB,0xBF]).unwrap_or(bytes);
    let manifest:UpdateManifest=serde_json::from_slice(bytes).map_err(|e|format!("Некорректный manifest обновления: {e}"))?;
    if manifest.schema_version!=1{return Err("Неподдерживаемая версия manifest обновления".into())}
    if manifest.version.is_empty()||manifest.version.len()>64||!manifest.version.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-')){
        return Err("Некорректная версия приложения в manifest".into())
    }
    if !valid_source_sha(&manifest.source_sha){return Err("Некорректный sourceSha в manifest обновления".into())}
    if manifest.files.len()!=UPDATE_FILES.len(){return Err("Manifest должен содержать EXE и два профиля".into())}
    for (asset,path,max_bytes) in UPDATE_FILES {
        let matches:Vec<_>=manifest.files.iter().filter(|file|file.asset==asset).collect();
        if matches.len()!=1{return Err(format!("Manifest должен содержать ровно один {asset}"))}
        let file=matches[0];
        if file.path!=path{return Err(format!("Недопустимый путь обновления для {asset}"))}
        if file.bytes==0||file.bytes>max_bytes{return Err(format!("Недопустимый размер {asset}"))}
        if !valid_sha(&file.sha256){return Err(format!("Некорректный SHA-256 для {asset}"))}
    }
    Ok(manifest)
}
fn version_tuple(v:&str)->Result<(u64,u64,u64),String>{
    let numbers:Vec<_>=v.split('.').map(|s|s.parse::<u64>()).collect::<Result<_,_>>().map_err(|_|"Требуется числовая версия X.Y.Z".to_string())?;
    if numbers.len()!=3{return Err("Требуется версия X.Y.Z".into())}
    Ok((numbers[0],numbers[1],numbers[2]))
}
fn older_than(manifest:&UpdateManifest,current:&str)->Result<bool,String>{
    Ok(version_tuple(&manifest.version)?<version_tuple(current)?)
}
fn check_version(manifest:&UpdateManifest)->Result<(),String>{
    if older_than(manifest,env!("CARGO_PKG_VERSION"))?{return Err("Канал содержит более старую версию; автоматическое понижение запрещено".into())}
    Ok(())
}
// Prefer a newer Stable. If Stable is current, discover a strictly newer Preview
// without changing the saved channel. A same-version Stable repair remains available.
struct CheckSelection {
    manifest:UpdateManifest, preview:bool, stable_version:Option<String>,
    preview_check_error:Option<String>, stable_alternative:Option<UpdateManifest>,
}
fn resolve_check_manifest(preview:bool,current:&str,mut fetch:impl FnMut(bool)->Result<UpdateManifest,String>)->Result<CheckSelection,String>{
    let manifest=fetch(preview)?;
    let installed=version_tuple(current)?;
    let offered=version_tuple(&manifest.version)?;
    if preview {
        return Ok(CheckSelection{manifest,preview:true,stable_version:None,preview_check_error:None,stable_alternative:None})
    }
    let stable_version=Some(manifest.version.clone());
    if offered>installed {
        return Ok(CheckSelection{manifest,preview:false,stable_version,preview_check_error:None,stable_alternative:None})
    }
    if offered<installed {
        let candidate=fetch(true).map_err(|error|format!("Установлена v{current}, Stable v{} старее. Не удалось проверить Preview: {error}",manifest.version))?;
        version_tuple(&candidate.version)?;
        return Ok(CheckSelection{manifest:candidate,preview:true,stable_version,preview_check_error:None,stable_alternative:None})
    }
    match fetch(true).and_then(|candidate|{let v=version_tuple(&candidate.version)?;Ok((candidate,v))}){
        Ok((candidate,v)) if v>installed=>{
            Ok(CheckSelection{manifest:candidate,preview:true,stable_version,preview_check_error:None,stable_alternative:Some(manifest)})
        },
        Ok(_)=>Ok(CheckSelection{manifest,preview:false,stable_version,preview_check_error:None,stable_alternative:None}),
        Err(error)=>Ok(CheckSelection{manifest,preview:false,stable_version,preview_check_error:Some(error),stable_alternative:None}),
    }
}
fn manifest_id(manifest:&UpdateManifest)->Result<String,String>{
    serde_json::to_vec(manifest).map(|v|crate::build_graph::digest(&v)).map_err(|e|e.to_string())
}
fn fetch_manifest(preview:bool)->Result<UpdateManifest,String>{
    let path=std::env::temp_dir().join(format!("dbm-update-{}-{}.json",std::process::id(),nonce()));
    let result=(||{
        download(&asset_url(preview,"update.json")?,&path,65_536)?;
        let bytes=std::fs::read(&path).map_err(|e|format!("Чтение manifest обновления: {e}"))?;
        parse_manifest(&bytes)
    })();
    let _=std::fs::remove_file(path);
    result
}
// A match proves current published asset identity, not installation history.
pub(crate) fn public_exe_provenance(sha256:&str)->serde_json::Value{
    let mut matches=Vec::new();
    let mut unavailable=Vec::new();
    for (preview,channel) in [(false,"Stable"),(true,"Preview")] {
        match fetch_manifest(preview) {
            Ok(manifest) if entry(&manifest,"drmbuildmanager.exe").sha256.eq_ignore_ascii_case(sha256)=>{
                matches.push(serde_json::json!({"channel":channel,"version":manifest.version,"sourceSha":manifest.source_sha}));
            }
            Ok(_)=>{},
            Err(_)=>unavailable.push(channel),
        }
    }
    serde_json::json!({"matches":matches,"unavailable":unavailable})
}
pub(crate) fn sync_studio_profile(folder:&Path,workspace:&Path)->Result<String,String>{
 let root=app_root()?;
 let _lock=try_acquire_update_lock(&root)?;
 let manifest=fetch_manifest(true)?;
 let expected=entry(&manifest,"profile-drmllmstudio.json");
 let stage=folder.join(format!(".profile-{}-{}",std::process::id(),nonce()));
 let result=(||{
 download(&asset_url(true,"profile-drmllmstudio.json")?,&stage,expected.bytes)?;
 if std::fs::metadata(&stage).map_err(|e|e.to_string())?.len()!=expected.bytes||!file_sha256(&stage)?.eq_ignore_ascii_case(&expected.sha256){return Err("Контрольная сумма профиля не совпала".into())}
 let bytes=std::fs::read(&stage).map_err(|e|e.to_string())?;
 let profile:crate::BuildProfile=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
 if profile.repository.as_deref()!=Some("dreamkinRU/drmLLMstudio"){return Err("Чужой профиль".into())}
 let tag=profile.release_tag.as_deref().ok_or("В профиле отсутствует релизный тег")?;
 version_tuple(tag.strip_prefix('v').ok_or("Некорректный тег")?)?;
 let sha=profile.resolve_source_sha(workspace)?;
 let actual=crate::git(workspace,&["rev-parse","--verify","--end-of-options",&format!("refs/tags/{tag}^{{commit}}")])?;
 if actual!=sha{return Err("Тег не соответствует SHA профиля".into())}
 let dest=folder.join("drmllmstudio").join("profile.json");
 if dest.exists(){
 let previous=std::fs::read(&dest).map_err(|e|e.to_string())?;
 if previous==bytes{return Ok(format!("Профиль {tag} актуален"))}
 let old:crate::BuildProfile=serde_json::from_slice(&previous).map_err(|e|e.to_string())?;
 if let Some(old_tag)=old.release_tag.as_deref(){if version_tuple(tag.trim_start_matches('v'))?<version_tuple(old_tag.trim_start_matches('v'))?{return Err("Отклонён устаревший профиль".into())}}
 let archive=folder.join(format!("drmllmstudio-history-{}",crate::build_graph::digest(&previous)));
 std::fs::create_dir_all(&archive).map_err(|e|e.to_string())?;
 let saved=archive.join("profile.json");
 if !saved.exists(){std::fs::write(&saved,&previous).map_err(|e|e.to_string())?;}
 if std::fs::read(&saved).map_err(|e|e.to_string())?!=previous{return Err("Исторический профиль повреждён".into())}
 }
 std::fs::rename(&stage,&dest).map_err(|e|e.to_string())?;
 Ok(format!("Профиль {tag} обновлён"))
 })();
 let _=std::fs::remove_file(stage);
 result
}
fn entry<'a>(manifest:&'a UpdateManifest,asset:&str)->&'a UpdateFile{
    manifest.files.iter().find(|file|file.asset==asset).expect("validated update manifest")
}
fn matches_file(root:&Path,expected:&UpdateFile)->Result<bool,String>{
    let path=root.join(&expected.path);
    let metadata=match std::fs::metadata(&path){
        Ok(value)=>value,
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>return Ok(false),
        Err(error)=>return Err(format!("Проверка {}: {error}",path.display())),
    };
    Ok(metadata.is_file()&&metadata.len()==expected.bytes&&file_sha256(&path)?.eq_ignore_ascii_case(&expected.sha256))
}
fn update_available(root:&Path,manifest:&UpdateManifest)->Result<bool,String>{
    for expected in &manifest.files {if !matches_file(root,expected)?{return Ok(true)}}
    Ok(false)
}
fn stage_update(root:&Path,manifest:&UpdateManifest,preview:bool)->Result<PathBuf,String>{
    let stage=root.join(format!(".app-update-{}-{}",std::process::id(),nonce()));
    std::fs::create_dir(&stage).map_err(|e|format!("Создание staging-каталога: {e}"))?;
    let result=(||{
        for (asset,relative,_) in UPDATE_FILES {
            let expected=entry(manifest,asset);
            if matches_file(root,expected)?{continue}
            let destination=stage.join("new").join(relative);
            download(&asset_url(preview,asset)?,&destination,expected.bytes)?;
            let metadata=std::fs::metadata(&destination).map_err(|e|format!("Проверка загруженного {asset}: {e}"))?;
            if metadata.len()!=expected.bytes{return Err(format!("Размер загруженного {asset} не совпал с manifest"))}
            let actual=file_sha256(&destination)?;
            if !actual.eq_ignore_ascii_case(&expected.sha256){return Err(format!("SHA-256 загруженного {asset} не совпал с manifest"))}
        }
        Ok(())
    })();
    if let Err(error)=result{
        let _=std::fs::remove_dir_all(&stage);
        return Err(error)
    }
    Ok(stage)
}
fn spawn_helper(root:&Path,stage:&Path,manifest:&UpdateManifest)->Result<std::process::Child,String>{
    let logs=root.join("logs");
    std::fs::create_dir_all(&logs).map_err(|e|format!("Создание каталога журналов: {e}"))?;
    let log=logs.join(format!("app-update-{}.log",nonce()));
    let output=std::fs::File::create(&log).map_err(|e|format!("Создание журнала обновления: {e}"))?;
    let errors=output.try_clone().map_err(|e|e.to_string())?;
    let files=UPDATE_FILES.iter().filter(|(_,r,_)|stage.join("new").join(r).is_file()).map(|(_,r,_)|*r).collect::<Vec<_>>();
    if files.is_empty(){return Err("Нет изменённых файлов для установки".into())}
    let hashes:std::collections::BTreeMap<_,_>=manifest.files.iter().filter(|f|files.contains(&f.path.as_str())).map(|f|(f.path.clone(),f.sha256.clone())).collect();
    let files=files.join(";");
    update_helper_command(stage,"install")?
        .env("DBM_UPDATE_ROOT",root)
        .env("DBM_UPDATE_STAGE",stage)
        .env("DBM_UPDATE_PID",std::process::id().to_string())
        .env("DBM_UPDATE_FILES",files)
        .env("DBM_UPDATE_HASHES",serde_json::to_string(&hashes).map_err(|e|e.to_string())?)
        .current_dir(root)
        .stdout(Stdio::from(output))
        .stderr(Stdio::from(errors))
        .spawn()
        .map_err(|e|format!("Запуск helper обновления: {e}"))
}
fn valid_relative_path(value:&str)->bool{
    !value.is_empty()&&value.len()<=260&&value.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'/'|b'-'))&&!value.starts_with('/')&&!value.contains("..")
}
fn allowed_update_path(value:&str)->bool{
    valid_relative_path(value)&&UPDATE_FILES.iter().any(|(_,path,_)|*path==value)
}
fn parse_journal(bytes:&[u8])->Result<UpdateJournal,String>{
    if bytes.len()>65_536{return Err("Journal обновления слишком большой".into())}
    let journal:UpdateJournal=serde_json::from_slice(bytes).map_err(|e|format!("Некорректный journal обновления: {e}"))?;
    if journal.schema_version!=1{return Err("Неподдерживаемая версия journal обновления".into())}
    if !matches!(journal.phase.as_str(),"staging"|"started"|"backup"|"apply"|"committed"|"rolled-back"){return Err("Неизвестная фаза journal обновления".into())}
    if journal.files.len()>UPDATE_FILES.len()||journal.touched.len()>UPDATE_FILES.len(){return Err("Journal обновления перечисляет слишком много файлов".into())}
    for relative in journal.files.iter().chain(journal.touched.iter()).chain(journal.existed.keys()){
        if !allowed_update_path(relative){return Err(format!("Недопустимый путь в journal обновления: {relative}"))}
    }
    if !journal.touched.iter().all(|relative|journal.files.contains(relative)){return Err("Journal обновления трогает неперечисленный файл".into())}
    if !journal.existed.keys().all(|relative|journal.files.contains(relative)){return Err("Journal обновления записывает неперечисленный файл".into())}
    Ok(journal)
}
fn write_journal(stage:&Path,journal:&UpdateJournal)->Result<(),String>{
    let bytes=serde_json::to_vec(journal).map_err(|e|e.to_string())?;
    let path=stage.join("journal.json");
    let mut partial=path.as_os_str().to_os_string();
    partial.push(".part");
    let partial=PathBuf::from(partial);
    {
        use std::io::Write;
        let mut file=std::fs::File::create(&partial).map_err(|e|e.to_string())?;
        file.write_all(&bytes).map_err(|e|e.to_string())?;
        file.sync_all().map_err(|e|format!("Синхронизация journal обновления: {e}"))?;
    }
    std::fs::rename(&partial,&path).map_err(|e|format!("Финализация journal обновления: {e}"))?;
    Ok(())
}
#[cfg(windows)]
fn process_alive(pid:u32)->bool{
    if pid==0{return false}
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess,PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe{
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid){
            Ok(handle)=>{let _=CloseHandle(handle);true}
            Err(_)=>false,
        }
    }
}
#[cfg(not(windows))]
fn process_alive(_pid:u32)->bool{false}
#[cfg(windows)]
struct UpdateLock {
    // Keep the file handle alive for the lifetime of the exclusive lock.
    _file: std::fs::File,
}
#[cfg(windows)]
fn try_acquire_update_lock(root:&Path)->Result<UpdateLock,String>{
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .share_mode(0)
        .open(root.join(".app-update.lock"))
        .map(|file| UpdateLock { _file: file })
        .map_err(|_|"Другое обновление приложения уже выполняется".to_string())
}
#[cfg(not(windows))]
struct UpdateLock;
#[cfg(not(windows))]
fn try_acquire_update_lock(_root:&Path)->Result<UpdateLock,String>{Ok(UpdateLock)}
fn acquire_update_lock(root:&Path,timeout:Duration)->Result<UpdateLock,String>{
    let start=Instant::now();
    loop{
        match try_acquire_update_lock(root){
            Ok(lock)=>return Ok(lock),
            Err(error)=>{
                if start.elapsed()>=timeout{return Err(format!("Ожидание блокировки обновления истекло: {error}"))}
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}
#[derive(Debug,PartialEq)]
enum StageVerdict{Clean,Skip,Rollback,Quarantine}
struct StageAssessment{verdict:StageVerdict,journal:Option<UpdateJournal>}
fn ready_marker_valid(stage:&Path)->bool{
    std::fs::read(stage.join("ready.txt")).map(|bytes|bytes==b"ready").unwrap_or(false)
}
fn assess_stage(stage:&Path)->StageAssessment{
    let bytes=match std::fs::read(stage.join("journal.json")){
        Ok(bytes)=>bytes,
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>return StageAssessment{verdict:StageVerdict::Clean,journal:None},
        Err(_)=>return StageAssessment{verdict:StageVerdict::Quarantine,journal:None},
    };
    let journal=match parse_journal(&bytes){
        Ok(journal)=>journal,
        Err(_)=>return StageAssessment{verdict:StageVerdict::Quarantine,journal:None},
    };
    let recovery_alive=std::fs::read_to_string(stage.join("recovery-owner")).ok().and_then(|v|v.trim().parse::<u32>().ok()).map(process_alive).unwrap_or(false);
    let verdict=if recovery_alive{StageVerdict::Skip}else if matches!(journal.phase.as_str(),"committed"|"rolled-back")||ready_marker_valid(stage){
        StageVerdict::Clean
    }else{
        match journal.phase.as_str(){
            "staging"=>if journal.helper_pid!=0&&process_alive(journal.helper_pid){StageVerdict::Skip}else{StageVerdict::Clean},
            "started"|"backup"|"apply"=>if journal.touched.is_empty(){StageVerdict::Clean}else{StageVerdict::Rollback},
            _=>StageVerdict::Quarantine,
        }
    };
    StageAssessment{verdict,journal:Some(journal)}
}
fn update_stages(root:&Path)->Result<Vec<PathBuf>,String>{
    let mut stages=Vec::new();
    for entry in std::fs::read_dir(root).map_err(|e|format!("Чтение каталога приложения: {e}"))?{
        let entry=entry.map_err(|e|e.to_string())?;
        let name=entry.file_name();
        let name=name.to_string_lossy();
        if name.starts_with(".app-update-")&&entry.file_type().map(|t|t.is_dir()).unwrap_or(false){
            if name.ends_with(".quarantine"){return Err(format!("Обнаружен карантин обновления: {name}. Требуется восстановление."))}
            stages.push(entry.path());
        }
    }
    stages.sort();
    Ok(stages)
}
fn remove_stage_leftovers(root:&Path,journal:Option<&UpdateJournal>){
    if let Some(journal)=journal{
        for relative in journal.files.iter().chain(journal.touched.iter()){
            if !valid_relative_path(relative){continue}
            for suffix in [".new",".restore"]{
                let mut pending=root.join(relative).into_os_string();
                pending.push(suffix);
                let pending=PathBuf::from(pending);
                if pending.is_file(){let _=std::fs::remove_file(&pending);}
            }
        }
    }
}
fn clean_stage(root:&Path,stage:&Path,journal:Option<&UpdateJournal>)->Result<(),String>{
    remove_stage_leftovers(root,journal);
    std::fs::remove_dir_all(stage).map_err(|e|format!("Удаление staging-каталога {}: {e}",stage.display()))
}
fn quarantine_stage(stage:&Path)->Result<(),String>{
    let name=stage.file_name().ok_or("Staging-каталог без имени")?.to_string_lossy().to_string();
    let target=stage.with_file_name(format!("{name}.quarantine"));
    std::fs::rename(stage,&target).map_err(|e|format!("Карантин staging-каталога {}: {e}",stage.display()))
}
fn spawn_rollback_helper(root:&Path,stage:&Path)->Result<(),String>{
    let logs=root.join("logs");
    std::fs::create_dir_all(&logs).map_err(|e|format!("Создание каталога журналов: {e}"))?;
    let log=logs.join(format!("app-update-recovery-{}.log",nonce()));
    let output=std::fs::File::create(&log).map_err(|e|format!("Создание журнала восстановления: {e}"))?;
    let errors=output.try_clone().map_err(|e|e.to_string())?;
    let mut child=update_helper_command(stage,"rollback")?
        .env("DBM_UPDATE_ROOT",root)
        .env("DBM_UPDATE_STAGE",stage)
        .current_dir(root)
        .stdout(Stdio::from(output))
        .stderr(Stdio::from(errors))
        .spawn()
        .map_err(|e|format!("Запуск helper восстановления: {e}"))?;
    let reservation=(|| -> std::io::Result<()> {
        use std::io::Write;
        let mut file=std::fs::File::create(stage.join("recovery-owner"))?;
        write!(file,"{}",child.id())?;
        file.sync_all()
    })();
    if let Err(e)=reservation{let _=child.kill();let _=child.wait();return Err(format!("Резервирование восстановления: {e}"))}
    Ok(())
}
enum RecoveryOutcome{None,HelperSpawned}
fn recover_interrupted_update(root:&Path,lock_timeout:Duration)->Result<RecoveryOutcome,String>{
    if update_stages(root)?.is_empty(){return Ok(RecoveryOutcome::None)}
    let start=Instant::now();
    loop{
        let lock=acquire_update_lock(root,lock_timeout)?;
        let mut wait_for_helper=false;
        for stage in update_stages(root)?{
            let assessment=assess_stage(&stage);
            match assessment.verdict{
                StageVerdict::Clean=>clean_stage(root,&stage,assessment.journal.as_ref())?,
                StageVerdict::Skip=>wait_for_helper=true,
                StageVerdict::Quarantine=>{
                    quarantine_stage(&stage)?;
                    return Err("Повреждён journal обновления; запуск заблокирован, данные сохранены в карантине".into())
                },
                StageVerdict::Rollback=>{
                    spawn_rollback_helper(root,&stage)?;
                    return Ok(RecoveryOutcome::HelperSpawned)
                }
            }
        }
        drop(lock);
        if !wait_for_helper{return Ok(RecoveryOutcome::None)}
        // A live helper owns the transaction; wait for it instead of starting on half-updated files.
        if start.elapsed()>=lock_timeout{return Err("Обновление приложения не завершилось вовремя".into())}
        std::thread::sleep(Duration::from_millis(500));
    }
}
pub(crate) enum BootGuard{Continue,Exit(i32)}
pub(crate) fn boot_guard()->BootGuard{
    // An instance launched by the update helper is part of the running transaction.
    if std::env::var_os("DBM_UPDATE_HEALTH_FILE").is_some(){return BootGuard::Continue}
    let ci=std::env::var("CI").as_deref()==Ok("true");
    let ci_root=if ci{std::env::var_os("DBM_CI_UPDATE_RECOVERY_ROOT").map(PathBuf::from)}else{None};
    let root=match &ci_root{
        Some(root)=>root.clone(),
        None=>match app_root(){Ok(root)=>root,Err(_)=>return BootGuard::Continue},
    };
    let timeout=if ci{
        std::env::var("DBM_CI_UPDATE_LOCK_TIMEOUT_MS").ok().and_then(|v|v.parse::<u64>().ok()).map(Duration::from_millis).unwrap_or(Duration::from_secs(300))
    }else{
        Duration::from_secs(300)
    };
    let evidence=if ci{std::env::var_os("DBM_CI_UPDATE_RECOVERY_EVIDENCE").map(PathBuf::from)}else{None};
    let outcome=recover_interrupted_update(&root,timeout);
    if let Some(path)=&evidence{
        let text=match &outcome{
            Ok(RecoveryOutcome::None)=>"none".to_string(),
            Ok(RecoveryOutcome::HelperSpawned)=>"helper-spawned".to_string(),
            Err(error)=>format!("error:{error}"),
        };
        let _=std::fs::write(path,text);
    }
    match outcome{
        Ok(RecoveryOutcome::None)=>if ci_root.is_some(){BootGuard::Exit(0)}else{BootGuard::Continue},
        Ok(RecoveryOutcome::HelperSpawned)=>BootGuard::Exit(0),
        Err(error)=>{
            let logs=root.join("logs");
            if std::fs::create_dir_all(&logs).is_ok(){
                let _=std::fs::write(logs.join(format!("app-update-recovery-{}.log",nonce())),format!("{error}\n"));
            }
            BootGuard::Exit(3)
        }
    }
}

fn ensure_public_update_allowed(dev_session:bool)->Result<(),String>{
    if dev_session{return Err("Публичное обновление недоступно в DEV-сессии. Используйте обновление DEV или явно вернитесь в Stable.".into())}
    Ok(())
}

#[tauri::command]
pub(crate) async fn check_app_update(dev:State<'_,crate::dev_mode::DevState>,preview:bool)->Result<AppUpdateCheck,String>{
    ensure_public_update_allowed(std::env::var_os("DBM_DEV_SESSION").is_some() || dev.active())?;
    if std::env::var("DBM_OFFLINE").as_deref()==Ok("1"){return Err("Проверка каналов отключена в автономном режиме".into())}
    tauri::async_runtime::spawn_blocking(move||{
        let current=env!("CARGO_PKG_VERSION");
        let selection=resolve_check_manifest(preview,current,fetch_manifest)?;
        let root=app_root()?;
        let manifest=selection.manifest;
        let newer_installed=older_than(&manifest,current)?;
        let available=!newer_installed && update_available(&root,&manifest)?;
        let stable_repair=match selection.stable_alternative{
            Some(stable) if update_available(&root,&stable)?=>{
                let id=manifest_id(&stable)?;
                Some(UpdateOffer{version:stable.version,source_sha:stable.source_sha,manifest_id:id})
            },
            _=>None,
        };
        let manifest_id=manifest_id(&manifest)?;
        Ok(AppUpdateCheck{available,current_version:current.into(),version:manifest.version,source_sha:manifest.source_sha,manifest_id,preview:selection.preview,newer_installed,stable_version:selection.stable_version,preview_check_error:selection.preview_check_error,stable_repair})
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub(crate) async fn install_app_update(app:AppHandle,state:State<'_,AppState>,dev:State<'_,crate::dev_mode::DevState>,confirmed:bool,expected_source_sha:String,expected_manifest_id:String,preview:bool)->Result<AppUpdateInstall,String>{
    ensure_public_update_allowed(std::env::var_os("DBM_DEV_SESSION").is_some() || dev.active())?;
    if !confirmed{return Err("Требуется подтверждение обновления приложения".into())}
    if !valid_source_sha(&expected_source_sha)||!valid_sha(&expected_manifest_id){return Err("Некорректный ожидаемый SHA обновления".into())}
    let shared=state.0.clone();
    {
        let mut job=shared.lock().map_err(|e|e.to_string())?;
        ensure_public_update_allowed(dev.active())?;
        if job.running{return Err("Дождитесь завершения сборки".into())}
        if job.updating{return Err("Обновление приложения уже выполняется".into())}
        job.updating=true;
    }
    let worker=shared.clone();
    let result=tauri::async_runtime::spawn_blocking(move||->Result<AppUpdateInstall,String>{
        update_trace(&format!("install phase=start preview={preview}"));
        let manifest=fetch_manifest(preview)?;
        check_version(&manifest)?;
        if !manifest.source_sha.eq_ignore_ascii_case(&expected_source_sha)||manifest_id(&manifest)?!=expected_manifest_id{
            return Err("Канал обновления изменился. Повторите проверку.".into())
        }
        let root=app_root()?;
        let lock=try_acquire_update_lock(&root)?;
        if !update_available(&root,&manifest)?{
            return Ok(AppUpdateInstall{started:false,version:manifest.version,source_sha:manifest.source_sha})
        }
        let stage=stage_update(&root,&manifest,preview)?;
        let files=UPDATE_FILES.iter().filter(|(_,r,_)|stage.join("new").join(r).is_file()).map(|(_,r,_)|r.to_string()).collect::<Vec<_>>();
        let journal=UpdateJournal{schema_version:1,phase:"staging".into(),owner_pid:std::process::id(),helper_pid:0,files,touched:Vec::new(),existed:Default::default()};
        if let Err(error)=write_journal(&stage,&journal){
            let _=std::fs::remove_dir_all(&stage);
            return Err(error)
        }
        let mut child=match spawn_helper(&root,&stage,&manifest){
            Ok(child)=>child,
            Err(error)=>{
                let _=std::fs::remove_dir_all(&stage);
                return Err(error)
            }
        };
        let journal=UpdateJournal{helper_pid:child.id(),..journal};
        if let Err(error)=write_journal(&stage,&journal){
            let _=child.kill();
            let _=std::fs::remove_dir_all(&stage);
            return Err(error)
        }
        update_trace("install phase=helper-handoff");
        drop(lock);
        app.exit(0);
        Ok(AppUpdateInstall{started:true,version:manifest.version,source_sha:manifest.source_sha})
    }).await.map_err(|e|e.to_string());
    match result{
        Ok(Ok(value))=>{
            if !value.started{if let Ok(mut job)=worker.lock(){job.updating=false;}}
            Ok(value)
        }
        Ok(Err(error))=>{
            update_trace("install phase=failed");
            if let Ok(mut job)=worker.lock(){job.updating=false;}
            Err(error)
        }
        Err(error)=>{
            if let Ok(mut job)=worker.lock(){job.updating=false;}
            Err(error)
        }
    }
}

#[tauri::command]
pub(crate) fn update_boot_ready()->Result<(),String>{
    if let Some(path)=std::env::var_os("DBM_UPDATE_HEALTH_FILE"){
        let path=PathBuf::from(path);
        let root=app_root()?;
        // The helper creates the marker only within its unique staging directory.
        let parent=path.parent().ok_or("Invalid update marker")?;
        if parent.parent()!=Some(root.as_path()) || !parent.file_name().is_some_and(|p|p.to_string_lossy().starts_with(".app-update-")) || path.file_name().and_then(|v|v.to_str())!=Some("ready.txt"){
            return Err("Invalid update health marker".into())
        }
        std::fs::write(path,b"ready").map_err(|e|e.to_string())?;
    }
    if let Some(path)=std::env::var_os("DBM_DEV_HEALTH_FILE"){
        let path=PathBuf::from(path);
        let root=std::env::var_os("DBM_DEV_HEALTH_ROOT").map(PathBuf::from).ok_or("Invalid DEV health root")?;
        crate::dev_mode::publish_dev_health(&path,&root,std::env::var_os("DBM_DEV_SESSION").is_some())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    fn valid()->Vec<u8>{
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion":1,
            "version":"0.1.0",
            "sourceSha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "files":[
                {"asset":"drmbuildmanager.exe","path":"drmbuildmanager.exe","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","bytes":123},
                {"asset":"profile-drmbuildmanager.json","path":"profiles/drmbuildmanager/profile.json","sha256":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc","bytes":456},
                {"asset":"profile-drmllmstudio.json","path":"profiles/drmllmstudio/profile.json","sha256":"dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd","bytes":789}
            ]
        })).unwrap()
    }
    #[test]
    fn helper_mode_is_explicit_and_never_inherits_recovery_health(){
        let stage=std::env::temp_dir().join(format!("dbm-mode-{}-{}",std::process::id(),nonce()));
        std::fs::create_dir(&stage).unwrap();
        for mode in ["install","rollback"] {
            let command=update_helper_command(&stage,mode).unwrap();
            let env=command.get_envs().collect::<std::collections::BTreeMap<_,_>>();
            assert_eq!(env.get(std::ffi::OsStr::new("DBM_UPDATE_MODE")),Some(&Some(std::ffi::OsStr::new(mode))));
            assert_eq!(env.get(std::ffi::OsStr::new("DBM_UPDATE_HEALTH_FILE")),Some(&None));
        }
        std::fs::remove_dir_all(stage).unwrap();
    }
    #[test]
    fn public_update_rejects_dev_session(){
        assert!(ensure_public_update_allowed(true).is_err());
        assert!(ensure_public_update_allowed(false).is_ok());
    }
    #[test]
    fn accepts_exact_update_manifest(){
        let manifest=parse_manifest(&valid()).unwrap();
        assert_eq!(manifest.version,"0.1.0");
        assert_eq!(manifest.files.len(),3);
    }
    #[test]
    fn rejects_paths_outside_fixed_payload(){
        let mut value:serde_json::Value=serde_json::from_slice(&valid()).unwrap();
        value["files"][1]["path"]=serde_json::json!("../settings.json");
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());
    }
    #[test]
    fn rejects_unknown_or_duplicate_assets(){
        let mut value:serde_json::Value=serde_json::from_slice(&valid()).unwrap();
        value["files"][0]["asset"]=serde_json::json!("other.exe");
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());
        let mut value:serde_json::Value=serde_json::from_slice(&valid()).unwrap();
        value["files"][1]["asset"]=serde_json::json!("drmbuildmanager.exe");
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());
    }
    #[test]
    fn rejects_invalid_hashes_sizes_and_versions(){
        for (pointer,value) in [("/files/0/sha256",serde_json::json!("bad")),("/files/0/bytes",serde_json::json!(0)),("/sourceSha",serde_json::json!("main")),("/version",serde_json::json!("../../escape"))]{
            let mut manifest:serde_json::Value=serde_json::from_slice(&valid()).unwrap();
            manifest.pointer_mut(pointer).map(|slot|*slot=value);
            assert!(parse_manifest(&serde_json::to_vec(&manifest).unwrap()).is_err(),"accepted {pointer}");
        }
    }
    #[test]
    #[cfg(windows)]
    fn downloads_update_manifest_through_windows_powershell(){
        let path=std::env::temp_dir().join(format!("dbm-update-network-{}-{}.json",std::process::id(),nonce()));
        let result=download(&asset_url(false,"update.json").unwrap(),&path,65_536);
        if let Err(error)=&result{panic!("{error}")}
        let bytes=std::fs::read(&path).unwrap();
        let manifest=parse_manifest(&bytes).unwrap();
        assert_eq!(manifest.files.len(),3);
        let _=std::fs::remove_file(path);
    }
    #[test]
    fn rejects_downgrade_and_binds_manifest_contents(){
        let mut m=parse_manifest(&valid()).unwrap();
        assert!(check_version(&m).is_err());
        let id=manifest_id(&m).unwrap();
        m.files[0].sha256="e".repeat(64);
        assert_ne!(id,manifest_id(&m).unwrap());
    }
    fn at_version(version:&str)->UpdateManifest{
        let mut m=parse_manifest(&valid()).unwrap();
        m.version=version.into();
        m
    }
    #[test]
    fn stable_current_discovers_newer_preview_without_changing_preference(){
        let mut visits=Vec::new();
        let choice=resolve_check_manifest(false,"0.1.25",|preview|{
            visits.push(preview);
            Ok(at_version(if preview{"0.1.26"}else{"0.1.25"}))
        }).unwrap();
        assert_eq!(visits,vec![false,true]);
        assert!(choice.preview);
        assert_eq!(choice.manifest.version,"0.1.26");
        assert_eq!(choice.stable_version.as_deref(),Some("0.1.25"));
        assert_eq!(choice.stable_alternative.unwrap().version,"0.1.25");
    }
    #[test]
    fn newer_stable_takes_priority_without_fetching_preview(){
        let choice=resolve_check_manifest(false,"0.1.25",|preview|{
            assert!(!preview);
            Ok(at_version("0.1.26"))
        }).unwrap();
        assert!(!choice.preview);
        assert_eq!(choice.manifest.version,"0.1.26");
    }
    #[test]
    fn stable_current_never_offers_equal_or_older_preview(){
        for value in ["0.1.25","0.1.24"]{
            let choice=resolve_check_manifest(false,"0.1.25",|preview|Ok(at_version(if preview{value}else{"0.1.25"}))).unwrap();
            assert!(!choice.preview);
            assert_eq!(choice.manifest.version,"0.1.25");
            assert!(choice.stable_alternative.is_none());
            assert!(choice.preview_check_error.is_none());
        }
    }
    #[test]
    fn optional_preview_failure_is_not_reported_as_successful_channel_check(){
        let choice=resolve_check_manifest(false,"0.1.25",|preview|if preview{Err("offline".into())}else{Ok(at_version("0.1.25"))}).unwrap();
        assert!(!choice.preview);
        assert_eq!(choice.preview_check_error.as_deref(),Some("offline"));
        assert_eq!(choice.manifest.version,"0.1.25");
    }
    #[test]
    fn stable_behind_installed_offers_preview_only_when_needed(){
        let mut visits=Vec::new();
        let choice=resolve_check_manifest(false,"0.1.3",|preview|{
            visits.push(preview);
            Ok(at_version(if preview{"0.1.4"}else{"0.1.2"}))
        }).unwrap();
        assert_eq!(visits,vec![false,true]);
        assert!(choice.preview && !older_than(&choice.manifest,"0.1.3").unwrap());
        assert!(choice.stable_alternative.is_none());
        let equal=resolve_check_manifest(false,"0.1.4",|preview|Ok(at_version(if preview{"0.1.4"}else{"0.1.3"}))).unwrap();
        assert!(equal.preview && !older_than(&equal.manifest,"0.1.4").unwrap());
    }
    #[test]
    fn preview_choice_and_downgrade_protection_are_preserved(){
        let choice=resolve_check_manifest(true,"0.1.4",|preview|{
            assert!(preview);
            Ok(at_version("0.1.3"))
        }).unwrap();
        assert!(choice.preview && older_than(&choice.manifest,"0.1.4").unwrap());
        assert!(check_version(&choice.manifest).is_err());
        let choice=resolve_check_manifest(false,"0.1.4",|preview|Ok(at_version(if preview{"0.1.3"}else{"0.1.2"}))).unwrap();
        assert!(choice.preview && older_than(&choice.manifest,"0.1.4").unwrap());
        let error=resolve_check_manifest(false,"0.1.3",|preview|if preview{Err("offline".into())}else{Ok(at_version("0.1.2"))}).err().unwrap();
        assert!(error.contains("Stable v0.1.2") && error.contains("offline"));
    }
    #[test]
    fn update_url_is_fixed_and_asset_names_are_confined(){
        assert_eq!(asset_url(false,"update.json").unwrap(),format!("{UPDATE_BASE}update.json"));
        assert!(asset_url(false,"../update.json").is_err());
        assert!(asset_url(false,"https://example.invalid/update.json").is_err());
        assert!(download("https://example.invalid/update.json",Path::new("unused"),1024).is_err());
    }
    fn journal_bytes(phase:&str,touched:&[&str])->Vec<u8>{
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion":1,
            "phase":phase,
            "ownerPid":1,
            "helperPid":0,
            "files":["drmbuildmanager.exe","profiles/drmbuildmanager/profile.json","profiles/drmllmstudio/profile.json"],
            "touched":touched,
            "existed":{"drmbuildmanager.exe":true,"profiles/drmbuildmanager/profile.json":true,"profiles/drmllmstudio/profile.json":true}
        })).unwrap()
    }
    fn stage_fixture(name:&str)->PathBuf{
        let dir=std::env::temp_dir().join(format!("dbm-journal-{}-{}",name,std::process::id()));
        let _=std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    #[test]
    fn parses_journal_and_tolerates_powershell_json_shapes(){
        let journal=parse_journal(&journal_bytes("apply",&["drmbuildmanager.exe"])).unwrap();
        assert_eq!(journal.phase,"apply");
        assert_eq!(journal.touched,vec!["drmbuildmanager.exe".to_string()]);
        assert_eq!(journal.existed.len(),3);
        let mut value:serde_json::Value=serde_json::from_slice(&journal_bytes("apply",&["drmbuildmanager.exe"])).unwrap();
        value["touched"]=serde_json::json!("drmbuildmanager.exe");
        value["existed"]=serde_json::json!(null);
        value["ownerPid"]=serde_json::json!(null);
        value["helperPid"]=serde_json::json!(null);
        let journal=parse_journal(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(journal.touched,vec!["drmbuildmanager.exe".to_string()]);
        assert!(journal.existed.is_empty());
        assert_eq!(journal.owner_pid,0);
        assert_eq!(journal.helper_pid,0);
    }
    #[test]
    fn rejects_invalid_journals(){
        for (pointer,rejected) in [
            ("/schemaVersion",serde_json::json!(2)),
            ("/phase",serde_json::json!("bogus")),
            ("/touched",serde_json::json!(["../settings.json"])),
            ("/touched",serde_json::json!(["settings.json"])),
            ("/files",serde_json::json!(["drmbuildmanager.exe","profiles/drmbuildmanager/profile.json","profiles/drmllmstudio/profile.json","extra.exe"])),
        ]{
            let mut value:serde_json::Value=serde_json::from_slice(&journal_bytes("apply",&["drmbuildmanager.exe"])).unwrap();
            value.pointer_mut(pointer).map(|slot|*slot=rejected);
            assert!(parse_journal(&serde_json::to_vec(&value).unwrap()).is_err(),"accepted {pointer}");
        }
        let mut value:serde_json::Value=serde_json::from_slice(&journal_bytes("apply",&["drmbuildmanager.exe"])).unwrap();
        value["touched"]=serde_json::json!(["profiles/drmllmstudio/profile.json"]);
        value["files"]=serde_json::json!(["drmbuildmanager.exe"]);
        assert!(parse_journal(&serde_json::to_vec(&value).unwrap()).is_err());
        assert!(parse_journal(&vec![b'x';70_000]).is_err());
    }
    #[test]
    fn journal_roundtrip_through_atomic_write(){
        let stage=stage_fixture("roundtrip");
        let journal=UpdateJournal{schema_version:1,phase:"staging".into(),owner_pid:std::process::id(),helper_pid:0,files:vec!["drmbuildmanager.exe".into()],touched:Vec::new(),existed:Default::default()};
        write_journal(&stage,&journal).unwrap();
        assert!(!stage.join("journal.json.part").exists());
        let parsed=parse_journal(&std::fs::read(stage.join("journal.json")).unwrap()).unwrap();
        assert_eq!(parsed.phase,"staging");
        assert_eq!(parsed.owner_pid,std::process::id());
        assert_eq!(parsed.files,vec!["drmbuildmanager.exe".to_string()]);
        let _=std::fs::remove_dir_all(&stage);
    }
    #[test]
    fn assesses_interrupted_update_stages(){
        let stage=stage_fixture("assess");
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        std::fs::write(stage.join("journal.json"),b"{not json").unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Quarantine);
        std::fs::write(stage.join("journal.json"),journal_bytes("committed",&["drmbuildmanager.exe"])).unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        std::fs::write(stage.join("journal.json"),journal_bytes("rolled-back",&["drmbuildmanager.exe"])).unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        std::fs::write(stage.join("journal.json"),journal_bytes("apply",&["drmbuildmanager.exe"])).unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Rollback);
        std::fs::write(stage.join("ready.txt"),b"ready").unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        std::fs::write(stage.join("ready.txt"),b"not-ready").unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Rollback);
        let _=std::fs::remove_dir_all(&stage);
    }
    #[test]
    fn assesses_staging_started_and_backup_phases(){
        let stage=stage_fixture("phases");
        std::fs::write(stage.join("journal.json"),journal_bytes("staging",&[])).unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        let mut value:serde_json::Value=serde_json::from_slice(&journal_bytes("staging",&[])).unwrap();
        value["helperPid"]=serde_json::json!(99999999u32);
        std::fs::write(stage.join("journal.json"),serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        value["helperPid"]=serde_json::json!(std::process::id());
        std::fs::write(stage.join("journal.json"),serde_json::to_vec(&value).unwrap()).unwrap();
        #[cfg(windows)]
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Skip);
        #[cfg(not(windows))]
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        for phase in ["started","backup"]{
            std::fs::write(stage.join("journal.json"),journal_bytes(phase,&[])).unwrap();
            assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean,"{phase}");
        }
        std::fs::write(stage.join("journal.json"),journal_bytes("apply",&[])).unwrap();
        assert_eq!(assess_stage(&stage).verdict,StageVerdict::Clean);
        let _=std::fs::remove_dir_all(&stage);
    }
    #[test]
    fn recovery_cleans_and_quarantines_without_helper(){
        let root=stage_fixture("recovery");
        let clean=root.join(".app-update-clean");
        std::fs::create_dir_all(&clean).unwrap();
        std::fs::write(clean.join("journal.json"),journal_bytes("committed",&[])).unwrap();
        std::fs::write(root.join("drmbuildmanager.exe.new"),b"pending").unwrap();
        let corrupt=root.join(".app-update-corrupt");
        std::fs::create_dir_all(&corrupt).unwrap();
        std::fs::write(corrupt.join("journal.json"),b"garbage").unwrap();
        assert!(recover_interrupted_update(&root,Duration::from_secs(5)).is_err());
        assert!(recover_interrupted_update(&root,Duration::from_secs(5)).is_err());
        assert!(!clean.exists());
        assert!(!corrupt.exists());
        assert!(root.join(".app-update-corrupt.quarantine").is_dir());
        assert!(!root.join("drmbuildmanager.exe.new").exists());
        let _=std::fs::remove_dir_all(&root);
    }
    #[test]
    #[cfg(windows)]
    fn update_lock_is_exclusive(){
        let root=stage_fixture("lock");
        let first=try_acquire_update_lock(&root).unwrap();
        assert!(try_acquire_update_lock(&root).is_err());
        drop(first);
        let _second=try_acquire_update_lock(&root).unwrap();
        let _=std::fs::remove_dir_all(&root);
    }
}
