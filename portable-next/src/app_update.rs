use crate::{external_path,file_sha256,AppState};
use serde::{Deserialize,Serialize};
use std::{io::Read,path::{Path,PathBuf},process::{Command,Stdio},time::{Duration,SystemTime,UNIX_EPOCH}};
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
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct AppUpdateCheck { available:bool, current_version:String, version:String, source_sha:String, manifest_id:String, preview:bool, newer_installed:bool }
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
fn asset_url(preview:bool,asset:&str)->Result<String,String>{
    if asset.is_empty()||asset.len()>128||!asset.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-')){
        return Err("Недопустимое имя файла обновления".into())
    }
    Ok(format!("{}{asset}",base(preview)))
}
fn http_error(error:&reqwest::Error)->String{
    let mut message=format!("{error}");
    let mut source=std::error::Error::source(error);
    while let Some(cause)=source{
        message.push_str(&format!("; причина: {cause}"));
        source=cause.source();
    }
    if let Some(status)=error.status(){message.push_str(&format!("; HTTP {status}"))}
    if let Some(url)=error.url(){message.push_str(&format!("; URL {url}"))}
    message.chars().take(4000).collect()
}
#[cfg(windows)]
fn download_with_curl(url:&str,partial:&Path,max_bytes:u64)->Result<(),String>{
    let mut command=Command::new("curl.exe");
    command
        .args(["-fsSL","--proto","=https","--tlsv1.2","--connect-timeout","20","--max-time","120","--retry","2","--max-filesize"])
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
        return Err(format!("curl.exe завершился с кодом {}: {}",output.status,get_output_tail(&output)))
    }
    Ok(())
}
#[cfg(windows)]
fn get_output_tail(output:&std::process::Output)->String{
    let stderr=String::from_utf8_lossy(&output.stderr);
    let stdout=String::from_utf8_lossy(&output.stdout);
    format!("{}{}",stderr.trim(),stdout.trim()).chars().rev().take(2000).collect::<String>().chars().rev().collect()
}
fn download_with_reqwest(url:&str,partial:&Path,max_bytes:u64)->Result<(),String>{
    let client=reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::custom(|attempt|{
            if attempt.url().scheme()!="https"{attempt.error("Отклонён не-HTTPS redirect")}else if attempt.previous().len()>=5{attempt.error("Слишком много redirects")}else{attempt.follow()}
        }))
        .user_agent(concat!("drmBuildManager/",env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e|format!("Загрузка {url}: {}",http_error(&e)))?;
    let response=client.get(url).send().map_err(|e|format!("Загрузка {url}: {}",http_error(&e)))?;
    let status=response.status();
    if !status.is_success(){return Err(format!("Загрузка {url}: HTTP {status} ({})",response.url()))}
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
    let result=download_with_reqwest(url,&partial,max_bytes);
    #[cfg(windows)]
    let result=match result{
        Ok(())=>Ok(()),
        Err(reqwest_error)=>{
            let _=std::fs::remove_file(&partial);
            match download_with_curl(url,&partial,max_bytes){
                Ok(())=>Ok(()),
                Err(curl_error)=>Err(format!("{reqwest_error}; fallback curl.exe: {curl_error}")),
            }
        }
    };
    if let Err(error)=result{
        let _=std::fs::remove_file(&partial);
        return Err(error)
    }
    std::fs::rename(&partial,destination).map_err(|e|format!("Финализация {}: {e}",destination.display()))?;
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
// Stable users stay on Stable unless its version trails the installed build.
// A newer/equal Preview is then offered, never installed without explicit consent.
fn resolve_check_manifest(preview:bool,current:&str,mut fetch:impl FnMut(bool)->Result<UpdateManifest,String>)->Result<(UpdateManifest,bool),String>{
    let manifest=fetch(preview)?;
    if !preview && older_than(&manifest,current)? {
        let stable_version=manifest.version.clone();
        let candidate=fetch(true).map_err(|error|format!("Установлена v{current}, Stable v{stable_version} старее. Не удалось проверить Preview: {error}"))?;
        // Never allow an older Preview to supersede the installed build either.
        older_than(&candidate,current)?;
        return Ok((candidate,true))
    }
    Ok((manifest,preview))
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
fn spawn_helper(root:&Path,stage:&Path,manifest:&UpdateManifest)->Result<(),String>{
    let logs=root.join("logs");
    std::fs::create_dir_all(&logs).map_err(|e|format!("Создание каталога журналов: {e}"))?;
    let log=logs.join(format!("app-update-{}.log",nonce()));
    let output=std::fs::File::create(&log).map_err(|e|format!("Создание журнала обновления: {e}"))?;
    let errors=output.try_clone().map_err(|e|e.to_string())?;
    let files=UPDATE_FILES.iter().filter(|(_,r,_)|stage.join("new").join(r).is_file()).map(|(_,r,_)|*r).collect::<Vec<_>>();
    if files.is_empty(){return Err("Нет изменённых файлов для установки".into())}
    let hashes:std::collections::BTreeMap<_,_>=manifest.files.iter().filter(|f|files.contains(&f.path.as_str())).map(|f|(f.path.clone(),f.sha256.clone())).collect();
    let files=files.join(";");
    powershell(INSTALL_SCRIPT)
        .env("DBM_UPDATE_ROOT",root)
        .env("DBM_UPDATE_STAGE",stage)
        .env("DBM_UPDATE_PID",std::process::id().to_string())
        .env("DBM_UPDATE_FILES",files)
        .env("DBM_UPDATE_HASHES",serde_json::to_string(&hashes).map_err(|e|e.to_string())?)
        .current_dir(root)
        .stdout(Stdio::from(output))
        .stderr(Stdio::from(errors))
        .spawn()
        .map_err(|e|format!("Запуск helper обновления: {e}"))?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn check_app_update(preview:bool)->Result<AppUpdateCheck,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let current=env!("CARGO_PKG_VERSION");
        let (manifest,preview)=resolve_check_manifest(preview,current,fetch_manifest)?;
        let newer_installed=older_than(&manifest,current)?;
        let available=!newer_installed && update_available(&app_root()?,&manifest)?;
        let manifest_id=manifest_id(&manifest)?;
        Ok(AppUpdateCheck{available,current_version:current.into(),version:manifest.version,source_sha:manifest.source_sha,manifest_id,preview,newer_installed})
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub(crate) async fn install_app_update(app:AppHandle,state:State<'_,AppState>,confirmed:bool,expected_source_sha:String,expected_manifest_id:String,preview:bool)->Result<AppUpdateInstall,String>{
    if !confirmed{return Err("Требуется подтверждение обновления приложения".into())}
    if !valid_source_sha(&expected_source_sha)||!valid_sha(&expected_manifest_id){return Err("Некорректный ожидаемый SHA обновления".into())}
    let shared=state.0.clone();
    {
        let mut job=shared.lock().map_err(|e|e.to_string())?;
        if job.running{return Err("Дождитесь завершения сборки".into())}
        if job.updating{return Err("Обновление приложения уже выполняется".into())}
        job.updating=true;
    }
    let worker=shared.clone();
    let result=tauri::async_runtime::spawn_blocking(move||->Result<AppUpdateInstall,String>{
        let manifest=fetch_manifest(preview)?;
        check_version(&manifest)?;
        if !manifest.source_sha.eq_ignore_ascii_case(&expected_source_sha)||manifest_id(&manifest)?!=expected_manifest_id{
            return Err("Канал обновления изменился. Повторите проверку.".into())
        }
        let root=app_root()?;
        if !update_available(&root,&manifest)?{
            return Ok(AppUpdateInstall{started:false,version:manifest.version,source_sha:manifest.source_sha})
        }
        let stage=stage_update(&root,&manifest,preview)?;
        if let Err(error)=spawn_helper(&root,&stage,&manifest){
            let _=std::fs::remove_dir_all(stage);
            return Err(error)
        }
        app.exit(0);
        Ok(AppUpdateInstall{started:true,version:manifest.version,source_sha:manifest.source_sha})
    }).await.map_err(|e|e.to_string());
    match result{
        Ok(Ok(value))=>{
            if !value.started{if let Ok(mut job)=worker.lock(){job.updating=false;}}
            Ok(value)
        }
        Ok(Err(error))=>{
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
    fn stable_behind_installed_offers_preview_only_when_needed(){
        let mut visits=Vec::new();
        let (m,p)=resolve_check_manifest(false,"0.1.3",|preview|{
            visits.push(preview);
            Ok(at_version(if preview{"0.1.4"}else{"0.1.2"}))
        }).unwrap();
        assert_eq!(visits,vec![false,true]);
        assert!(p && !older_than(&m,"0.1.3").unwrap());
        let (m,p)=resolve_check_manifest(false,"0.1.4",|preview|{
            assert!(!preview);
            Ok(at_version("0.1.4"))
        }).unwrap();
        assert!(!p && !older_than(&m,"0.1.4").unwrap());
    }
    #[test]
    fn preview_choice_and_downgrade_protection_are_preserved(){
        let (m,p)=resolve_check_manifest(true,"0.1.4",|preview|{
            assert!(preview);
            Ok(at_version("0.1.3"))
        }).unwrap();
        assert!(p && older_than(&m,"0.1.4").unwrap());
        assert!(check_version(&m).is_err());
        let (m,p)=resolve_check_manifest(false,"0.1.4",|preview|Ok(at_version(if preview{"0.1.3"}else{"0.1.2"}))).unwrap();
        assert!(p && older_than(&m,"0.1.4").unwrap());
        let error=resolve_check_manifest(false,"0.1.3",|preview|if preview{Err("offline".into())}else{Ok(at_version("0.1.2"))}).unwrap_err();
        assert!(error.contains("Stable v0.1.2") && error.contains("offline"));
    }
    #[test]
    fn update_url_is_fixed_and_asset_names_are_confined(){
        assert_eq!(asset_url(false,"update.json").unwrap(),format!("{UPDATE_BASE}update.json"));
        assert!(asset_url(false,"../update.json").is_err());
        assert!(asset_url(false,"https://example.invalid/update.json").is_err());
        assert!(download("https://example.invalid/update.json",Path::new("unused"),1024).is_err());
    }
}
