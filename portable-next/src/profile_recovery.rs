//! Восстановление только встроенных файлов, не пользовательских рецептов.
use std::{fs,io::{self,Write},path::Path,sync::Mutex,time::{SystemTime,UNIX_EPOCH}};
static LOCK:Mutex<()>=Mutex::new(());
fn link(meta:&fs::Metadata)->bool{
    if meta.file_type().is_symlink(){return true}
    #[cfg(windows)]
    {use std::os::windows::fs::MetadataExt; if meta.file_attributes()&0x400!=0{return true}}
    false
}
fn directory(dir:&Path)->Result<(),String>{
    fs::create_dir_all(dir).map_err(|e|e.to_string())?;
    let meta=fs::symlink_metadata(dir).map_err(|e|e.to_string())?;
    if link(&meta)||!meta.is_dir(){return Err(format!("Недопустимый каталог профиля: {}",dir.display()))}
    Ok(())
}
pub(crate) fn install(folder:&Path,id:&str,name:&str,bytes:&[u8])->Result<(),String>{
    let _guard=LOCK.lock().map_err(|e|e.to_string())?;
    directory(folder)?;
    let dir=folder.join(id);
    directory(&dir)?;
    let path=dir.join(name);
    let mut backup=None;
    match fs::symlink_metadata(&path){
        Ok(meta)=>{
            if link(&meta)||!meta.is_file(){return Err(format!("Недопустимый файл комплекта {id} — {name}"))}
            if fs::read(&path).map_err(|e|e.to_string())?==bytes{return Ok(())}
            // Уникальная папка резервирования рядом с файлом: rename не затрагивает
            // кэши, исходники и соседние профили, старый файл не удаляется.
            let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
            let saved=dir.join(format!(".dbm-backup-{}-{nonce}",std::process::id()));
            fs::create_dir(&saved).map_err(|e|e.to_string())?;
            let saved=saved.join(name);
            fs::rename(&path,&saved).map_err(|e|e.to_string())?;
            backup=Some(saved);
        }
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e.to_string())
    }
    let result=(||->Result<(),String>{
        let mut file=fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e|e.to_string())?;
        let written=file.write_all(bytes).and_then(|_|file.sync_all());
        drop(file);
        if let Err(e)=written{let _=fs::remove_file(&path);return Err(e.to_string())}
        let meta=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
        if link(&meta)||!meta.is_file()||fs::read(&path).map_err(|e|e.to_string())?!=bytes{
            return Err(format!("Не удалось проверить восстановленный комплект {id} — {name}"))
        }
        Ok(())
    })();
    if result.is_err(){
        if let Some(saved)=backup{
            if matches!(fs::symlink_metadata(&path),Err(e) if e.kind()==io::ErrorKind::NotFound){
                let _=fs::rename(saved,&path);
            }
        }
    }
    result
}
#[test]
fn existing_installation_recovers_only_embedded_files(){
    let root=std::env::temp_dir().join(format!("dbm-profile-recovery-{}",std::process::id()));
    assert!(!root.exists());
    let dir=root.join("drmllmstudio-stable-038");
    fs::create_dir_all(&dir).unwrap();
    let name="stable_runtime_038_v2.py";
    fs::write(dir.join(name),b"old runtime").unwrap();
    fs::write(dir.join("user.json"),b"custom").unwrap();
    fs::create_dir(root.join("cache")).unwrap();
    fs::write(root.join("cache/receipt"),b"preserve").unwrap();
    install(&root,"drmllmstudio-stable-038",name,b"new runtime").unwrap();
    assert_eq!(fs::read(dir.join(name)).unwrap(),b"new runtime");
    let backups=||fs::read_dir(&dir).unwrap().filter_map(Result::ok).filter(|e|e.file_name().to_string_lossy().starts_with(".dbm-backup-")).collect::<Vec<_>>();
    let saved=backups();assert_eq!(saved.len(),1);
    assert_eq!(fs::read(saved[0].path().join(name)).unwrap(),b"old runtime");
    install(&root,"drmllmstudio-stable-038",name,b"new runtime").unwrap();
    assert_eq!(backups().len(),1);
    assert_eq!(fs::read(dir.join("user.json")).unwrap(),b"custom");
    assert_eq!(fs::read(root.join("cache/receipt")).unwrap(),b"preserve");
    fs::remove_dir_all(root).unwrap();
}
