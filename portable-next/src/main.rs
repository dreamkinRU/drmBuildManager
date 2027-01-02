#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use serde::{Serialize,Deserialize};
use std::{path::{Path,PathBuf},process::{Command,Stdio},sync::{Arc,Mutex},io::{BufRead,BufReader,Read,Write},time::Duration,collections::HashMap};
use tauri::{Emitter,Manager};
mod app_update;
mod build_graph;
mod dev_mode;
mod dev_performance;
mod dev_archive;
mod studio;
mod profile_recovery;
mod window_probe;
mod npm_watchdog;
#[cfg(windows)]
mod compiler_cache;


#[cfg(windows)]
mod process_tree {
    use std::{ffi::c_void,os::windows::io::AsRawHandle,process::{Child,Command},ptr::null_mut};
    type Handle=*mut c_void;
    #[repr(C)] struct BasicLimits {
        process_user_time:i64,job_user_time:i64,flags:u32,
        min_working_set:usize,max_working_set:usize,active_limit:u32,
        affinity:usize,priority:u32,scheduling:u32
    }
    #[repr(C)] struct IoCounters {read_ops:u64,write_ops:u64,other_ops:u64,read_bytes:u64,write_bytes:u64,other_bytes:u64}
    #[repr(C)] struct ExtendedLimits {
        basic:BasicLimits,io:IoCounters,process_memory:usize,
        job_memory:usize,peak_process_memory:usize,peak_job_memory:usize
    }
    const CREATE_SUSPENDED:u32=0x00000004;
    const CREATE_NO_WINDOW:u32=0x08000000;
    const TH32CS_SNAPTHREAD:u32=0x00000004;
    const THREAD_SUSPEND_RESUME:u32=0x0002;
    #[repr(C)] struct ThreadEntry {size:u32,usage:u32,id:u32,owner:u32,base_priority:i32,delta_priority:i32,flags:u32}
    #[link(name="kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags:u32,process_id:u32)->Handle;
        fn Thread32First(snapshot:Handle,entry:*mut ThreadEntry)->i32;
        fn Thread32Next(snapshot:Handle,entry:*mut ThreadEntry)->i32;
        fn OpenThread(access:u32,inherit:i32,id:u32)->Handle;
        fn ResumeThread(thread:Handle)->u32;
        fn CreateJobObjectW(attributes:Handle,name:*const u16)->Handle;
        fn SetInformationJobObject(job:Handle,class:i32,info:*const c_void,len:u32)->i32;
        fn AssignProcessToJobObject(job:Handle,process:Handle)->i32;
        fn TerminateJobObject(job:Handle,code:u32)->i32;
        fn QueryInformationJobObject(job:Handle,class:i32,info:*mut c_void,len:u32,returned:*mut u32)->i32;
        fn CloseHandle(handle:Handle)->i32;
    }
    #[repr(C)] struct PerformanceInfo {
        cb:u32,commit_total:usize,commit_limit:usize,commit_peak:usize,
        physical_total:usize,physical_available:usize,system_cache:usize,
        kernel_total:usize,kernel_paged:usize,kernel_nonpaged:usize,page_size:usize,
        handle_count:u32,process_count:u32,thread_count:u32
    }
    #[link(name="psapi")]
    extern "system" { fn GetPerformanceInfo(info:*mut PerformanceInfo,size:u32)->i32; }
    pub fn physical_mib()->Option<u64>{
        // Та же структура PSAPI, что и у защитного лимита компилятора.
        unsafe {
            let mut info:PerformanceInfo=std::mem::zeroed();
            info.cb=std::mem::size_of::<PerformanceInfo>() as u32;
            if GetPerformanceInfo(&mut info,info.cb)==0{return None}
            Some((info.physical_total as u64).saturating_mul(info.page_size as u64)>>20)
        }
    }
    pub fn commit_bytes()->Result<(u64,u64),String>{
        unsafe {
            let mut info:PerformanceInfo=std::mem::zeroed();
            info.cb=std::mem::size_of::<PerformanceInfo>() as u32;
            if GetPerformanceInfo(&mut info,info.cb)==0{return Err(std::io::Error::last_os_error().to_string())}
            Ok(((info.commit_total as u64).saturating_mul(info.page_size as u64),(info.commit_limit as u64).saturating_mul(info.page_size as u64)))
        }
    }
    pub fn native_cap(reserve:u64)->u8{
        if reserve>=(24u64<<30) {4} else if reserve>=(16u64<<30) {2} else {1}
    }
    pub fn critical_commit(used:u64,limit:u64)->bool{
        limit>0 && limit.saturating_sub(used)<(8u64<<30).min(limit/10)
    }
    #[cfg(test)]
    #[test]
    fn memory_guard_threshold(){
        let g=1u64<<30;
        assert!(!critical_commit(37*g,83*g));
        assert!(critical_commit(82*g,83*g));
        assert!(!critical_commit(8*g,10*g));
        assert!(critical_commit(10*g,10*g));
        assert!(!critical_commit(0,0));
        assert_eq!(native_cap(24*g),4);
        assert_eq!(native_cap(16*g),2);
        assert_eq!(native_cap(15*g),1);
    }
    pub struct Job(Handle);
    impl Job {
        pub fn spawn(cmd:&mut Command)->Result<(Child,Self),String>{
            use std::os::windows::process::CommandExt;
            // Keep the process suspended until it joins the Job Object.
            cmd.creation_flags(CREATE_SUSPENDED|CREATE_NO_WINDOW);
            let mut child=cmd.spawn().map_err(|e|format!("CreateProcess suspended: {e}"))?;
            let job=match Self::attach(&child){
                Ok(job)=>job,
                Err(error)=>{let _=child.kill();let _=child.wait();return Err(error)}
            };
            if let Err(error)=resume_process_thread(child.id()){
                let _=job.terminate();let _=child.kill();let _=child.wait();
                return Err(error)
            }
            Ok((child,job))
        }
        fn attach(child:&Child)->Result<Self,String>{
            unsafe {
                let handle=CreateJobObjectW(null_mut(),std::ptr::null());
                if handle.is_null(){return Err(format!("CreateJobObjectW: {}",std::io::Error::last_os_error()))}
                let job=Self(handle);
                let mut limits:ExtendedLimits=std::mem::zeroed();
                limits.basic.flags=0x2000;
                if SetInformationJobObject(handle,9,&limits as *const _ as *const c_void,std::mem::size_of::<ExtendedLimits>() as u32)==0 {
                    return Err(format!("SetInformationJobObject: {}",std::io::Error::last_os_error()))
                }
                if AssignProcessToJobObject(handle,child.as_raw_handle() as Handle)==0 {
                    return Err(format!("AssignProcessToJobObject: {}",std::io::Error::last_os_error()))
                }
                Ok(job)
            }
        }
        pub fn peak_commit(&self)->Result<u64,String>{
            unsafe{
                let mut limits:ExtendedLimits=std::mem::zeroed();
                if QueryInformationJobObject(self.0,9,&mut limits as *mut _ as *mut c_void,std::mem::size_of::<ExtendedLimits>() as u32,null_mut())==0{
                    return Err(std::io::Error::last_os_error().to_string())
                }
                Ok(limits.peak_job_memory as u64)
            }
        }
        pub fn terminate(&self)->Result<(),String>{
            if unsafe{TerminateJobObject(self.0,1)}==0 {
                Err(format!("TerminateJobObject: {}",std::io::Error::last_os_error()))
            } else {Ok(())}
        }
    }
    #[cfg(test)]
    #[test]
    fn memory_guard_terminates_owned_job(){
        let mut cmd=Command::new("cmd.exe");
        cmd.args(["/d","/c","ping -n 60 127.0.0.1 >nul"]);
        let (mut child,job)=Job::spawn(&mut cmd).expect("spawn owned job");
        assert!(child.try_wait().unwrap().is_none());
        assert!(critical_commit(82u64<<30,83u64<<30));
        job.terminate().expect("terminate owned job");
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(10);
        loop {
            if let Some(status)=child.try_wait().unwrap(){assert!(!status.success());break}
            assert!(std::time::Instant::now()<deadline,"owned process survived");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    // std::process::Child does not expose the initial thread handle.
    // The thread snapshot is taken before the suspended child can execute.
    fn resume_process_thread(pid:u32)->Result<(),String>{
        unsafe {
            let snapshot=CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD,0);
            if snapshot as isize == -1{return Err(format!("Thread snapshot: {}",std::io::Error::last_os_error()))}
            let mut entry:ThreadEntry=std::mem::zeroed();
            entry.size=std::mem::size_of::<ThreadEntry>() as u32;
            let mut found=false;
            let mut error=None;
            if Thread32First(snapshot,&mut entry)!=0{
                loop{
                    if entry.owner==pid{
                        found=true;
                        let thread=OpenThread(THREAD_SUSPEND_RESUME,0,entry.id);
                        if thread.is_null(){error=Some(format!("OpenThread: {}",std::io::Error::last_os_error()))}
                        else{
                            let previous=ResumeThread(thread);
                            if previous==u32::MAX{error=Some(format!("ResumeThread: {}",std::io::Error::last_os_error()))}
                            else if previous!=1{error=Some(format!("Unexpected suspend count: {previous}"))}
                            CloseHandle(thread);
                        }
                        break
                    }
                    if Thread32Next(snapshot,&mut entry)==0{break}
                }
            }
            CloseHandle(snapshot);
            if let Some(error)=error{return Err(error)}
            if !found{return Err(format!("Suspended main thread not found for PID {pid}"))}
            Ok(())
        }
    }
    impl Drop for Job {fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
struct Project { workspace:String, origin:String, branch:String, sha:String, dirty:bool, #[serde(default)] commit_date:String, #[serde(default)] version:Option<String>, #[serde(default)] changed_paths:Vec<String> }
#[derive(Clone,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
struct Settings { theme:String, output_directory:String, close_on_success:bool, #[serde(default)] native_jobs:u8,
    #[serde(default)] production_build:bool, #[serde(default)] preview_updates:bool }

impl Default for Settings {
    fn default()->Self { Self{theme:"dark".into(),output_directory:String::new(),close_on_success:false,native_jobs:0,production_build:false,preview_updates:false} }
}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
struct BuildEvent { kind:String, message:String, step:usize }
#[derive(Default)]
struct JobState { running:bool, cancel:bool, updating:bool }
struct AppState(Arc<Mutex<JobState>>);
static DEV_ACTIVATION_GUARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn dev_activation_pending()->bool{DEV_ACTIVATION_GUARD.load(std::sync::atomic::Ordering::SeqCst)}
static LAUNCHED_APP: Mutex<Option<std::process::Child>> = Mutex::new(None);
fn launch_tracked_app(exe:&Path)->Result<(),String>{
    let mut slot=LAUNCHED_APP.lock().map_err(|e|e.to_string())?;
    if dev_activation_pending(){return Err("Завершите переключение DEV перед запуском приложения".into())}
    if let Some(child)=slot.as_mut(){
        if child.try_wait().map_err(|e|e.to_string())?.is_none(){return Err("Приложение уже запущено Builder".into())}
    }
    *slot=Some(Command::new(exe).current_dir(exe.parent().ok_or("Нет папки EXE")?).spawn().map_err(|e|e.to_string())?);
    Ok(())
}
#[tauri::command]
fn launched_app_running()->Result<bool,String>{
    let mut slot=LAUNCHED_APP.lock().map_err(|e|e.to_string())?;
    if let Some(child)=slot.as_mut(){
        if child.try_wait().map_err(|e|e.to_string())?.is_none(){return Ok(true)}
    }
    *slot=None;Ok(false)
}
#[tauri::command]
fn stop_launched_app()->Result<(),String>{
    let mut slot=LAUNCHED_APP.lock().map_err(|e|e.to_string())?;
    if let Some(child)=slot.as_mut(){
        if child.try_wait().map_err(|e|e.to_string())?.is_none(){
            child.kill().map_err(|e|e.to_string())?;child.wait().map_err(|e|e.to_string())?;
        }
    }
    *slot=None;Ok(())
}


// Ожидание дескриптора завершается сразу после выхода процесса.
#[cfg(windows)]
fn wait_process_slice(child:&std::process::Child,ms:u32){
    use std::os::windows::io::AsRawHandle;
    #[link(name="kernel32")]
    extern "system" { fn WaitForSingleObject(handle:*mut std::ffi::c_void,timeout:u32)->u32; }
    // Дескриптор принадлежит Child и остаётся открыт на время вызова.
    if unsafe{WaitForSingleObject(child.as_raw_handle(),ms)}==u32::MAX{
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
}
// Одноразовая защита промежутка между полной проверкой Git и запуском.
// Сигнал не сбрасываем. Любое событие или ошибка требует нового чтения Git.
#[cfg(windows)]
mod workspace_watch {
    use std::{ffi::c_void,fs::File,os::windows::{ffi::OsStrExt,fs::{MetadataExt,OpenOptionsExt}},path::Path,time::{Duration,Instant}};
    #[link(name="kernel32")]
    extern "system" {
        fn FindFirstChangeNotificationW(path:*const u16,subtree:i32,filter:u32)->*mut c_void;
        fn FindCloseChangeNotification(handle:*mut c_void)->i32;
        fn WaitForSingleObject(handle:*mut c_void,millis:u32)->u32;
    }
    pub(super) struct Watch {
        handle:*mut c_void,
        _directory:File,
        started:Instant,
    }
    impl Drop for Watch {
        fn drop(&mut self){unsafe{FindCloseChangeNotification(self.handle);}}
    }
    impl Watch {
        pub(super) fn start(root:&Path)->Option<Self>{
            if ["GIT_DIR","GIT_WORK_TREE","GIT_COMMON_DIR","GIT_INDEX_FILE","GIT_OBJECT_DIRECTORY","GIT_ALTERNATE_OBJECT_DIRECTORIES","GIT_NAMESPACE"]
                .iter().any(|key|std::env::var_os(key).is_some()){return None}
            let root=root.canonicalize().ok()?;
            // Только обычная локальная копия с собственной .git, без linked worktree.
            let drive=root.to_str()?.strip_prefix(r"\\?\")?.as_bytes();
            if drive.len()<3 || !drive[0].is_ascii_alphabetic() || drive[1]!=b':' || drive[2]!=b'\\'{return None}
            let git=root.join(".git");
            let meta=git.symlink_metadata().ok()?;
            if !meta.is_dir() || meta.file_attributes()&0x400!=0 || git.join("commondir").try_exists().ok()? ||
                git.join("objects/info/alternates").try_exists().ok()? {return None}
            // Запрещаем переименование корня, дочерние файлы остаются доступны.
            let directory=File::options().read(true).share_mode(3).custom_flags(0x02000000).open(&root).ok()?;
            let wide:Vec<_>=root.as_os_str().encode_wide().chain([0]).collect();
            // Имена файлов и каталогов, атрибуты, размер, запись, создание, ACL.
            let handle=unsafe{FindFirstChangeNotificationW(wide.as_ptr(),1,0x01|0x02|0x04|0x08|0x10|0x40|0x100)};
            if handle.is_null() || handle as isize == -1{return None}
            Some(Self{handle,_directory:directory,started:Instant::now()})
        }
        pub(super) fn unchanged(self)->bool{
            const WAIT_TIMEOUT:u32=258;
            self.started.elapsed()<Duration::from_secs(2) &&
                (unsafe{WaitForSingleObject(self.handle,0)})==WAIT_TIMEOUT
        }
    }

    #[test]
    fn one_shot_watch_rejects_source_ref_and_untracked_changes(){
        let dir=std::env::temp_dir().join(format!("dbm-watch-{}",std::process::id()));
        std::fs::create_dir_all(dir.join(".git/refs/heads")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/file"),b"before").unwrap();
        assert!(Watch::start(&dir).unwrap().unchanged());
        for path in ["src/file",".git/refs/heads/main","src/untracked"]{
            let watch=Watch::start(&dir).unwrap();
            std::fs::write(dir.join(path),b"edited").unwrap();
            assert!(!watch.unchanged(),"{path}");
        }
        std::fs::remove_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git"),b"gitdir: elsewhere").unwrap();
        assert!(Watch::start(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

mod git_runner;
use git_runner::*;
// Versions are properties of the displayed commit, not the installed Builder
// or a profile pinned to another revision. Never read a dirty working file.
fn commit_version(root:&Path,sha:&str)->Option<String>{
    if sha.len()!=40||!sha.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    for path in ["apps/desktop/src-tauri/tauri.conf.json","portable-next/tauri.conf.json","src-tauri/tauri.conf.json","tauri.conf.json","package.json"]{
        let object=format!("{sha}:{path}");
        if let Ok(value)=git(root,&["show","--end-of-options",&object]){
            if let Ok(json)=serde_json::from_str::<serde_json::Value>(&value){
                if let Some(version)=json.get("version").and_then(|v|v.as_str()){
                    let version=version.trim();
                    if !version.is_empty(){return Some(version.to_string())}
                }
            }
        }
    }
    None
}
fn inspect(workspace:String)->Result<Project,String> {
    let path=PathBuf::from(&workspace).canonicalize().map_err(|e|format!("Путь проекта {workspace}: {e}"))?;
    let root=PathBuf::from(git(&path,&["rev-parse","--show-toplevel"])?).canonicalize().map_err(|e|e.to_string())?;
    if path!=root{return Err("Выберите корневую папку Git-репозитория".into())}
    // Читаем независимые сведения параллельно. HEAD и дату берём из одного git show.
    let (origin,branch,revision)=std::thread::scope(|scope| {
        let origin=scope.spawn(||git(&path,&["remote","get-url","origin"]));
        let branch=scope.spawn(||git(&path,&["rev-parse","--abbrev-ref","HEAD"]));
        let rev=git(&path,&["show","-s","--format=%H%x09%cI","HEAD"]);
        (origin.join(),branch.join(),rev)
    });
    let origin=origin.map_err(|_|"Git origin")?.unwrap_or_else(|_|"Локальный репозиторий".into());
    let branch=branch.map_err(|_|"Git branch")??;
    let revision=revision?;
    let (sha,commit_date)=revision.split_once('\t').ok_or("Некорректная ревизия Git")?;
    if !revision_is_sha(sha)?{return Err("Некорректный SHA Git".into())}
    let mut changed_paths=source_changes(&path,&origin)?;
    let dirty=!changed_paths.is_empty();
    changed_paths.truncate(10);
    let version=commit_version(&path,sha);
    Ok(Project{workspace:external_path(&path).to_string_lossy().to_string(),origin,branch,sha:sha.into(),dirty,commit_date:commit_date.into(),version,changed_paths})
}
// Сведения для карточки версии не нужны при повторных проверках сборки.
#[derive(Default)]
struct GitCosts { profile:u128, origin:u128, status:u128 }
impl GitCosts {
    fn log(&self,report:&Reporter,stage:&str){
        report("timing",format!("Performance: Git {stage} root/profile {} ms origin {} ms status {} ms (parallel)",self.profile,self.origin,self.status),0);
    }
}
#[cfg(test)]
fn inspect_build(workspace:String,profile:Option<&BuildProfile>)->Result<Project,String>{
    inspect_build_timed(workspace,profile,&mut GitCosts::default())
}
fn inspect_build_timed(workspace:String,profile:Option<&BuildProfile>,costs:&mut GitCosts)->Result<Project,String>{
    fn timed<T>(ms:&mut u128,f:impl FnOnce()->T)->T{
        let start=std::time::Instant::now();
        let value=f();
        *ms=start.elapsed().as_millis();
        value
    }
    let path=PathBuf::from(&workspace).canonicalize().map_err(|e|format!("Путь проекта {workspace}: {e}"))?;
    let GitCosts{profile:root_ms,origin:origin_ms,status:status_ms}=costs;
    let (location,origin,status)=std::thread::scope(|scope|{
        let location=scope.spawn(||timed(root_ms,||studio::build_root(&path,profile)));
        let origin=scope.spawn(||timed(origin_ms,||git(&path,&["remote","get-url","origin"])));
        // Без переименований у каждой записи ровно одно поле до NUL.
        let status=timed(status_ms,||git(&path,&["status","--porcelain=v2","--branch","--no-ahead-behind",
            "--no-renames","--untracked-files=all","-z"]));
        (location.join(),origin.join(),status)
    });
    let root=location.map_err(|_|"Git root")??;
    if path!=PathBuf::from(root).canonicalize().map_err(|e|e.to_string())?{
        return Err("Выберите корневую папку Git-репозитория".into())
    }
    let origin=origin.map_err(|_|"Git origin")?.unwrap_or_else(|_|"Локальный репозиторий".into());
    let status=status?;
    let mut sha=None;
    let mut branch=None;
    let mut changed_paths=Vec::new();
    let mut untracked=String::new();
    for field in status.split_terminator('\0'){
        if let Some(value)=field.strip_prefix("# branch.oid "){sha=Some(value)}
        else if let Some(value)=field.strip_prefix("# branch.head "){branch=Some(value)}
        else if field.starts_with("# "){continue}
        else if let Some(file)=field.strip_prefix("? "){
            untracked.push_str(file);
            untracked.push('\0');
        }else if field.starts_with("1 ") || field.starts_with("u "){
            // Любое изменение отслеживаемого файла блокирует сборку, включая generated.
            changed_paths.push(field.to_owned());
        }else{return Err("Неизвестный формат статуса Git".into())}
    }
    let sha=sha.ok_or("Нет SHA в статусе Git")?;
    if sha.len()!=40 || !sha.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Некорректный SHA Git".into())}
    let branch=match branch.ok_or("Нет ветки в статусе Git")?{"(detached)"=>"HEAD",name=>name};
    changed_paths.extend(unexpected_generated_paths(&origin,&untracked));
    let dirty=!changed_paths.is_empty();
    changed_paths.truncate(10);
    Ok(Project{workspace:external_path(&path).to_string_lossy().to_string(),origin,branch:branch.into(),sha:sha.into(),dirty,commit_date:String::new(),version:None,changed_paths})
}
mod source_guard;
use source_guard::*;
fn fetch_source_refs(root:&Path)->Result<Vec<String>,String>{
        git(root,&["fetch","--prune","--tags","origin","+refs/heads/*:refs/remotes/origin/*"])?;
        let refs=git(root,&["for-each-ref","--format=%(refname)","refs/heads","refs/remotes/origin","refs/tags"])?;
        Ok(refs.lines().filter(|s|!s.ends_with("/HEAD")).map(str::to_owned).collect())
}
#[test]
fn source_sync_preserves_dirty_checkout(){
    let base=std::env::temp_dir().join(format!("dbm-source-sync-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let remote=base.join("remote");
    let local=base.join("local");
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote,&["init","-b","main"]).unwrap();
    git(&remote,&["config","user.name","Fixture"]).unwrap();
    git(&remote,&["config","user.email","fixture@example.invalid"]).unwrap();
    std::fs::write(remote.join("tracked.txt"),"base").unwrap();
    git(&remote,&["add","."]).unwrap();
    git(&remote,&["commit","-m","base"]).unwrap();
    git(&base,&["clone","remote","local"]).unwrap();
    let head=git(&local,&["rev-parse","HEAD"]).unwrap();
    std::fs::write(local.join("tracked.txt"),"staged").unwrap();
    git(&local,&["add","tracked.txt"]).unwrap();
    std::fs::write(local.join("tracked.txt"),"unstaged").unwrap();
    std::fs::write(local.join("untracked.txt"),"local").unwrap();
    let status=git(&local,&["status","--porcelain"]).unwrap();
    let index=git(&local,&["diff","--cached"]).unwrap();
    git(&remote,&["checkout","-b","new-branch"]).unwrap();
    std::fs::write(remote.join("tracked.txt"),"remote").unwrap();
    git(&remote,&["commit","-am","remote"]).unwrap();
    git(&remote,&["tag","new-tag"]).unwrap();
    let refs=fetch_source_refs(&local).unwrap();
    assert!(refs.contains(&"refs/remotes/origin/new-branch".to_string()));
    assert!(refs.contains(&"refs/tags/new-tag".to_string()));
    assert_eq!(git(&local,&["rev-parse","HEAD"]).unwrap(),head);
    assert_eq!(git(&local,&["status","--porcelain"]).unwrap(),status);
    assert_eq!(git(&local,&["diff","--cached"]).unwrap(),index);
    assert_eq!(std::fs::read_to_string(local.join("tracked.txt")).unwrap(),"unstaged");
    assert_eq!(std::fs::read_to_string(local.join("untracked.txt")).unwrap(),"local");
    std::fs::remove_dir_all(&base).unwrap();
}
#[tauri::command]
async fn git_revisions(workspace:String)->Result<Vec<String>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let p=inspect(workspace)?;let root=Path::new(&p.workspace);
        fetch_source_refs(root)
    }).await.map_err(|e|e.to_string())?
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
struct RevisionDetails { #[serde(rename="ref")] reference:String, sha:String, date:String, version:Option<String> }
fn local_revision_details(root:&Path,target:&str)->Result<RevisionDetails,String>{
    revision_is_sha(target)?;
    let value=git(root,&["show","-s","--format=%H%x09%cI","--end-of-options",&format!("{target}^{{commit}}")])?;
    let (sha,date)=value.split_once('\t').ok_or("Некорректные данные ревизии")?;
    if !revision_is_sha(sha)?{return Err("Некорректный SHA".into())}
    Ok(RevisionDetails{reference:target.into(),sha:sha.into(),date:date.into(),version:commit_version(root,sha)})
}
#[tauri::command]
async fn revision_details(workspace:String,target:String)->Result<RevisionDetails,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let p=inspect(workspace)?;
        local_revision_details(Path::new(&p.workspace),&target)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn latest_remote_revision(workspace:String)->Result<Option<RevisionDetails>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let p=inspect(workspace)?;
        let root=Path::new(&p.workspace);
        let refs=git(root,&["for-each-ref","--sort=-committerdate","--format=%(refname)","refs/remotes/origin"])?;
        preferred_remote_ref(&p.origin,&refs).map(|r|local_revision_details(root,r)).transpose()
    }).await.map_err(|e|e.to_string())?
}
fn is_studio_repo(repo:&str)->bool{
    matches!(repo,"dreamkinru/drmllmstudio"|"https://github.com/dreamkinru/drmllmstudio"|"git@github.com:dreamkinru/drmllmstudio"|"ssh://git@github.com/dreamkinru/drmllmstudio")
}
fn preferred_remote_ref<'a>(origin:&str,refs:&'a str)->Option<&'a str>{
    let origin=origin.trim().to_ascii_lowercase();
    let repo=origin.trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/');
    let studio=is_studio_repo(repo);
    if studio {
        if let Some(main)=refs.lines().find(|r|*r=="refs/remotes/origin/main"){return Some(main)}
    }
    refs.lines().find(|r|!r.ends_with("/HEAD"))
}
#[test]
fn studio_updates_prefer_main_over_newer_feature(){
    let refs="refs/remotes/origin/feature\nrefs/remotes/origin/main";
    assert_eq!(preferred_remote_ref("https://github.com/dreamkinRU/drmLLMstudio.git",refs),Some("refs/remotes/origin/main"));
    assert_eq!(preferred_remote_ref("https://github.com/other/demo.git",refs),Some("refs/remotes/origin/feature"));
}
fn revision_is_sha(target:&str)->Result<bool,String>{
    let is_sha=target.len()==40&&target.bytes().all(|b|b.is_ascii_hexdigit());
    if !is_sha&&!["refs/heads/","refs/remotes/origin/","refs/tags/"].iter().any(|prefix|target.starts_with(prefix)){return Err("Недопустимая ревизия".into())}
    Ok(is_sha)
}
fn resolve_revision(root:&Path,target:&str,is_sha:bool)->Result<String,String>{
    if is_sha&&git(root,&["cat-file","-e",&format!("{target}^{{commit}}")]).is_err(){git(root,&["fetch","origin",target])?;}
    git(root,&["rev-parse","--verify","--end-of-options",&format!("{target}^{{commit}}")])
}
#[tauri::command]
async fn resolve_project_revision(workspace:String,target:String)->Result<String,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let project=inspect(workspace)?;
        let root=Path::new(&project.workspace);
        let is_sha=revision_is_sha(&target)?;
        if !is_sha{git(root,&["fetch","origin"])?;}
        resolve_revision(root,&target,is_sha)
    }).await.map_err(|e|e.to_string())?
}
// Only staged additions already present with exactly the same Git blob and mode
// in the checked target can become clean by fast-forward. Do not ignore tracked
// modifications, unknown untracked files, unstaged changes or merge conflicts.
fn staged_additions_match_target(root:&Path,origin:&str,target:&str)->Result<bool,String>{
    if !revision_is_sha(target)?{return Ok(false)}
    let untracked=git(root,&["ls-files","-z","--others","--exclude-standard"])?;
    if !unexpected_generated_paths(origin,&untracked).is_empty(){return Ok(false)}
    if !git(root,&["diff","--name-only","-z","--no-ext-diff","--ignore-submodules=none","--"])?.is_empty(){return Ok(false)}
    let staged=git(root,&["diff","--cached","--name-status","-z","--no-renames","--no-ext-diff","--ignore-submodules=none","HEAD","--"])?;
    if staged.is_empty(){return Ok(false)}
    let mut fields=staged.split_terminator('\0');
    let mut paths=Vec::new();
    while let Some(status)=fields.next(){
        let path=fields.next().ok_or("Некорректный список изменений Git")?;
        if status!="A"||path.is_empty()||path.contains('\u{fffd}'){return Ok(false)}
        paths.push(format!(":(literal){path}"));
    }
    // Compare index entries to the target, not filesystem filenames alone.
    // Git diff also compares modes. Any nonzero result/error denies the exception.
    let mut args=vec!["diff","--cached","--quiet","--no-ext-diff","--ignore-submodules=none",target,"--"];
    args.extend(paths.iter().map(String::as_str));
    Ok(git(root,&args).is_ok())
}
#[tauri::command]
async fn check_staged_update(workspace:String,expected_sha:String,target:String,target_ref:String)->Result<bool,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let p=inspect(workspace)?;
        let root=Path::new(&p.workspace);
        if p.sha!=expected_sha||!p.dirty||p.branch=="HEAD"||target_ref.strip_prefix("refs/remotes/origin/")!=Some(p.branch.as_str())||target==p.sha{
            return Ok(false)
        }
        if !revision_is_sha(&target)?||resolve_revision(root,&target_ref,false)?!=target{return Ok(false)}
        if git(root,&["merge-base","--is-ancestor",&p.sha,&target]).is_err(){return Ok(false)}
        staged_additions_match_target(root,&p.origin,&target)
    }).await.map_err(|e|e.to_string())?
}
// For an explicitly checked upstream of the current branch, preserve its
// identity. A diverged branch is never silently detached or reset.
fn update_clean_checkout(root:&Path,branch:&str,current_sha:&str,resolved:&str,target_ref:Option<&str>)->Result<(),String>{
    if current_sha==resolved{return Ok(())}
    if branch=="HEAD"||target_ref.and_then(|reference|reference.strip_prefix("refs/remotes/origin/"))!=Some(branch){
        return Err("Обновление на месте разрешено только для одноимённой удалённой ветки; для другой ревизии явно откройте отдельную копию.".into())
    }
    git(root,&["merge-base","--is-ancestor",current_sha,resolved]).map_err(|_|"Локальная ветка не может быть обновлена fast-forward. Сохраните локальные коммиты и выберите отдельную ревизию.")?;
    git(root,&["-c","core.hooksPath=/dev/null","merge","--ff-only","--no-edit","--no-overwrite-ignore",resolved])?;
    Ok(())
}
// Явно выбранная удалённая ветка: исходная ветка сохраняет свой SHA.
// Существующая целевая ветка обновляется только fast-forward.
fn switch_clean_checkout(root:&Path,resolved:&str,target_ref:&str)->Result<String,String>{
    let branch=target_ref.strip_prefix("refs/remotes/origin/").filter(|v|!v.is_empty()&&*v!="HEAD"&&!v.starts_with('-')).ok_or("Выберите удалённую ветку origin")?;
    let local_ref=format!("refs/heads/{branch}");
    git(root,&["check-ref-format",&local_ref])?;
    if resolve_revision(root,target_ref,false)?!=resolved{return Err("Проверенная ссылка изменилась".into())}
    // Та же проверка Source Guard, что и у карточки проекта: известные
    // незарегистрированные результаты сборки не являются правками исходников.
    // Git switch/merge без force и --no-overwrite-ignore защищают их от перезаписи.
    let current=inspect(root.to_string_lossy().into_owned())?;
    if current.dirty{return Err(format!("Переключение возможно только без локальных правок исходников. Пути: {}",current.changed_paths.join("; ")))}
    if let Ok(local_sha)=git(root,&["show-ref","--verify","--hash",&local_ref]){
        git(root,&["merge-base","--is-ancestor",&local_sha,resolved]).map_err(|_|"Целевая локальная ветка содержит собственные коммиты. Переключение отменено.")?;
        git(root,&["-c","core.hooksPath=/dev/null","switch","--no-guess","--no-overwrite-ignore",branch])?;
        update_clean_checkout(root,branch,&local_sha,resolved,Some(target_ref))?;
    }else{
        git(root,&["-c","core.hooksPath=/dev/null","switch","--no-guess","--no-overwrite-ignore","-c",branch,resolved])?;
        git(root,&["branch",&format!("--set-upstream-to={target_ref}"),branch])?;
    }
    Ok(branch.to_owned())
}
#[test]
fn explicit_branch_switch_preserves_original_and_rejects_diverged_target(){
    let root=std::env::temp_dir().join(format!("dbm-switch-{}",std::process::id()));
    std::fs::create_dir(&root).unwrap();
    git(&root,&["init","-b","main"]).unwrap();
    git(&root,&["config","user.name","Fixture"]).unwrap();
    git(&root,&["config","user.email","fixture@example.invalid"]).unwrap();
    git(&root,&["remote","add","origin","https://github.com/dreamkinRU/drmLLMstudio.git"]).unwrap();
    std::fs::write(root.join("file"),"old").unwrap();
    git(&root,&["add","."]).unwrap();
    git(&root,&["commit","-m","old"]).unwrap();
    let old=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["switch","-c","future"]).unwrap();
    std::fs::write(root.join("file"),"new").unwrap();
    git(&root,&["commit","-am","new"]).unwrap();
    let latest=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["update-ref","refs/remotes/origin/main",&latest]).unwrap();
    git(&root,&["switch","-c","vibe/voice",&old]).unwrap();
    // Реальная структура установленной Studio: разрешённые Source Guard файлы
    // остаются в рабочей папке при обновлении, а сырой Git status не пуст.
    let generated=[".dbm-vk/release/receipt","apps/desktop/dist-skin/app.js","apps/desktop/src-tauri/permissions/autogenerated/test.toml","apps/desktop/src-tauri/binaries/ggml-base.dll"];
    for name in generated{
        let path=root.join(name);std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path,b"keep generated cache").unwrap();
    }
    assert!(!git(&root,&["status","--porcelain","--untracked-files=all"]).unwrap().is_empty());
    assert!(!inspect(root.to_string_lossy().into_owned()).unwrap().dirty);
    assert_eq!(switch_clean_checkout(&root,&latest,"refs/remotes/origin/main").unwrap(),"main");
    for name in generated{assert_eq!(std::fs::read(root.join(name)).unwrap(),b"keep generated cache");}
    assert!(!inspect(root.to_string_lossy().into_owned()).unwrap().dirty);
    assert_eq!(git(&root,&["rev-parse","HEAD"]).unwrap(),latest);
    assert_eq!(git(&root,&["rev-parse","refs/heads/vibe/voice"]).unwrap(),old);
    git(&root,&["switch","vibe/voice"]).unwrap();
    std::fs::write(root.join("untracked"),"local").unwrap();
    assert!(switch_clean_checkout(&root,&latest,"refs/remotes/origin/main").is_err());
    assert_eq!(git(&root,&["rev-parse","HEAD"]).unwrap(),old);
    std::fs::remove_file(root.join("untracked")).unwrap();
    // Даже разрешённый путь не может быть перезаписан целевой веткой.
    git(&root,&["switch","-c","collision",&old]).unwrap();
    let conflict="apps/desktop/dist-skin/app.js";
    std::fs::write(root.join(conflict),b"tracked target").unwrap();
    git(&root,&["add",conflict]).unwrap();
    git(&root,&["commit","-m","collision"]).unwrap();
    let collision=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["update-ref","refs/remotes/origin/collision",&collision]).unwrap();
    git(&root,&["switch","vibe/voice"]).unwrap();
    std::fs::create_dir_all(root.join(conflict).parent().unwrap()).unwrap();
    std::fs::write(root.join(conflict),b"keep generated cache").unwrap();
    assert!(switch_clean_checkout(&root,&collision,"refs/remotes/origin/collision").is_err());
    assert_eq!(git(&root,&["rev-parse","HEAD"]).unwrap(),old);
    assert_eq!(std::fs::read(root.join(conflict)).unwrap(),b"keep generated cache");
    git(&root,&["update-ref","refs/remotes/origin/main",&old]).unwrap();
    assert!(switch_clean_checkout(&root,&old,"refs/remotes/origin/main").is_err());
    assert_eq!(git(&root,&["rev-parse","HEAD"]).unwrap(),old);
    assert_eq!(git(&root,&["rev-parse","refs/heads/main"]).unwrap(),latest);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn revision_version_and_clean_branch_update_are_commit_bound(){
    let root=std::env::temp_dir().join(format!("dbm-revision-identity-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("apps/desktop/src-tauri")).unwrap();
    git(&root,&["init","-b","main"]).unwrap();
    git(&root,&["config","user.name","Fixture"]).unwrap();
    git(&root,&["config","user.email","fixture@example.invalid"]).unwrap();
    let config=root.join("apps/desktop/src-tauri/tauri.conf.json");
    std::fs::write(&config,r#"{"version":"0.1.23"}"#).unwrap();
    git(&root,&["add","."]).unwrap();
    git(&root,&["commit","-m","old"]).unwrap();
    let old=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["switch","-c","future"]).unwrap();
    std::fs::write(&config,r#"{"version":"0.1.38"}"#).unwrap();
    git(&root,&["commit","-am","latest"]).unwrap();
    let latest=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["update-ref","refs/remotes/origin/main",&latest]).unwrap();
    git(&root,&["switch","main"]).unwrap();
    std::fs::write(&config,r#"{"version":"999.0.0"}"#).unwrap();
    let local=inspect(root.to_string_lossy().into_owned()).unwrap();
    assert!(local.dirty);
    assert_eq!(local.version.as_deref(),Some("0.1.23"));
    let remote=local_revision_details(&root,"refs/remotes/origin/main").unwrap();
    assert_eq!(remote.sha,latest);
    assert_eq!(remote.version.as_deref(),Some("0.1.38"));
    assert_eq!(git(&root,&["rev-parse","HEAD"]).unwrap(),old);
    git(&root,&["restore","--","apps/desktop/src-tauri/tauri.conf.json"]).unwrap();
    update_clean_checkout(&root,"main",&old,&latest,Some("refs/remotes/origin/main")).unwrap();
    let updated=inspect(root.to_string_lossy().into_owned()).unwrap();
    assert_eq!(updated.sha,latest);
    assert_eq!(updated.branch,"main");
    assert_eq!(updated.version.as_deref(),Some("0.1.38"));
    assert!(!updated.dirty);
    assert!(update_clean_checkout(&root,"main",&latest,&old,Some("refs/remotes/origin/main")).is_err());
    assert_eq!(git(&root,&["rev-parse","HEAD"]).unwrap(),latest);
    assert!(update_clean_checkout(&root,"main",&latest,&old,Some("refs/tags/old")).is_err());
    assert_eq!(git(&root,&["rev-parse","--abbrev-ref","HEAD"]).unwrap(),"main");
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn staged_already_in_upstream_can_fast_forward_without_worktree(){
    let root=std::env::temp_dir().join(format!("dbm-staged-upstream-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("docs/quality")).unwrap();
    git(&root,&["init","-b","main"]).unwrap();
    git(&root,&["config","user.name","Fixture"]).unwrap();
    git(&root,&["config","user.email","fixture@example.invalid"]).unwrap();
    std::fs::write(root.join("tracked.txt"),b"base").unwrap();
    git(&root,&["add","."]).unwrap();
    git(&root,&["commit","-m","old"]).unwrap();
    let old=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["switch","-c","future"]).unwrap();
    let rel="docs/quality/UI_ACCEPTANCE_v0.1.23.ps1";
    std::fs::write(root.join(rel),b"same script").unwrap();
    git(&root,&["add",rel]).unwrap();
    git(&root,&["commit","-m","upstream acceptance script"]).unwrap();
    let target=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["update-ref","refs/remotes/origin/main",&target]).unwrap();
    git(&root,&["switch","main"]).unwrap();
    std::fs::create_dir_all(root.join("docs/quality")).unwrap();
    std::fs::write(root.join(rel),b"local divergent script").unwrap();
    git(&root,&["add",rel]).unwrap();
    let origin="https://github.com/dreamkinRU/drmLLMstudio.git";
    assert!(!staged_additions_match_target(&root,origin,&target).unwrap());
    std::fs::write(root.join(rel),b"same script").unwrap();
    git(&root,&["add",rel]).unwrap();
    std::fs::write(root.join(rel),b"unstaged edit").unwrap();
    assert!(!staged_additions_match_target(&root,origin,&target).unwrap());
    std::fs::write(root.join(rel),b"same script").unwrap();
    std::fs::write(root.join("notes.txt"),b"untracked user data").unwrap();
    assert!(!staged_additions_match_target(&root,origin,&target).unwrap());
    std::fs::remove_file(root.join("notes.txt")).unwrap();
    std::fs::write(root.join("tracked.txt"),b"changed tracked file").unwrap();
    git(&root,&["add","tracked.txt"]).unwrap();
    assert!(!staged_additions_match_target(&root,origin,&target).unwrap());
    git(&root,&["restore","--source=HEAD","--staged","--worktree","--","tracked.txt"]).unwrap();
    assert!(inspect(root.to_string_lossy().into_owned()).unwrap().dirty);
    assert!(staged_additions_match_target(&root,origin,&target).unwrap());
    let worktrees=git(&root,&["worktree","list","--porcelain"]).unwrap();
    update_clean_checkout(&root,"main",&old,&target,Some("refs/remotes/origin/main")).unwrap();
    assert_eq!(git(&root,&["rev-parse","HEAD"]).unwrap(),target);
    assert_eq!(git(&root,&["rev-parse","--abbrev-ref","HEAD"]).unwrap(),"main");
    let after_worktrees=git(&root,&["worktree","list","--porcelain"]).unwrap();
    assert_eq!(after_worktrees.lines().filter(|l|l.starts_with("worktree ")).collect::<Vec<_>>(),worktrees.lines().filter(|l|l.starts_with("worktree ")).collect::<Vec<_>>());
    assert_eq!(std::fs::read(root.join(rel)).unwrap().as_slice(),b"same script");
    assert!(!inspect(root.to_string_lossy().into_owned()).unwrap().dirty);
    std::fs::remove_dir_all(root).unwrap();
}
#[tauri::command]
async fn update_project(workspace:String,expected_sha:String,target:String,confirmed:bool,expected_dirty:Option<bool>,target_ref:Option<String>,allow_worktree:Option<bool>,switch_branch:Option<bool>,state:tauri::State<'_,AppState>)->Result<Project,String>{
    if !confirmed{return Err("Требуется подтверждение обновления".into())}
    let shared=state.0.clone();
    tauri::async_runtime::spawn_blocking(move||{
        let guard=shared.lock().map_err(|e|e.to_string())?;
        if guard.running||guard.updating{return Err("Сборка или обновление приложения выполняется".into())}
        let p=inspect(workspace)?;
        if p.sha!=expected_sha{return Err("SHA устарел. Обновите сведения о проекте.".into())}
        if expected_dirty.is_some_and(|expected|expected!=p.dirty){return Err(format!("Состояние Git изменилось после подтверждения. Повторите проверку. Изменённые пути: {}",p.changed_paths.join("; ")))}
        let root=Path::new(&p.workspace);
        let parent=config_file("worktrees")?;
        if managed_workspace(root,&parent){return Err("Это служебная копия. Вернитесь к исходному проекту для обновления.".into())}
        let separate=allow_worktree==Some(true);
        let switching=switch_branch==Some(true);
        if switching&&(separate||p.dirty){return Err("Смена ветки разрешена только в чистой исходной папке".into())}
        let is_sha=revision_is_sha(&target)?;
        if !is_sha{git(root,&["fetch","origin"])?;}
        let resolved=resolve_revision(root,&target,is_sha)?;
        if let Some(reference)=target_ref.as_deref(){
            if revision_is_sha(reference)?||resolve_revision(root,reference,false)?!=resolved{
                return Err("Проверенная ссылка изменилась. Получите новые ревизии повторно.".into())
            }
        }
        let current=inspect(p.workspace.clone())?;
        if current.dirty!=p.dirty||current.sha!=expected_sha||current.branch!=p.branch||current.origin!=p.origin{return Err(format!("Рабочая копия изменилась во время получения данных. Изменённые пути: {}",current.changed_paths.join("; ")))}
        if current.dirty && !separate && !staged_additions_match_target(root,&current.origin,&resolved)?{
            return Err(format!("Есть локальные изменения, не совпадающие с целевой ревизией (первые 10 путей): {}",current.changed_paths.join("; ")))
        }
        let mut expected_branch=p.branch.clone();
        let updated=if separate {
            // Never stash, reset, clean or switch a checkout containing local work.
            std::fs::create_dir_all(&parent).map_err(|e|e.to_string())?;
            let name=root.file_name().and_then(|v|v.to_str()).ok_or("Некорректное имя проекта")?;
            let tag:String=name.chars().take(3).collect();
            let common=git(root,&["rev-parse","--path-format=absolute","--git-common-dir"])?;
            let short=resolved.get(..8).ok_or("Некорректный SHA")?;
            let mut selected=None;
            for i in 0..100 {
                let target=parent.join(if i==0{format!("{tag}-{short}")}else{format!("{tag}-{short}-{i}")});
                if matches!(std::fs::symlink_metadata(&target),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound){
                    let path=target.to_str().ok_or("Некорректный путь отдельной сборки")?;
                    git(root,&["-c","core.hooksPath=/dev/null","worktree","add","--detach","--",path,&resolved])?;
                    selected=Some(target);break;
                }
                if let Ok(candidate)=inspect(target.to_string_lossy().into_owned()){
                    if candidate.sha==resolved&&candidate.branch=="HEAD"&&!candidate.dirty&&git(&target,&["rev-parse","--path-format=absolute","--git-common-dir"]).ok().as_deref()==Some(common.as_str()){
                        selected=Some(target);break;
                    }
                }
            }
            let target=selected.ok_or("Не найдена безопасная рабочая копия")?;
            let created=inspect(target.to_string_lossy().into_owned())?;
            if created.sha!=resolved||created.dirty{return Err("Отдельная рабочая копия не прошла проверку".into())}
            created
        }else{
            if switching{
                expected_branch=switch_clean_checkout(root,&resolved,target_ref.as_deref().ok_or("Не указана удалённая ветка")?)?;
            }else{update_clean_checkout(root,&p.branch,&p.sha,&resolved,target_ref.as_deref())?;}
            inspect(p.workspace.clone())?
        };
        if updated.sha!=resolved||updated.dirty{return Err("Результат не соответствует подтверждённому SHA или рабочая копия изменена.".into())}
        if !separate {
            if !same_workspace(Path::new(&updated.workspace),root)||updated.branch!=expected_branch{return Err("Обновление изменило путь или ветку рабочей папки".into())}
            let _registry=PROJECTS_LOCK.lock().map_err(|e|e.to_string())?;
            let mut list=read_project_entries()?;
            if let Some(entry)=list.iter_mut().find(|v|same_workspace(Path::new(&v.workspace),root)){*entry=updated.clone();}
            // Не меняем порядок сохранённых проектов и не регистрируем временные копии.
            write_json(&config_file("projects.json")?,&list)?;
        }
        drop(guard);Ok(updated)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn inspect_project(workspace:String)->Result<Project,String>{
    tauri::async_runtime::spawn_blocking(move||inspect(workspace)).await.map_err(|e|e.to_string())?
}
// Convert verbatim paths only at external-tool boundaries.
fn external_path(path:&Path)->PathBuf{
    let value=path.to_string_lossy();
    if let Some(rest)=value.strip_prefix(r"\\?\UNC\"){return PathBuf::from(format!(r"\\{}",rest))}
    if let Some(rest)=value.strip_prefix(r"\\?\"){
        if rest.as_bytes().get(1)==Some(&b':'){return PathBuf::from(rest)}
    }
    path.to_path_buf()
}
// Reserve the full nested Vulkan shader CMake path, not just the worktree root.
fn native_short_path_required(root:&Path,target:&str)->bool{
    let predicted=external_path(root).join(target).join("release/build/llama-cpp-sys-2/0000000000000000/out/build/ggml/src/ggml-vulkan/vulkan-shaders-gen-prefix/src/vulkan-shaders-gen-build/CMakeFiles/CMakeScratch/TryCompile-000000/CMakeFiles/cmTC_00000.dir/testCCompiler.c.obj");
    // Leave room beneath CMake's Windows object path budget for longer generated names.
    predicted.to_string_lossy().encode_utf16().count()>240
}
#[test]
fn native_path_budget_includes_nested_shader_build(){
    assert!(native_short_path_required(Path::new(r"C:\Users\dreamkin\Desktop\drmBuildManager\worktrees\drm-b9e75216"),".dbm-vk"));
    assert!(!native_short_path_required(Path::new("Z:/"),".dbm-vk"));
    assert!(native_short_path_required(Path::new("C:/some/worktree"),"a-very-long-custom-native-target-directory"));
}
// Support both Cargo release/build/llama-cpp-sys-2-<hash> and the newer
// release/build/llama-cpp-sys-2/<hash> layout. Only inspect real directories.
fn native_build_entries(target:&Path)->Result<Vec<PathBuf>,String>{
    let dir=target.join("release").join("build");
    if !dir.exists(){return Ok(Vec::new())}
    let mut result=Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e|e.to_string())?{
        let entry=entry.map_err(|e|e.to_string())?;
        if !entry.file_type().map_err(|e|e.to_string())?.is_dir(){continue}
        let name=entry.file_name();let name=name.to_string_lossy();
        if name.starts_with("llama-cpp-sys-2-"){result.push(entry.path());}
        else if name=="llama-cpp-sys-2"{
            for child in std::fs::read_dir(entry.path()).map_err(|e|e.to_string())?{
                let child=child.map_err(|e|e.to_string())?;
                if child.file_type().map_err(|e|e.to_string())?.is_dir(){result.push(child.path());}
            }
        }
    }
    Ok(result)
}
// CMake caches absolute paths; never reuse a generated tree under a different drive spelling.
fn cmake_cache_matches(cache:&str, expected:&Path)->bool{
    let normalize=|s:&str|s.replace('\\',"/").trim_end_matches('/').to_ascii_lowercase();
    cache.lines().find_map(|line|line.strip_prefix("CMAKE_CACHEFILE_DIR:INTERNAL="))
        .map(|v|normalize(v)==normalize(&expected.to_string_lossy())).unwrap_or(false)
}
fn migrate_native_cmake(target:&Path)->Result<Vec<PathBuf>,String>{
    let mut moved=Vec::new();
    for entry in native_build_entries(target)?{
        let build=entry.join("out").join("build");
        let nested=build.join("ggml/src/ggml-vulkan/vulkan-shaders-gen-prefix/src/vulkan-shaders-gen-build");
        if !build.is_dir(){continue}
        let canonical_target=target.canonicalize().map_err(|e|e.to_string())?;
        let canonical_build=build.canonicalize().map_err(|e|e.to_string())?;
        if !canonical_build.starts_with(&canonical_target){return Err("Native CMake migration: generated directory escapes target".into())}
        let mut stale=!build.join("CMakeCache.txt").is_file();
        for folder in [&build,&nested]{
            let cache=folder.join("CMakeCache.txt");
            if cache.is_file(){
                let contents=std::fs::read_to_string(&cache).map_err(|e|e.to_string())?;
                stale |= !cmake_cache_matches(&contents,folder);
            }
        }
        if stale{
            let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
            let backup=build.with_file_name(format!("build.dbm-path-backup-{nonce}"));
            std::fs::rename(&build,&backup).map_err(|e|format!("Native CMake migration {}: {e}",build.display()))?;
            moved.push(backup);
        }
    }
    Ok(moved)
}
#[test]
fn native_cmake_path_migration_contract(){
    assert!(!cmake_cache_matches("CMAKE_CACHEFILE_DIR:INTERNAL=C:/long/out/build\n",Path::new("Z:/out/build")));
    assert!(cmake_cache_matches("CMAKE_CACHEFILE_DIR:INTERNAL=Z:/out/build\n",Path::new("z:/out/build")));
    let root=std::env::temp_dir().join(format!("dbm-migration-{}",std::process::id()));
    let build=root.join("release/build/llama-cpp-sys-2-fixture/out/build");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("CMakeCache.txt"),"CMAKE_CACHEFILE_DIR:INTERNAL=C:/old/build\n").unwrap();
    let nested_layout=root.join("release/build/llama-cpp-sys-2/579c899958a99915/out/build");
    std::fs::create_dir_all(&nested_layout).unwrap();
    std::fs::write(nested_layout.join("CMakeCache.txt"),"CMAKE_CACHEFILE_DIR:INTERNAL=C:/old/build\n").unwrap();
    std::fs::write(root.join("keep.txt"),"cache").unwrap();
    let moved=migrate_native_cmake(&root).unwrap();
    assert_eq!(moved.len(),2);
    assert!(moved.iter().all(|path|path.join("CMakeCache.txt").is_file()));
    assert!(!build.exists());
    assert!(!nested_layout.exists());
    assert!(root.join("keep.txt").is_file());
    assert!(migrate_native_cmake(&root).unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(windows)]
struct NativeDrive { drive: String, root: PathBuf }
#[cfg(windows)]
impl NativeDrive {
    fn new(root:&Path)->Result<Self,String>{
        use std::os::windows::process::CommandExt;
        let root=external_path(root);
        for letter in (b'R'..=b'Z').rev(){
            let drive=format!("{}:",letter as char);
            let alias=PathBuf::from(format!("{}\\",drive));
            if alias.exists(){continue}
            let status=Command::new("subst.exe").arg(&drive).arg(&root).creation_flags(0x08000000).status().map_err(|e|e.to_string())?;
            if !status.success(){continue}
            let guard=Self{drive,root:alias};
            if guard.root.canonicalize().ok()==root.canonicalize().ok() && guard.root.is_dir(){return Ok(guard)}
            return Err("Native short drive mapping verification failed".into())
        }
        Err("Native short drive: no available drive letter".into())
    }
}
#[cfg(windows)]
impl Drop for NativeDrive {
    fn drop(&mut self){
        use std::os::windows::process::CommandExt;
        let _=Command::new("subst.exe").arg(&self.drive).arg("/d").creation_flags(0x08000000).status();
    }
}
#[test]
fn external_windows_path_normalization(){
    assert_eq!(external_path(Path::new(r"\\?\C:\Builder\dependencies")),PathBuf::from(r"C:\Builder\dependencies"));
    assert_eq!(external_path(Path::new(r"\\?\UNC\server\share")),PathBuf::from(r"\\server\share"));
}
fn config_file(file:&str)->Result<PathBuf,String>{
    if let Some(dir)=std::env::var_os("DBM_CONFIG_DIR"){
        return Ok(external_path(Path::new(&dir)).join(file))
    }
    Ok(external_path(std::env::current_exe().map_err(|e|e.to_string())?.parent().ok_or("Не найдена папка приложения")?).join(file))
}
fn write_json<T:Serialize>(path:&Path,value:&T)->Result<(),String>{
    let bytes=serde_json::to_vec_pretty(value).map_err(|e|e.to_string())?;
    let parent=path.parent().ok_or("Нет родительского каталога JSON")?;
    let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
    let tmp=parent.join(format!(".dbm-json-{}-{nonce}.part",std::process::id()));
    let result=(||->std::io::Result<()>{
        let mut f=std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp)?;
        f.write_all(&bytes)?;f.sync_all()?;drop(f);
        std::fs::rename(&tmp,path)
    })();
    if result.is_err(){let _=std::fs::remove_file(&tmp);}
    result.map_err(|e|e.to_string())
}
#[tauri::command]
fn runtime_info()->String { format!("{} / {}",std::env::consts::OS,std::env::consts::ARCH) }
#[tauri::command]
fn app_version(app:tauri::AppHandle)->String{app.package_info().version.to_string()}

#[tauri::command]
async fn builder_self_diagnostics(app:tauri::AppHandle,dev:tauri::State<'_,dev_mode::DevState>)->Result<serde_json::Value,String>{
    let version=app.package_info().version.to_string();
    let dev_active=dev.active();
    tauri::async_runtime::spawn_blocking(move || {
        let path=std::env::current_exe().map_err(|e|e.to_string())?;
        let sha256=file_sha256(&path)?;
        Ok(serde_json::json!({"path":path.to_string_lossy(),"version":version,"sha256":sha256,"devSession":std::env::var_os("DBM_DEV_SESSION").is_some(),"devActive":dev_active,"channel":"UNKNOWN","physicalAcceptance":"NOT_RUN"}))
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn builder_public_provenance()->Result<serde_json::Value,String>{
    if std::env::var_os("DBM_OFFLINE").is_some(){return Err("Офлайн-режим".into())}
    tauri::async_runtime::spawn_blocking(move || {
        let path=std::env::current_exe().map_err(|e|e.to_string())?;
        let sha256=file_sha256(&path)?;
        Ok(app_update::public_exe_provenance(&sha256))
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
fn app_build_timestamp()->u64{option_env!("DBM_BUILD_TIMESTAMP").and_then(|v|v.parse().ok()).unwrap_or(0)}
// Identity is the full, canonical checkout path. Origin is not a unique project ID.
static PROJECTS_LOCK:Mutex<()>=Mutex::new(());
fn path_identity(path:&Path)->String{
    let p=path.canonicalize().unwrap_or_else(|_|path.to_path_buf());
    external_path(&p).to_string_lossy().replace('/',"\\").to_lowercase()
}
fn same_workspace(a:&Path,b:&Path)->bool{path_identity(a)==path_identity(b)}
fn managed_workspace(path:&Path,parent:&Path)->bool{
    // Match only the Builder-owned directory and its generated names.
    let Some(name)=path.file_name().and_then(|v|v.to_str()) else{return false};
    let Some((offset,_))=name.char_indices().nth(3) else{return false};
    let (prefix,rest)=name.split_at(offset);
    let Some(rest)=rest.strip_prefix('-') else{return false};
    let mut parts=rest.split('-');
    let Some(sha)=parts.next() else{return false};
    let suffix=parts.next();
    prefix.chars().count()==3&&sha.len()==8&&sha.bytes().all(|b|b.is_ascii_hexdigit())&&
        suffix.is_none_or(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_digit()))&&parts.next().is_none()&&
        path.parent().is_some_and(|p|same_workspace(p,parent))
}
fn original_workspace(copy:&Path,parent:&Path)->Result<PathBuf,String>{
    if !managed_workspace(copy,parent){return Err("Не служебная копия Builder".into())}
    // Git itself identifies the primary worktree. No guessed origin/name match.
    let worktrees=git(copy,&["worktree","list","--porcelain","-z"])?;
    let primary=worktrees.split('\0').next().and_then(|v|v.strip_prefix("worktree ")).ok_or("Git не сообщил исходную папку")?;
    let root=PathBuf::from(primary).canonicalize().map_err(|e|e.to_string())?;
    if managed_workspace(&root,parent)||same_workspace(&root,copy){return Err("Исходная папка недоступна".into())}
    let common=git(copy,&["rev-parse","--path-format=absolute","--git-common-dir"])?;
    let other=git(&root,&["rev-parse","--path-format=absolute","--git-common-dir"])?;
    if !same_workspace(Path::new(&common),Path::new(&other)){return Err("Git common-dir не совпадает".into())}
    Ok(external_path(&root))
}
fn primary_projects(entries:Vec<Project>,parent:&Path)->Vec<Project>{
    let mut result:Vec<Project>=Vec::new();
    for entry in &entries{
        let path=Path::new(&entry.workspace);
        let candidate=if managed_workspace(path,parent){
            let Ok(root)=original_workspace(path,parent) else{continue};
            if let Some(saved)=entries.iter().find(|p|same_workspace(Path::new(&p.workspace),&root)){saved.clone()}
            else{let Ok(p)=inspect(root.to_string_lossy().into_owned()) else{continue};p}
        }else{entry.clone()};
        if !result.iter().any(|p|same_workspace(Path::new(&p.workspace),Path::new(&candidate.workspace))){result.push(candidate)}
    }
    result
}
#[test]
fn legacy_worktrees_recover_primary_without_merging_equal_origins_or_touching_files(){
    let base=std::env::temp_dir().join(format!("dbm-workspace-recovery-{}",std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let root=base.join("selected").join("drmLLMstudio");
    let other=base.join("other").join("drmLLMstudio");
    let parent=base.join("worktrees");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&parent).unwrap();
    git(&root,&["init","-b","main"]).unwrap();
    git(&root,&["config","user.name","Fixture"]).unwrap();
    git(&root,&["config","user.email","fixture@example.invalid"]).unwrap();
    std::fs::write(root.join("main.rs"),"original").unwrap();
    git(&root,&["add","."]).unwrap();
    git(&root,&["commit","-m","old"]).unwrap();
    let old=git(&root,&["rev-parse","HEAD"]).unwrap();
    git(&root,&["remote","add","origin","https://example.invalid/drmLLMstudio.git"]).unwrap();
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    git(&root,&["clone","--",root.to_str().unwrap(),other.to_str().unwrap()]).unwrap();
    git(&other,&["remote","set-url","origin","https://example.invalid/drmLLMstudio.git"]).unwrap();
    let copies=[parent.join(format!("drm-{}",&old[..8])),parent.join(format!("drm-{}-1",&old[..8]))];
    for copy in &copies{git(&root,&["worktree","add","--detach","--",copy.to_str().unwrap(),&old]).unwrap();}
    std::fs::write(root.join("main.rs"),"modified").unwrap();
    std::fs::write(root.join("notes.txt"),"untracked").unwrap();
    let entries=vec![inspect(copies[1].to_string_lossy().into_owned()).unwrap(),
        inspect(copies[0].to_string_lossy().into_owned()).unwrap(),inspect(other.to_string_lossy().into_owned()).unwrap()];
    let before=git(&root,&["worktree","list","--porcelain"]).unwrap();
    let recovered=primary_projects(entries,&parent);
    assert_eq!(recovered.len(),2);
    assert!(same_workspace(Path::new(&recovered[0].workspace),&root));
    assert!(same_workspace(Path::new(&recovered[1].workspace),&other));
    assert_eq!(recovered[0].branch,"main");
    assert_eq!(recovered[0].sha,old);
    assert!(recovered[0].dirty);
    assert_eq!(git(&root,&["worktree","list","--porcelain"]).unwrap(),before);
    assert_eq!(std::fs::read_to_string(root.join("main.rs")).unwrap(),"modified");
    assert_eq!(std::fs::read_to_string(root.join("notes.txt")).unwrap(),"untracked");
    for copy in &copies{assert!(copy.is_dir());}
    std::fs::remove_dir_all(base).unwrap();
}
fn read_project_entries()->Result<Vec<Project>,String>{
    match std::fs::read_to_string(config_file("projects.json")?){
        Ok(s)=>serde_json::from_str(&s).map_err(|e|e.to_string()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(vec![]),
        Err(e)=>Err(e.to_string())
    }
}
#[tauri::command]
async fn list_projects()->Result<Vec<Project>,String>{
    tauri::async_runtime::spawn_blocking(move||Ok(primary_projects(read_project_entries()?,&config_file("worktrees")?))).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn save_project(workspace:String)->Result<Vec<Project>,String>{
    let p=inspect_project(workspace).await?;
    let _registry=PROJECTS_LOCK.lock().map_err(|e|e.to_string())?;
    let parent=config_file("worktrees")?;
    if managed_workspace(Path::new(&p.workspace),&parent){
        return Err("Служебную копию нельзя добавить в список проектов. Выберите исходный репозиторий.".into())
    }
    let mut list=read_project_entries()?;
    list.retain(|v|!same_workspace(Path::new(&v.workspace),Path::new(&p.workspace)));
    list.insert(0,p);
    write_json(&config_file("projects.json")?,&list)?;
    Ok(primary_projects(list,&parent))
}
#[tauri::command]
fn remove_project(workspace:String)->Result<Vec<Project>,String>{
    let _registry=PROJECTS_LOCK.lock().map_err(|e|e.to_string())?;
    let mut list=read_project_entries()?;
    let parent=config_file("worktrees")?;
    let target=Path::new(&workspace);
    // Also forget aliases of this primary project, otherwise recovery would resurrect it.
    list.retain(|p|{
        let path=Path::new(&p.workspace);
        !same_workspace(path,target)&&!original_workspace(path,&parent).is_ok_and(|root|same_workspace(&root,target))
    });
    write_json(&config_file("projects.json")?,&list)?;
    Ok(primary_projects(list,&parent))
}
#[tauri::command]
async fn cleanup_service_projects(confirmed:bool)->Result<Vec<Project>,String>{
    if !confirmed{return Err("Требуется подтверждение очистки списка".into())}
    tauri::async_runtime::spawn_blocking(move||{
        let _registry=PROJECTS_LOCK.lock().map_err(|e|e.to_string())?;
        let list=primary_projects(read_project_entries()?,&config_file("worktrees")?);
        // Only registry metadata: never remove/prune worktrees or user files.
        write_json(&config_file("projects.json")?,&list)?;
        Ok(list)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn load_settings()->Result<Settings,String>{
    match std::fs::read_to_string(config_file("settings.json")?){
        Ok(s)=>serde_json::from_str(&s).map_err(|e|e.to_string()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(Settings::default()),
        Err(e)=>Err(e.to_string())
    }
}
#[tauri::command]
fn save_settings(settings:Settings)->Result<Settings,String>{
    if !["dark","light","system"].contains(&settings.theme.as_str()){return Err("Недопустимая тема".into())}
    if ![0,1,2,4].contains(&settings.native_jobs){return Err("Допустимое число задач: профиль, 1, 2 или 4".into())}
    write_json(&config_file("settings.json")?,&settings)?;
    Ok(settings)
}
#[tauri::command]
async fn choose_workspace(app:tauri::AppHandle)->Result<Option<String>,String>{
    use tauri_plugin_dialog::DialogExt;
    let (tx,rx)=std::sync::mpsc::channel();
    app.dialog().file().set_title("Выберите папку Git-проекта").pick_folder(move|folder|{let _=tx.send(folder);});
    tauri::async_runtime::spawn_blocking(move||match rx.recv().map_err(|e|e.to_string())?{
        Some(folder)=>Ok(Some(folder.into_path().map_err(|e|e.to_string())?.to_string_lossy().into_owned())),
        None=>Ok(None)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn choose_output(app:tauri::AppHandle)->Result<Option<String>,String>{choose_workspace(app).await}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
struct ProfileChoice { id:String,name:String,source_sha:String,#[serde(skip_serializing_if="Option::is_none")] source_ref:Option<String>,#[serde(skip_serializing_if="Option::is_none")] resolution_error:Option<String>,steps:usize,compatible:bool }
fn profile_folder()->Result<PathBuf,String>{
 let folder=config_file("profiles")?;
 let historical=folder.join("drmllmstudio-historical");
 std::fs::create_dir_all(&historical).map_err(|e|e.to_string())?;
 profile_recovery::install(&folder,"drmllmstudio-historical","profile.json",include_bytes!("../../profiles/drmllmstudio-historical/profile.json"))?;
 let modular=folder.join("drmllmstudio-modular-745");
 std::fs::create_dir_all(&modular).map_err(|e|e.to_string())?;
 for (name,bytes) in [
 ("profile.json",include_bytes!("../../profiles/drmllmstudio-modular-745/profile.json").as_slice()),
 ("acquire_release.py",include_bytes!("../../tools/modular/acquire_release.py").as_slice()),
 ("import_release.py",include_bytes!("../../tools/modular/import_release.py").as_slice()),
 ("studio-preview-745.json",include_bytes!("../../tools/modular/studio-preview-745.json").as_slice())] {
 profile_recovery::install(&folder,"drmllmstudio-modular-745",name,bytes)?;
 }
 let local=folder.join("drmllmstudio-modular-local");
 std::fs::create_dir_all(&local).map_err(|e|e.to_string())?;
 for (name,bytes) in [
 ("profile.json",include_bytes!("../../profiles/drmllmstudio-modular-local/profile.json").as_slice()),
 ("materialize.py",include_bytes!("../../tools/modular/materialize.py").as_slice()),
 ("studio-preview-745.json",include_bytes!("../../tools/modular/studio-preview-745.json").as_slice())] {
 profile_recovery::install(&folder,"drmllmstudio-modular-local",name,bytes)?;
 }
 // Independent profile for the current accepted Studio source, never overwrite
 // the older release-pinned profile during Git synchronization.
 let stable=folder.join("drmllmstudio-stable-038");
 std::fs::create_dir_all(&stable).map_err(|e|e.to_string())?;
 for (name,bytes) in [
 ("profile.json",include_bytes!("../../profiles/drmllmstudio-stable-038/profile.json").as_slice()),
 ("stable_runtime_038.py",include_bytes!("../../tools/modular/stable_runtime_038.py").as_slice()),
 ("studio-stable-038.json",include_bytes!("../../tools/modular/studio-stable-038.json").as_slice())] {
 profile_recovery::install(&folder,"drmllmstudio-stable-038",name,bytes)?;
 }
 studio::install(&folder)?;
 Ok(folder)
}
fn profile_file(id:&str)->Result<PathBuf,String>{
 if id.is_empty() || id.len()>100 || !id.chars().all(|c|c.is_ascii_alphanumeric()||c=='-'||c=='_'){return Err("Недопустимый ID профиля".into())}
 let file=profile_folder()?.join(id).join("profile.json");
 if !file.is_file(){return Err(format!("Профиль не найден: {id}"))}
 studio::validate_generated_profile_file(id,&file)?;Ok(file)
}
#[tauri::command]
async fn sync_release_profile(workspace:String,state:tauri::State<'_,AppState>)->Result<String,String>{
 let shared=state.0.clone();
 tauri::async_runtime::spawn_blocking(move||{
 let guard=shared.lock().map_err(|e|e.to_string())?;
 if guard.running||guard.updating{return Err("Сборка или обновление выполняется".into())}
 let project=inspect(workspace)?;
 let folder=profile_folder()?;
 let repo=project.origin.trim().to_ascii_lowercase();
 if !is_studio_repo(repo.trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/')){return Ok("Другой репозиторий".into())}
 let root=Path::new(&project.workspace);
 let mut revisions=vec![project.sha.clone()];
 if let Ok(sha)=git(root,&["rev-parse","--verify","--end-of-options","refs/remotes/origin/main^{commit}"]){
    if !revisions.contains(&sha){revisions.insert(0,sha);}
 }
 let mut messages=Vec::new();
 let mut verified=false;
 for sha in revisions {
    match studio::prepare_release_profile(&folder,root,&sha){
        Ok(message)=>{verified=true;messages.push(message);},
        Err(error)=>messages.push(format!("Профиль {}: {error}",&sha[..12])),
    }
 }
 // Keep the historical channel available, without letting it replace the
 // exact local or checked release profile.
 if !verified{
    match app_update::sync_studio_profile(&folder,root){
        Ok(message)=>messages.push(message),
        Err(error)=>messages.push(format!("Исторический профиль: {error}")),
    }
 }
 Ok(messages.join(" · "))
 }).await.map_err(|e|e.to_string())?
}
fn read_profile(id:&str)->Result<BuildProfile,String>{serde_json::from_str(&std::fs::read_to_string(profile_file(id)?).map_err(|e|e.to_string())?).map_err(|e|e.to_string())}
#[tauri::command]
async fn list_build_profiles(workspace:String)->Result<Vec<ProfileChoice>,String>{
 tauri::async_runtime::spawn_blocking(move||{
 let project=inspect(workspace)?;let mut found=Vec::new();let folder=profile_folder()?;
 if !folder.exists(){return Ok(found)}
 #[cfg(windows)]
 {
    let origin=project.origin.trim().to_ascii_lowercase();
    if is_studio_repo(origin.trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/')){
        prewarm_studio_msvc();
        if !project.dirty && !studio::has_builtin_source(&project.sha) {
            let id=format!("{}{}",studio::DEV_PREFIX,project.sha);
            if !folder.join(&id).join("profile.json").is_file(){
                if let Err(error)=studio::prepare_dev(&folder,Path::new(&project.workspace),&project.sha){
                    found.push(ProfileChoice{id,name:"Studio · локальная сборка".into(),source_sha:project.sha.clone(),source_ref:None,resolution_error:Some(error),steps:0,compatible:false});
                }
            }
        }
    }
 }
 for entry in std::fs::read_dir(folder).map_err(|e|e.to_string())?{
 let entry=entry.map_err(|e|e.to_string())?;
 if !entry.file_type().map_err(|e|e.to_string())?.is_dir(){continue}
 let id=entry.file_name().to_string_lossy().to_string();
 if id.strip_prefix(studio::DEV_PREFIX).is_some_and(|sha|sha!=project.sha){continue}
 if let Ok(build)=read_profile(&id){
  if !build.matches_repository(&project.origin){continue}
  let source_ref=build.source_ref.clone();
  let (source_sha,resolution_error)=match build.resolve_source_sha(Path::new(&project.workspace)) {
   Ok(sha)=>(sha,None),
   Err(e)=>(String::new(),Some(format!("Профиль {id}: {e}"))),
  };
  let mut resolution_error=resolution_error;
  let matching=!source_sha.is_empty()&&source_sha.eq_ignore_ascii_case(&project.sha);
  // A recipe with the right SHA but invalid tag/contract must not enable
  // Build or Launch. Check current release, not every unrelated old profile.
  if matching{
   if let Err(error)=studio::check_tag(Path::new(&project.workspace),&build){resolution_error=Some(error);}
  }
  let compatible=matching&&resolution_error.is_none();
  let label=if studio::is_release_profile(&build){
    format!("Studio {} · {}",build.release_tag.as_deref().unwrap_or("?"),source_sha.get(..12).unwrap_or("—"))
  }else{studio::profile_name(&id)};
  found.push(ProfileChoice{id:id.clone(),name:label,source_sha,source_ref,resolution_error,steps:build.steps.len(),compatible})
 }
 }
 found.sort_by(|a,b|b.compatible.cmp(&a.compatible).then(a.name.cmp(&b.name)));Ok(found)
 }).await.map_err(|e|e.to_string())?
}
#[derive(Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
struct BuildProfile {
    #[serde(default)] repository:Option<String>,
    #[serde(default)] source_sha:Option<String>,
    #[serde(default)] source_ref:Option<String>,
    #[serde(default)] release_tag:Option<String>,
    steps:Vec<BuildStep>,
    outputs:Vec<BuildOutput>,
    #[serde(default)] prerequisites:HashMap<String,String>,
}
impl BuildProfile {
    fn matches_repository(&self,origin:&str)->bool {
        let Some(expected)=&self.repository else{
            return cfg!(test) || (std::env::var("CI").as_deref()==Ok("true") && std::env::var_os("DBM_CI_GUI_WORKSPACE").is_some())
        };
        let normalize=|value:&str|{
            let normalized=value.trim().to_ascii_lowercase();
            normalized.trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/').to_string()
        };
        let expected=normalize(expected);
        let actual=normalize(origin);
        actual==expected
            ||actual==format!("https://github.com/{expected}")
            ||actual==format!("git@github.com:{expected}")
            ||actual==format!("ssh://git@github.com/{expected}")
    }
    fn resolve_source_sha(&self,root:&Path)->Result<String,String> {
        match (&self.source_sha,&self.source_ref) {
            (Some(sha),None)=>{
                if sha.len()!=40||!sha.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Некорректный sourceSha".into())}
                Ok(sha.clone())
            }
            (None,Some(reference))=>{
                if !["refs/heads/","refs/remotes/origin/","refs/tags/"].iter().any(|prefix|reference.starts_with(prefix)){return Err("Недопустимый sourceRef".into())}
                let resolved=git(root,&["rev-parse","--verify","--end-of-options",&format!("{reference}^{{commit}}")])?;
                if resolved.len()!=40||!resolved.bytes().all(|b|b.is_ascii_hexdigit()){return Err("sourceRef не разрешился в SHA коммита".into())}
                Ok(resolved)
            }
            _=>Err("Профиль должен содержать ровно один sourceSha или sourceRef".into()),
        }
    }
}
#[derive(Deserialize,Serialize)]
struct BuildOutput {kind:String,path:String}
#[derive(Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
struct BuildStep {
    operation:String,cwd:String,
    #[serde(default)] executable:String,
    #[serde(default)] args:Vec<String>,
    #[serde(default)] env:HashMap<String,String>,
    #[serde(default)] to:String,
    #[serde(default)] from:String,
    #[serde(default)] component:String,
    #[serde(default)] production_only:bool,
}
fn emit(app:&tauri::AppHandle,kind:&str,message:String,step:usize){
    let _=app.emit("builder-event",BuildEvent{kind:kind.to_string(),message,step});
}
fn safe_relative(root:&Path,rel:&str)->Result<PathBuf,String>{
    use std::path::Component;
    let path=Path::new(rel);
    if path.is_absolute()||path.components().any(|c|!matches!(c,Component::Normal(_)|Component::CurDir)){return Err("Некорректный относительный путь в профиле".into())}
    let canonical_root=root.canonicalize().map_err(|e|format!("Путь проекта {}: {e}",root.display()))?;
    let full=canonical_root.join(path);
    // Resolve the closest existing ancestor too, including a symlink/junction
    // above a not-yet-created output file.
    for ancestor in full.ancestors(){
        match std::fs::symlink_metadata(ancestor){
            Ok(_)=>{
                let canonical=ancestor.canonicalize().map_err(|e|e.to_string())?;
                if !canonical.starts_with(&canonical_root){return Err(format!("Выход за пределы проекта: {} (root {})",canonical.display(),canonical_root.display()))}
                break;
            }
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,
            Err(e)=>return Err(e.to_string()),
        }
    }
    Ok(full)
}

#[test]
fn safe_relative_accepts_external_root(){
    let root=std::env::temp_dir().canonicalize().unwrap();
    let plain=external_path(&root);
    assert_eq!(safe_relative(&plain,"not-yet-created").unwrap(),root.join("not-yet-created"));
    assert!(safe_relative(&plain,"../escape").is_err());
}
#[test]
fn verify_wildcard_with_plain_root(){
    let root=std::env::temp_dir().join(format!("dbm-wildcard-{}",std::process::id()));
    std::fs::create_dir_all(root.join("bundle")).unwrap();
    std::fs::write(root.join("bundle/setup.exe"),b"fixture").unwrap();
    let outputs:Vec<BuildOutput>=serde_json::from_value(serde_json::json!([{"kind":"nsis","path":"bundle/*.exe"}])).unwrap();
    assert_eq!(verify_outputs(&external_path(&root.canonicalize().unwrap()),&outputs).unwrap().len(),1);
    std::fs::remove_dir_all(root).unwrap();
}
fn verify_outputs(root:&Path, outputs:&[BuildOutput])->Result<Vec<(PathBuf,u64)>,String>{
    if outputs.is_empty(){return Err("Профиль не содержит выходных файлов".into())}
    let mut result=Vec::new();
    for output in outputs {
        let paths=if let Some(dir)=output.path.strip_suffix("/*.exe"){
            let dir=safe_relative(root,dir)?;
            let mut found=Vec::new();
            for entry in std::fs::read_dir(dir).map_err(|e|e.to_string())? {
                let p=entry.map_err(|e|e.to_string())?.path();
                if p.extension().and_then(|x|x.to_str()).map(|x|x.eq_ignore_ascii_case("exe")).unwrap_or(false) {
                    let canonical_root=root.canonicalize().map_err(|e|e.to_string())?;
                    let canonical_file=p.canonicalize().map_err(|e|e.to_string())?;
                    let rel=canonical_file.strip_prefix(&canonical_root).map_err(|e|format!("Output outside project: {}: {e}",p.display()))?;
                    found.push(safe_relative(root,&rel.to_string_lossy())?);
                }
            }
            found
        }else{vec![safe_relative(root,&output.path)?]};
        if paths.is_empty() || (output.kind=="nsis" && paths.len()!=1){return Err(format!("Не найден однозначный результат: {}",output.path))}
        for p in paths {
            let m=std::fs::metadata(&p).map_err(|e|format!("{}: {e}",p.display()))?;
            if !m.is_file() || m.len()==0 {return Err(format!("Пустой или отсутствующий результат: {}",p.display()))}
            result.push((p,m.len()));
        }
    }
    Ok(result)
}
#[cfg(test)]
static ENV_LOCK: Mutex<()> = Mutex::new(());
#[cfg(test)]
mod native_tests {
    use super::*;
    #[test]
    fn builds_fixture_through_engine(){
        let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let root=std::env::temp_dir().join(format!("dbm-engine-test-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let root=root.canonicalize().unwrap();
        std::fs::write(root.join("main.rs"),"fn main(){println!(\"fixture\");}").unwrap();
        let profile:BuildProfile=serde_json::from_value(serde_json::json!({
            "sourceSha":"fixture",
            "steps":[{"operation":"process","cwd":".","executable":"rustc","args":["main.rs","-o","fixture.exe"]}],
            "outputs":[{"kind":"desktop","path":"fixture.exe"}]
        })).unwrap();
        #[cfg(windows)]
        let cache=MSVC_ACTIVATION.get_or_init(||Mutex::new(None));
        #[cfg(windows)]
        cache.lock().unwrap().take();
        let run=||{
            let log=Arc::new(Mutex::new(Vec::<String>::new()));
            let sink=log.clone();
            execute_profile(&root,&profile,Arc::new(Mutex::new(JobState::default())),None,Arc::new(move|_,message,_|sink.lock().unwrap().push(message))).unwrap();
            assert!(Command::new(root.join("fixture.exe")).output().unwrap().status.success());
            let messages=log.lock().unwrap().join("\n");
            println!("{messages}");
            assert!(messages.contains("fixture.exe"));
            messages
        };
        let first=run();
        #[cfg(windows)]
        {
            assert!(first.contains("MSVC: in-process activation cache primed"),"{first}");
            let second=run();
            assert!(second.contains("MSVC: in-process activation cache hit"),"{second}");
            assert!(!second.contains("activation cache primed"),"{second}");
            cache.lock().unwrap().take();
        }
        #[cfg(not(windows))]
        drop(first);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[cfg(windows)]
    fn profile_source_ref_resolves_and_rejects_invalid_sources(){
        let root=std::env::temp_dir().join(format!("dbm-source-ref-test-{}",std::process::id()));
        let _=std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root,&["init","-b","main","."]).unwrap();
        git(&root,&["config","user.email","builder-tests@localhost"]).unwrap();
        git(&root,&["config","user.name","Builder Tests"]).unwrap();
        std::fs::write(root.join("fixture.txt"),"fixture").unwrap();
        git(&root,&["add","fixture.txt"]).unwrap();
        git(&root,&["commit","-m","fixture"]).unwrap();
        let sha=git(&root,&["rev-parse","HEAD"]).unwrap();
        assert!(revision_is_sha(&sha).unwrap());
        assert_eq!(resolve_revision(&root,&sha,true).unwrap(),sha);
        assert!(revision_is_sha("main").is_err());
        let profile:BuildProfile=serde_json::from_value(serde_json::json!({"sourceRef":"refs/heads/main","steps":[],"outputs":[]})).unwrap();
        assert_eq!(profile.resolve_source_sha(&root).unwrap(),sha);
        let ambiguous:BuildProfile=serde_json::from_value(serde_json::json!({"sourceSha":sha,"sourceRef":"refs/heads/main","steps":[],"outputs":[]})).unwrap();
        assert!(ambiguous.resolve_source_sha(&root).is_err());
        let missing:BuildProfile=serde_json::from_value(serde_json::json!({"steps":[],"outputs":[]})).unwrap();
        assert!(missing.resolve_source_sha(&root).is_err());
        let invalid:BuildProfile=serde_json::from_value(serde_json::json!({"sourceRef":"main","steps":[],"outputs":[]})).unwrap();
        assert!(invalid.resolve_source_sha(&root).is_err());
        let owned:BuildProfile=serde_json::from_value(serde_json::json!({"repository":"dreamkinRU/drmBuildManager","sourceRef":"refs/heads/main","steps":[],"outputs":[]})).unwrap();
        assert!(owned.matches_repository("git@github.com:dreamkinRU/drmBuildManager.git"));
        assert!(owned.matches_repository("https://github.com/dreamkinRU/drmBuildManager.git"));
        assert!(owned.matches_repository("ssh://git@github.com/dreamkinRU/drmBuildManager.git"));
        assert!(!owned.matches_repository("https://github.com/dreamkinRU/drmLLMstudio"));
        assert!(!owned.matches_repository("https://example.com/dreamkinRU/drmBuildManager"));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn unchanged_copy_preserves_file_and_changed_copy_replaces_it(){
        let root=std::env::temp_dir().join(format!("dbm-copy-test-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let from=root.join("from");let to=root.join("to");
        std::fs::write(&from,vec![42u8;70000]).unwrap();
        assert!(copy_if_changed(&from,&to).unwrap());
        let modified=std::fs::metadata(&to).unwrap().modified().unwrap();
        assert!(!copy_if_changed(&from,&to).unwrap());
        assert_eq!(std::fs::metadata(&to).unwrap().modified().unwrap(),modified);
        let mut changed=vec![42u8;70000];changed[69999]=43;
        std::fs::write(&from,&changed).unwrap();
        assert!(copy_if_changed(&from,&to).unwrap());
        assert_eq!(std::fs::read(&to).unwrap(),changed);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn verifies_real_outputs(){
        let root=std::env::temp_dir().join(format!("dbm-output-test-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let root=root.canonicalize().unwrap();
        let outputs=vec![BuildOutput{kind:"desktop".into(),path:"app.exe".into()}];
        assert!(verify_outputs(&root,&outputs).is_err());
        std::fs::write(root.join("app.exe"),[]).unwrap();
        assert!(verify_outputs(&root,&outputs).is_err());
        std::fs::write(root.join("app.exe"),b"fixture").unwrap();
        assert_eq!(verify_outputs(&root,&outputs).unwrap()[0].1,7);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn manifest_steps_cover_pass_fail_and_cancellation(){
        let build:BuildProfile=serde_json::from_value(serde_json::json!({"steps":[
            {"operation":"process","cwd":".","executable":"cargo","args":["build"]},
            {"operation":"mkdir","cwd":".","to":"output"}
        ],"outputs":[]})).unwrap();
        let passed=vec![
            serde_json::json!({"kind":"step","step":1,"message":"1/2","elapsedMs":10}),
            serde_json::json!({"kind":"timing","step":1,"message":"Шаг 1/2: 5 мс","elapsedMs":15}),
            serde_json::json!({"kind":"step","step":2,"message":"2/2","elapsedMs":20}),
            serde_json::json!({"kind":"timing","step":2,"message":"Шаг 2/2: 7 мс","elapsedMs":27}),
            serde_json::json!({"kind":"timing","step":2,"message":"Все шаги профиля: 20 мс","elapsedMs":30})
        ];
        let steps=manifest_steps(&build,&passed,&Ok(()));
        assert_eq!(steps[0]["status"],"PASS");
        assert_eq!(steps[0]["exitCode"].as_i64(),Some(0));
        assert_eq!(steps[0]["durationMs"].as_u64(),Some(5));
        assert_eq!(steps[1]["status"],"PASS");
        assert!(steps[1]["exitCode"].is_null());
        assert_eq!(steps[1]["durationMs"].as_u64(),Some(7));
        let interrupted=vec![
            serde_json::json!({"kind":"step","step":1,"message":"1/2","elapsedMs":10}),
            serde_json::json!({"kind":"log","step":1,"message":"compiler output","elapsedMs":25})
        ];
        let failed=Err("Шаг 1 завершился с кодом Some(7)".to_string());
        let steps=manifest_steps(&build,&interrupted,&failed);
        assert_eq!(run_status(&failed),"FAIL");
        assert_eq!(steps[0]["status"],"FAIL");
        assert_eq!(steps[0]["exitCode"].as_i64(),Some(7));
        assert_eq!(steps[0]["durationMs"].as_u64(),Some(15));
        assert_eq!(steps[1]["status"],"NOT RUN");
        assert!(steps[1]["durationMs"].is_null());
        let cancelled=Err("Сборка остановлена".to_string());
        let steps=manifest_steps(&build,&interrupted,&cancelled);
        assert_eq!(run_status(&cancelled),"CANCELLED");
        assert_eq!(steps[0]["status"],"CANCELLED");
        assert!(steps[0]["exitCode"].is_null());
        assert_eq!(steps[1]["status"],"NOT RUN");
    }
    #[test]
    #[cfg(windows)]
    fn hashes_file_with_windows_powershell(){
        let root=std::env::temp_dir().join(format!("dbm hash test {}",std::process::id()));
        let _=std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path=root.join("profile data.json");
        std::fs::write(&path,b"abc").unwrap();
        assert_eq!(file_sha256(&path).unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[cfg(windows)]
    fn job_terminates_descendant(){
        let mut command=Command::new("powershell.exe");
        command.args(["-NoProfile","-NonInteractive","-Command","Start-Sleep -Seconds 2; $p=Start-Process ping.exe -ArgumentList '-n','60','127.0.0.1' -PassThru -WindowStyle Hidden; Write-Output $p.Id; Wait-Process -Id $p.Id"]).stdout(Stdio::piped()).stderr(Stdio::null());
        let (mut parent,job)=process_tree::Job::spawn(&mut command).unwrap();
        let mut reader=BufReader::new(parent.stdout.take().unwrap());
        let (tx,rx)=std::sync::mpsc::channel();
        std::thread::spawn(move||{let mut line=String::new();let _=reader.read_line(&mut line);let _=tx.send(line);});
        let pid=rx.recv_timeout(Duration::from_secs(15)).unwrap().trim().parse::<u32>().unwrap();
        job.terminate().unwrap();
        parent.wait().unwrap();
        let start=std::time::Instant::now();
        loop {
            let output=Command::new("tasklist.exe").args(["/FI",&format!("PID eq {pid}"),"/FO","CSV","/NH"]).output().unwrap();
            assert!(output.status.success());
            if !String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\"")){break}
            assert!(start.elapsed()<Duration::from_secs(10),"Descendant still alive");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    #[test]
    #[cfg(windows)]
    fn suspended_spawn_resumes_and_runs(){
        let mut command=Command::new("cmd.exe");
        command.args(["/C","echo complete"]).stdout(Stdio::piped());
        let (child,job)=process_tree::Job::spawn(&mut command).unwrap();
        let output=child.wait_with_output().unwrap();
        assert!(output.status.success(),"Resumed child failed: {:?}",output.status);
        assert!(String::from_utf8_lossy(&output.stdout).contains("complete"),
                "No stdout from suspended/resumed process");
        drop(job);
    }
    #[test]
    #[cfg(windows)]
    fn job_terminates_process(){
        let mut command=Command::new("ping.exe");
        command.args(["-n","60","127.0.0.1"]).stdout(Stdio::null()).stderr(Stdio::null());
        let (mut child,job)=process_tree::Job::spawn(&mut command).unwrap();
        job.terminate().unwrap();
        let start=std::time::Instant::now();
        loop{
            if let Some(status)=child.try_wait().unwrap(){assert!(!status.success());break}
            assert!(start.elapsed()<Duration::from_secs(10),"Stop timeout");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn run_profile(app:tauri::AppHandle,workspace:String,profile_id:String,state:Arc<Mutex<JobState>>,launch:bool,selected_sha:String)->Result<(),String>{
    let notify=Arc::new(move|kind:&str,message:String,step:usize|emit(&app,kind,message,step));
    run_profile_with_notify(notify,workspace,profile_id,state,launch,&selected_sha)
}
fn run_profile_with_notify(notify:Arc<dyn Fn(&str,String,usize)+Send+Sync>,workspace:String,profile_id:String,state:Arc<Mutex<JobState>>,launch:bool,selected_sha:&str)->Result<(),String>{
    let preflight_started=std::time::Instant::now();
    notify("info",format!("Локальная подготовка (без обновления исходников): {}",workspace),0);
    notify("info",format!("Чтение профиля: {}",profile_id),0);
    let profile_path=profile_file(&profile_id)?;
    let bytes=std::fs::read(&profile_path).map_err(|e|e.to_string())?;
    let profile_sha256=build_graph::digest(&bytes);
    let mut build:BuildProfile=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let mut git_costs=GitCosts::default();
    // Только повторная проверка установленного MSVC. Установка и активация
    // при промахе остаются за барьером проверки проекта и выбранного SHA.
    #[cfg(windows)]
    let (project,early_msvc)=std::thread::scope(|scope|{
        let validation=if build.repository.as_deref()==Some("dreamkinRU/drmLLMstudio") {
            std::thread::Builder::new().spawn_scoped(scope,validated_msvc_snapshot).ok()
        }else{None};
        let project=inspect_build_timed(workspace,Some(&build),&mut git_costs);
        (project,validation.and_then(|h|h.join().ok().flatten()))
    });
    #[cfg(not(windows))]
    let (project,early_msvc)=(inspect_build_timed(workspace,Some(&build),&mut git_costs),None);
    let project=project?;
    if selected_sha.len()!=40||!selected_sha.bytes().all(|b|b.is_ascii_hexdigit())||!selected_sha.eq_ignore_ascii_case(&project.sha){
        return Err("SHA изменился после выбора ревизии или не был выбран; повторите проверку проекта".into())
    }
    if state.lock().map_err(|e|e.to_string())?.cancel{return Err("Подготовка остановлена пользователем".into())}
    let root=PathBuf::from(&project.workspace);
    if !build.matches_repository(&project.origin){return Err("Профиль предназначен для другого репозитория".into())}
    if build.repository.is_some() && project.dirty{return Err("Есть локальные изменения: требуется отдельный чистый worktree".into())}
    let local_hash=local_inputs(&root,&build)?;
    let settings=load_settings()?;
    let jobs=settings.native_jobs;
    #[cfg(windows)]
    let jobs={
        let (used,limit)=process_tree::commit_bytes()?;
        let reserve=limit.saturating_sub(used);
        let cap=process_tree::native_cap(reserve);
        if jobs==0 {0} else {jobs.min(cap)}
    };
    if ![0,1,2,4].contains(&jobs){return Err("Некорректное число задач в настройках".into())}
    for step in &mut build.steps {
        if jobs!=0 && step.executable=="cargo" && step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL") {
            step.env.insert("CMAKE_BUILD_PARALLEL_LEVEL".into(),jobs.to_string());
        }
        #[cfg(windows)]
        if let Some(value)=step.env.get_mut("CMAKE_BUILD_PARALLEL_LEVEL"){
            let (used,limit)=process_tree::commit_bytes()?;
            let cap=process_tree::native_cap(limit.saturating_sub(used));
            let requested=value.parse::<u8>().map_err(|_|"Некорректная параллельность профиля")?;
            *value=requested.clamp(1,cap).to_string();
        }
        if let Some(value)=step.env.get("CMAKE_BUILD_PARALLEL_LEVEL") {notify("info",format!("Параллельность CMake: {value}"),0);}
    }
    let expected_sha=build.resolve_source_sha(&root)?;
    if !expected_sha.eq_ignore_ascii_case(&project.sha){return Err(format!("Профиль закреплён за SHA {}, выбранный проект — {}. Обновите профиль или выберите нужную ревизию.",expected_sha,project.sha))}
    // A compatible local pin is the build target, not a claim that origin/main is current.
    // The profile, source tree, toolchain and output receipts are still checked as before.
    if state.lock().map_err(|e|e.to_string())?.cancel{return Err("Подготовка остановлена пользователем".into())}
    let preflight_ms=preflight_started.elapsed().as_millis();
    let log_dir=config_file("logs")?;
    std::fs::create_dir_all(&log_dir).map_err(|e|format!("Создание папки журналов: {e}"))?;
    let timestamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
    let run_id=format!("{timestamp}-{}",std::process::id());
    let log_path=log_dir.join(format!("build-{run_id}.log"));
    let manifest_path=log_dir.join(format!("build-{run_id}.manifest.json"));
    let file=std::fs::OpenOptions::new().write(true).create_new(true).open(&log_path)
        .map_err(|e|format!("Открытие журнала: {e}"))?;
    let file=Arc::new(Mutex::new(file));
    let write_error:Arc<Mutex<Option<String>>>=Arc::new(Mutex::new(None));
    let events:Arc<Mutex<Vec<serde_json::Value>>>=Arc::new(Mutex::new(Vec::new()));
    let run_started=std::time::Instant::now();
    let failure=write_error.clone();
    let recorded=events.clone();
    let sink=notify.clone();
    let reporter:Reporter=Arc::new(move|kind,message,step|{
        match recorded.lock(){
            Ok(mut values)=>values.push(serde_json::json!({"kind":kind,"message":message,"step":step,"elapsedMs":run_started.elapsed().as_millis() as u64})),
            Err(_)=>if let Ok(mut slot)=failure.lock(){*slot=Some("Build event lock poisoned".into())}
        }
        let write_result=(||->std::io::Result<()>{
            let mut target=file.lock().map_err(|_|std::io::Error::other("Build log lock poisoned"))?;
            writeln!(target,"[{kind}] [step {step}] {message}")?;
            target.flush()
        })();
        if let Err(error)=write_result{if let Ok(mut slot)=failure.lock(){*slot=Some(error.to_string())}}
        sink(kind,message,step);
    });
    reporter("info",format!("Профиль {} · Журнал сборки: {}",profile_id,log_path.display()),0);
    // Identify candidates sharing the same package version without rehashing on warm builds.
    static BUILDER_SHA:std::sync::OnceLock<String>=std::sync::OnceLock::new();
    let sha=BUILDER_SHA.get_or_init(||std::env::current_exe().ok()
        .and_then(|path|file_sha256(&path).ok()).unwrap_or_else(||"unavailable".into()));
    reporter("info",format!("Builder v{} · PID {} · EXE SHA-256 {sha}",env!("CARGO_PKG_VERSION"),std::process::id()),0);
    reporter("info",format!("Local First: SHA {} проверен локально; актуальность origin не проверялась. Для синхронизации используйте «Обновить исходники».",project.sha),0);
    git_costs.log(&reporter,"preflight");
    reporter("timing",format!("Performance: local build preflight {preflight_ms} ms"),0);
    let mut cached_only=false;
    // Previous local output without a matching verified receipt is never accepted
    // merely because the file exists. Keep it in a per-run backup, not delete it.
    let mut result=(||->Result<(),String>{
        if build.steps.iter().all(|s|s.component.is_empty()) && !build.outputs.is_empty() &&
            verified_receipt(&project,&profile_id,&profile_sha256,&build).is_err(){
            let backup=if profile_id=="drmllmstudio-modular-745"{root.join("target/dbm-modular-745/backups").join(&run_id)}else if build.repository.is_some(){root.join("portable-next/target/dbm-backups").join(&run_id)}else{config_file("cache")?.join("backups").join(&run_id)};
            for output in &build.outputs {
                if !output.path.ends_with("/*.exe"){build_graph::quarantine(&root,&output.path,&backup)?;}
            }
        }
        reporter("timing",format!("Performance: before profile {} ms",preflight_started.elapsed().as_millis()),0);
        cached_only=execute_profile(&root,&build,state.clone(),early_msvc,reporter.clone())?;
        let after=std::time::Instant::now();
        if let Some(output)=build.outputs.iter().find(|o|o.kind=="desktop"){
            verify_release_tag(&safe_relative(&root,&output.path)?,&build)?;
        }
        reporter("timing",format!("Performance: build tag {} ms",after.elapsed().as_millis()),build.steps.len());
        Ok(())
    })();
    let post_started=std::time::Instant::now();
    if result.is_ok(){
        match file_sha256(&profile_path){
            Ok(current) if current==profile_sha256=>{},
            Ok(_)=>result=Err("Профиль изменился во время сборки; результаты не приняты".into()),
            Err(error)=>result=Err(error)
        }
    }
    // Только полностью проверенный Fast без запуска команд. Сначала включаем
    // наблюдение, затем проверяем и рабочую копию, и контракт профиля.
    #[cfg(windows)]
    let watch=if result.is_ok() && cached_only && launch && local_hash.is_none() &&
        build.repository.as_deref()==Some("dreamkinRU/drmLLMstudio") {
        workspace_watch::Watch::start(&root)
    }else{None};
    #[cfg(windows)]
    let combined=watch.is_some();
    #[cfg(not(windows))]
    let combined=false;
    let mut post_project=None;
    let mut artifacts=Vec::new();
    if result.is_ok(){
        std::thread::scope(|scope|{
            let hashes=scope.spawn(||{
                let started=std::time::Instant::now();
                let values=verify_outputs(&root,&build.outputs).and_then(collect_artifacts);
                (values,started.elapsed())
            });
            if result.is_ok(){
                let mut post_costs=GitCosts::default();
                let inspected=inspect_build_timed(project.workspace.clone(),combined.then_some(&build),&mut post_costs);
                post_costs.log(&reporter,if combined{"post+launch"}else{"post"});
                match inspected{
                    Ok(current) if current.sha==project.sha && current.origin==project.origin && (build.repository.is_none() || !current.dirty)=>{
                        if combined{post_project=Some(current);}
                    },
                    Ok(current)=>{let changes=source_changes(&root,&current.origin).map(|v|v.join("; ")).unwrap_or_else(|e|format!("git status: {e}"));result=Err(format!("Исходники изменились во время сборки; результат не принят; SHA {} -> {}; origin {}; unexpected changes: {}",project.sha,current.sha,current.origin,changes));},
                    Err(error)=>result=Err(error)
                }
            }
            if result.is_ok() && local_hash.is_some() {
                result=local_inputs(&root,&build).and_then(|after| {
                    if after==local_hash { Ok(()) } else { Err("Локальные исходники изменились во время сборки".into()) }
                });
            }
            reporter("timing",format!("Performance: post source {} ms",post_started.elapsed().as_millis()),build.steps.len());

            match hashes.join(){
                Ok((values,time))=>{
                    reporter("timing",format!("Performance: artifact SHA {} ms (parallel)",time.as_millis()),build.steps.len());
                    if result.is_ok(){
                        match values { Ok(v)=>artifacts=v, Err(e)=>result=Err(e) }
                    }
                }
                Err(_)=>result=merge_run_error(std::mem::replace(&mut result,Ok(())),"Ошибка потока SHA-256".into())
            }
        });
    }
    if let Some(error)=write_error.lock().map_err(|e|e.to_string())?.take(){
        result=merge_run_error(result,format!("Ошибка сохранения журнала: {error}"));
    }
    let write_manifest=|result:&Result<(),String>,snapshot:&[serde_json::Value]|{
        let status=run_status(result);
        let error=result.as_ref().err().map(|value|serde_json::json!(value)).unwrap_or(serde_json::Value::Null);
        let manifest=serde_json::json!({
            "schemaVersion":1,
            "runId":run_id,
            "status":status,
            "source":{"workspace":project.workspace.clone(),"origin":project.origin.clone(),"branch":project.branch.clone(),"sha":project.sha.clone(),"dirty":project.dirty,"localInputsSha256":local_hash.clone()},
            "profile":{"id":profile_id.clone(),"sha256":profile_sha256.clone()},
            "steps":manifest_steps(&build,snapshot,result),
            "localPreflightMs":preflight_ms,
            "cacheDecisions":snapshot.iter().filter(|e|e["kind"]=="info" && e["message"].as_str().is_some_and(|s|s.starts_with("Cache decision: "))).map(|e|&e["message"]).collect::<Vec<_>>(),
            "timings":snapshot.iter().filter(|e|e["kind"]=="timing" || e["kind"]=="ninja").collect::<Vec<_>>(),
            "artifacts":artifacts,
            "log":log_path.to_string_lossy(),
            "error":error,
            "toolVersionsStatus":if snapshot.iter().any(|e|e["kind"]=="toolchain"){"RECORDED"}else{"NOT RUN"},
            "toolVersions":snapshot.iter().filter(|e|e["kind"]=="toolchain").map(|e|e["message"].clone()).collect::<Vec<_>>(),
            "productAcceptance":"NOT RUN"
        });
        write_json(&manifest_path,&manifest).map_err(|error|format!("Запись манифеста запуска {}: {error}",manifest_path.display()))
    };
    let snapshot=events.lock().map(|values|values.clone()).unwrap_or_else(|error|error.into_inner().clone());
    let mut manifest_written=false;
    if let Err(error)=write_manifest(&result,&snapshot){
        let _=std::fs::remove_file(&manifest_path);
        result=merge_run_error(result,error);
    }else{manifest_written=true;}
    reporter(if result.is_ok(){"info"}else{"error"},match &result{
        Ok(())=>format!("Build finished successfully. Manifest: {}",manifest_path.display()),
        Err(error)=>format!("Build failed: {error}")
    },build.steps.len());
    if let Some(error)=write_error.lock().map_err(|e|e.to_string())?.take(){
        result=merge_run_error(result,format!("Ошибка сохранения журнала: {error}"));
        if manifest_written{let _=std::fs::remove_file(&manifest_path);}
    }
    let build_verified=result.is_ok();
    if build_verified && launch {
        result=(||->Result<(),String>{
            if state.lock().map_err(|e|e.to_string())?.cancel{return Err("Сборка остановлена".into())}
            let launch_started=std::time::Instant::now();
            #[cfg(windows)]
            let unchanged=watch.is_some_and(workspace_watch::Watch::unchanged);
            #[cfg(not(windows))]
            let unchanged=false;
            let current=if let Some(current)=post_project.filter(|_|unchanged){
                reporter("timing","Performance: Git launch verified by guarded post+launch".into(),build.steps.len());
                current
            }else{
                let mut launch_costs=GitCosts::default();
                let current=inspect_build_timed(project.workspace.clone(),Some(&build),&mut launch_costs)?;
                launch_costs.log(&reporter,"launch");
                current
            };
            if current.sha!=project.sha || current.origin!=project.origin || (build.repository.is_some()&&current.dirty) || file_sha256(&profile_path)?!=profile_sha256{
                return Err("Исходники или профиль изменились перед запуском".into())
            }
            let git_ms=launch_started.elapsed().as_millis();
            let receipt_started=std::time::Instant::now();
            // build_root уже проверил тег именно в этой рабочей копии.
            verify_manifest_and_artifacts(&current,&profile_id,&profile_sha256,&build)?;
            let receipt_ms=receipt_started.elapsed().as_millis();
            let output=build.outputs.iter().find(|o|o.kind=="desktop").ok_or("Нет desktop EXE")?;
            let executable=safe_relative(&root,&output.path)?;
            if executable.extension().and_then(|v|v.to_str()).map(|v|!v.eq_ignore_ascii_case("exe")).unwrap_or(true){return Err("Результат не является EXE".into())}
            verify_release_tag(&executable,&build)?;
            if state.lock().map_err(|e|e.to_string())?.cancel{return Err("Сборка остановлена".into())}
            launch_tracked_app(&executable).map_err(|e|format!("Ошибка запуска: {e}"))?;
            reporter("timing",format!("Performance: launch Git {git_ms} ms receipt {receipt_ms} ms launch total {} ms backend total {} ms",launch_started.elapsed().as_millis(),preflight_started.elapsed().as_millis()),build.steps.len());
            reporter("info",format!("Запущен {}",executable.display()),build.steps.len());
            Ok(())
        })();
        if result.is_err(){
            reporter("error",format!("Launch rejected: {}",result.as_ref().err().unwrap()),build.steps.len());
            let _=std::fs::remove_file(&manifest_path);
            let _=write_manifest(&result,&snapshot);
        }
    }
    if !build_verified && build.steps.iter().any(|s|!s.component.is_empty()){
        // Only receipt metadata is invalidated, not the native target cache.
        if !build.steps.iter().any(|s|matches!(s.component.as_str(),"runtime"|"stable-runtime")||s.args.iter().any(|a|studio::is_038_marker(a))) {
            if let Ok(path)=safe_relative(&root,"apps/desktop/src-tauri/target/dbm-graph-v1.json"){let _=std::fs::remove_file(path);}
        }
    }
    result
}
type Reporter=Arc<dyn Fn(&str,String,usize)+Send+Sync>;

#[cfg(windows)]
fn utf8_native_command(exe:&Path,args:&[String])->Option<Command>{
    use std::os::windows::process::CommandExt;
    // Только простые токены закреплённого профиля. Остальные запускаются напрямую.
    if !exe.is_absolute() || exe.to_str()?.contains(['"', '\r','\n']) ||
        args.iter().any(|a| a.is_empty() || !a.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-_.:,/\\=".contains(&b))) {
        return None;
    }
    let system=PathBuf::from(std::env::var_os("SystemRoot")?).join("System32");
    let mut cmd=Command::new(system.join("cmd.exe"));
    cmd.env("DBM_NATIVE_PROGRAM",exe.to_str()?.replace('/',r"\")).env("DBM_CHCP",system.join("chcp.com"));
    // Отдельная скрытая консоль Job. Смена страницы до Cargo и захвата вывода cc-rs.
    cmd.args(["/d","/v:off","/s","/c"]).raw_arg(format!(
        r#"""%DBM_CHCP%" 65001 >nul && "%DBM_NATIVE_PROGRAM%" {}""#,args.join(" ")));
    Some(cmd)
}

#[cfg(all(test,windows))]
#[test]
fn native_console_utf8_before_capture(){
    use std::os::windows::process::CommandExt;
    let exe=PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("chcp.com");
    assert!(utf8_native_command(&exe,&["a&b".into()]).is_none());
    let out=utf8_native_command(&exe,&[]).unwrap().creation_flags(0x08000000).output().unwrap();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("65001"),"{out:?}");
}

type NinjaObjects=std::collections::BTreeMap<(PathBuf,String),String>;
fn collect_objects(dir:&Path,log:&str,objects:&mut NinjaObjects){
    for line in log.lines(){
        let mut fields=line.split('\t');
        if let (Some(path),Some(_))=(fields.nth(3),fields.next()){
            if path.ends_with(".obj") || path.ends_with(".o"){
                objects.insert((dir.to_owned(),path.to_owned()),line.to_owned());
            }
        }
    }
}
fn ninja_objects(target:&Path)->Option<NinjaObjects>{
    let mut objects=NinjaObjects::new();
    for dir in native_build_entries(target).ok()?{
        let file=dir.join("out/build/.ninja_log");
        match std::fs::read_to_string(file){
            Ok(log)=>collect_objects(&dir,&log,&mut objects),
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
            Err(_)=>return None,
        }
    }
    Some(objects)
}
fn object_delta(old:&NinjaObjects,new:&NinjaObjects)->usize{
    new.iter().filter(|(k,v)|old.get(*k)!=Some(*v)).count()
}
#[test]
fn ninja_tracks_last_object_even_after_compaction(){
    let mut old=NinjaObjects::new();
    let dir=Path::new("worker");
    collect_objects(dir,"0\t2\t1\ta.cpp.obj\tabc\n1\t3\t2\ta.cpp.obj\tabc\n2\t3\t4\tx.lib\tabc",&mut old);
    let mut new=NinjaObjects::new();
    collect_objects(dir,"1\t3\t2\ta.cpp.obj\tabc",&mut new);
    assert_eq!(object_delta(&old,&new),0);
    collect_objects(dir,"1\t3\t9\ta.cpp.obj\tabc\n3\t5\t8\tb.cpp.obj\tdef",&mut new);
    assert_eq!(object_delta(&old,&new),2);
}

fn decode_output(bytes:&[u8])->String{
    let trimmed=|s:&str|s.trim_end().to_string();
    match std::str::from_utf8(bytes){
        Ok(s)=>trimmed(s),
        // OEM 866 использует 80..AF для русских букв, Windows-1251 — C0..FF.
        // Сначала проверяем UTF-8, включая корректные пути и сообщения Cargo.
        Err(_) if bytes.iter().filter(|&&b| (0x80..=0xaf).contains(&b) && b!=0xa8).count()
            > bytes.iter().filter(|&&b| (0xc0..=0xdf).contains(&b) || b>=0xf2).count() => {
            const OEM866: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■ ";
            trimmed(&bytes.iter().map(|&b| if b<128 { b as char } else {
                OEM866.chars().nth((b-128) as usize).unwrap()
            }).collect::<String>())
        },
        Err(_)=>trimmed(&bytes.iter().map(|&b|match b{
            0xC0..=0xDF=>char::from_u32(0x0410+(b-0xC0)as u32).unwrap_or('\u{FFFD}'),
            0xE0..=0xFF=>char::from_u32(0x0430+(b-0xE0)as u32).unwrap_or('\u{FFFD}'),
            0xA8=>'Ё',0xB8=>'ё',
            _=> b as char
        }).collect::<String>())
    }
}
#[test]
fn compiler_log_encodings(){
    assert_eq!(decode_output("Путь к файлу.cpp".as_bytes()),"Путь к файлу.cpp");
    assert_eq!(decode_output(b"\x8e\xe8\xa8\xa1\xaa\xa0\r\n"),"Ошибка");
    assert_eq!(decode_output(b"\xce\xf8\xe8\xe1\xea\xe0\r\n"),"Ошибка");
}
fn log_lines<R:std::io::Read>(reader:R,report:Reporter,step:usize,activity:Option<Arc<Mutex<std::time::Instant>>>){
    let mut buffered=BufReader::new(reader);
    let mut buf=Vec::new();
    loop{
        buf.clear();
        match buffered.read_until(b'\n',&mut buf){
            Ok(0)=>break,
            Ok(_)=>{
                let line=decode_output(&buf);
                if !line.trim().is_empty(){
                    if let Some(activity)=&activity{if let Ok(mut last)=activity.lock(){*last=std::time::Instant::now();}}
                }
                report("log",line,step);
            },
            Err(_)=>break
        }
    }
}

#[cfg(windows)]
fn preflight_log_lines<R:std::io::Read>(reader:R,report:Reporter,phase:Arc<Mutex<String>>){
    let mut buffered=BufReader::new(reader);
    let mut buf=Vec::new();
    loop{
        buf.clear();
        match buffered.read_until(b'\n',&mut buf){
            Ok(0)=>break,
            Ok(_)=>{
                let line=decode_output(&buf);
                if let Some(stage)=line.strip_prefix("DBM_PHASE:"){
                    let stage=stage.trim();
                    if !stage.is_empty(){
                        if let Ok(mut current)=phase.lock(){*current=stage.to_owned();}
                        report("info",format!("Подготовка инструментов · {stage}"),0);
                    }
                }else if !line.is_empty(){report("log",line,0);}
            }
            Err(error)=>{
                report("error",format!("Чтение журнала подготовки инструментов: {error}"),0);
                break
            }
        }
    }
}
#[cfg(windows)]
fn run_preflight(cmd:&mut Command,state:&Arc<Mutex<JobState>>,report:&Reporter,label:&str,timeout:Duration)->Result<(),String>{
    if state.lock().map_err(|e|e.to_string())?.cancel{return Err(format!("{label} остановлена пользователем до запуска"))}
    report("info",format!("{label}: запуск изолированного процесса; кэши не очищаются"),0);
    let (mut child,job)=process_tree::Job::spawn(cmd).map_err(|e|format!("{label}: запуск PowerShell: {e}"))?;
    let phase=Arc::new(Mutex::new("инициализация PowerShell".to_owned()));
    let mut readers=Vec::new();
    if let Some(out)=child.stdout.take(){
        let r=report.clone();let p=phase.clone();
        readers.push(std::thread::spawn(move||preflight_log_lines(out,r,p)));
    }
    if let Some(out)=child.stderr.take(){
        let r=report.clone();let p=phase.clone();
        readers.push(std::thread::spawn(move||preflight_log_lines(out,r,p)));
    }
    let started=std::time::Instant::now();
    let mut last_beat=std::time::Instant::now();
    let status=loop{
        let cancel=state.lock().map_err(|e|e.to_string())?.cancel;
        if cancel||started.elapsed()>timeout{
            let timed_out=!cancel;
            let phase=phase.lock().map(|p|p.clone()).unwrap_or_default();
            let terminated=job.terminate();
            let _=child.kill();
            let _=child.wait();
            for reader in readers{let _=reader.join();}
            if let Err(error)=terminated{report("error",format!("Остановка дочерних процессов: {error}"),0);}
            let elapsed=started.elapsed().as_secs();
            if timed_out {
                return Err(format!("{label}: таймаут через {elapsed} с; последняя операция: {phase}"))
            }
            return Err(format!("{label} остановлена пользователем через {elapsed} с; последняя операция: {phase}"))
        }
        if let Some(status)=child.try_wait().map_err(|e|e.to_string())?{break status}
        if last_beat.elapsed()>=Duration::from_secs(5){
            let phase=phase.lock().map(|p|p.clone()).unwrap_or_default();
            report("info",format!("{label}: {} с · выполняется: {phase}",started.elapsed().as_secs()),0);
            last_beat=std::time::Instant::now();
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    for reader in readers{let _=reader.join();}
    if !status.success(){
        let phase=phase.lock().map(|p|p.clone()).unwrap_or_default();
        return Err(format!("{label}: сбой {status}; последняя операция: {phase}"))
    }
    report("info",format!("{label}: PASS за {} с",started.elapsed().as_secs()),0);
    Ok(())
}
#[cfg(test)]
#[cfg(windows)]
#[test]
fn preflight_reports_phase_and_cancels_user_job(){
    let state=Arc::new(Mutex::new(JobState::default()));
    let messages=Arc::new(Mutex::new(Vec::<String>::new()));
    let captured=messages.clone();
    let report:Reporter=Arc::new(move|_,message,_|captured.lock().unwrap().push(message));
    let mut cmd=Command::new("powershell.exe");
    cmd.args(["-NoProfile","-NonInteractive","-Command","Write-Output 'DBM_PHASE:Rust toolchain'; Start-Sleep -Seconds 30"])
       .stdout(Stdio::piped()).stderr(Stdio::piped());
    let stopper=state.clone();
    let observed=messages.clone();
    let signal=std::thread::spawn(move||{
        let start=std::time::Instant::now();
        while start.elapsed()<Duration::from_secs(12) {
            if observed.lock().unwrap().iter().any(|message|message.contains("Rust toolchain")){break}
            std::thread::sleep(Duration::from_millis(100));
        }
        stopper.lock().unwrap().cancel=true;
    });
    let started=std::time::Instant::now();
    let error=run_preflight(&mut cmd,&state,&report,"Toolchain regression",Duration::from_secs(20)).unwrap_err();
    signal.join().unwrap();
    assert!(error.contains("остановлена пользователем"),"{error}");
    assert!(error.contains("Rust toolchain"),"{error}");
    assert!(started.elapsed()<Duration::from_secs(17),"Stop did not terminate native job");
    assert!(messages.lock().unwrap().iter().any(|m|m.contains("Rust toolchain")));
}
#[cfg(test)]
#[cfg(windows)]
#[test]
fn preflight_timeout_reports_active_stage(){
    let state=Arc::new(Mutex::new(JobState::default()));
    let report:Reporter=Arc::new(|_,_,_|{});
    let mut cmd=Command::new("powershell.exe");
    cmd.args(["-NoProfile","-NonInteractive","-Command","Write-Output 'DBM_PHASE:Network probe'; Start-Sleep -Seconds 30"])
       .stdout(Stdio::piped()).stderr(Stdio::piped());
    let error=run_preflight(&mut cmd,&state,&report,"Toolchain timeout test",Duration::from_millis(3500)).unwrap_err();
    assert!(error.contains("таймаут")&&error.contains("Network probe"),"{error}");
}

fn merge_run_error(result:Result<(),String>,error:String)->Result<(),String>{
    match result{Ok(())=>Err(error),Err(original)=>Err(format!("{original}; {error}"))}
}
fn run_status(result:&Result<(),String>)->&'static str{
    if result.is_ok(){"PASS"}else if result.as_ref().err().map(|error|error.to_lowercase().contains("останов")).unwrap_or(false){"CANCELLED"}else{"FAIL"}
}
fn process_exit_code(error:Option<&str>,number:usize)->serde_json::Value{
    let Some(error)=error else{return serde_json::Value::Null};
    let prefix=format!("Шаг {number} завершился с кодом ");
    let Some(rest)=error.strip_prefix(&prefix) else{return serde_json::Value::Null};
    let rest=rest.split(';').next().unwrap_or(rest).trim();
    rest.strip_prefix("Some(").and_then(|value|value.strip_suffix(')'))
        .and_then(|value|value.parse::<i64>().ok()).map(|value|serde_json::json!(value)).unwrap_or(serde_json::Value::Null)
}
fn manifest_steps(build:&BuildProfile,events:&[serde_json::Value],result:&Result<(),String>)->Vec<serde_json::Value>{
    let cancelled=run_status(result)=="CANCELLED";
    let error=result.as_ref().err().map(String::as_str);
    let start=|number:usize|events.iter().find(|event|event["kind"]=="step"&&event["step"].as_u64()==Some(number as u64));
    let timing=|number:usize|events.iter().find(|event|event["kind"]=="timing"&&event["step"].as_u64()==Some(number as u64)&&event["message"].as_str().map(|message|message.starts_with("Шаг ")).unwrap_or(false));
    let first_incomplete=(1..=build.steps.len()).find(|number|start(*number).is_some()&&timing(*number).is_none());
    build.steps.iter().enumerate().map(|(index,step)|{
        let number=index+1;
        let started=start(number);
        let finished=timing(number);
        let last=events.iter().filter(|event|event["step"].as_u64()==Some(number as u64)).last();
        let omitted=events.iter().find(|e|e["step"].as_u64()==Some(number as u64) && (e["kind"]=="cached"||e["kind"]=="skipped"));
        let (status,duration)=if let Some(e)=omitted {
            (if e["kind"]=="cached"{"CACHED"}else{"SKIPPED"},Some(0))
        }else{match(started,finished){
            (None,_)=>("NOT RUN",None),
            (Some(_),Some(end))=>("PASS",Some(end["elapsedMs"].as_u64().unwrap_or(0).saturating_sub(started.unwrap()["elapsedMs"].as_u64().unwrap_or(0)))),
            (Some(begin),None) if cancelled&&first_incomplete==Some(number)=>("CANCELLED",Some(last.and_then(|event|event["elapsedMs"].as_u64()).unwrap_or(0).saturating_sub(begin["elapsedMs"].as_u64().unwrap_or(0)))),
            (Some(begin),None)=>("FAIL",Some(last.and_then(|event|event["elapsedMs"].as_u64()).unwrap_or(0).saturating_sub(begin["elapsedMs"].as_u64().unwrap_or(0))))
        }};
        let exit_code=if step.operation=="process"{if status=="PASS"{serde_json::json!(0)}else{process_exit_code(error,number)}}else{serde_json::Value::Null};
        serde_json::json!({"component":step.component,"productionOnly":step.production_only,"operation":step.operation.clone(),"executable":step.executable.clone(),"args":step.args.clone(),"cwd":step.cwd.clone(),"status":status,"exitCode":exit_code,"durationMs":duration})
    }).collect()
}
fn file_sha256(path:&Path)->Result<String,String>{
    use sha2::{Digest,Sha256};
    use std::io::Read;
    let mut file=std::fs::File::open(path).map_err(|e|format!("SHA-256 {}: {e}",path.display()))?;
    let mut hasher=Sha256::new();
    let mut buffer=[0u8;65536];
    loop{let len=file.read(&mut buffer).map_err(|e|e.to_string())?;if len==0{break}hasher.update(&buffer[..len]);}
    Ok(hasher.finalize().iter().map(|b|format!("{b:02x}")).collect::<Vec<_>>().join(""))
}
// Select the latest matching run, including failures. A failure invalidates
// launch eligibility, and every artifact hash is rechecked before a launch.
fn verified_receipt(project:&Project,profile_id:&str,profile_hash:&str,build:&BuildProfile)->Result<(),String>{
    studio::check_tag(Path::new(&project.workspace),build)?;
    verify_manifest_and_artifacts(project,profile_id,profile_hash,build)
}
fn verify_manifest_and_artifacts(project:&Project,profile_id:&str,profile_hash:&str,build:&BuildProfile)->Result<(),String>{
    let logs=config_file("logs")?;
    let mut candidates=std::fs::read_dir(logs).map_err(|_|"Нет подтверждённой сборки; сначала соберите приложение".to_string())?
        .filter_map(Result::ok).map(|e|e.path()).filter(|p|p.file_name().is_some_and(|n|n.to_string_lossy().ends_with(".manifest.json"))).collect::<Vec<_>>();
    candidates.sort();candidates.reverse();
    for path in candidates{
        let record:serde_json::Value=match std::fs::read(&path).ok().and_then(|b|serde_json::from_slice(&b).ok()){Some(v)=>v,None=>continue};
        if record["source"]["workspace"].as_str()!=Some(project.workspace.as_str()) || record["profile"]["id"].as_str()!=Some(profile_id){continue}
        if record["status"]!="PASS" || record["source"]["sha"].as_str()!=Some(project.sha.as_str()) ||
           record["profile"]["sha256"].as_str()!=Some(profile_hash) || (build.repository.is_some()&&project.dirty) {
            return Err("Последняя сборка не соответствует текущим исходникам и профилю".into())
        }
        if let Some(hash)=local_inputs(Path::new(&project.workspace),build)? {
            if record["source"]["localInputsSha256"].as_str()!=Some(hash.as_str()) {
                return Err("Локальные исходники изменились или отсутствует контрольная сумма. Повторите сборку".into());
            }
        }
        let current=collect_artifacts(verify_outputs(Path::new(&project.workspace),&build.outputs)?)?;
        if record["artifacts"]!=serde_json::json!(current){return Err("Артефакты изменились после сборки".into())}
        if !record["log"].as_str().is_some_and(|v|Path::new(v).is_file()){return Err("Журнал подтверждённой сборки отсутствует".into())}
        return Ok(())
    }
    Err("Нет подтверждённой сборки для проекта и профиля".into())
}
fn collect_artifacts(outputs:Vec<(PathBuf,u64)>)->Result<Vec<serde_json::Value>,String>{
    // Каждый контрольный этап заново читает все байты. Порядок манифеста стабилен.
    fn verify((path,bytes):&(PathBuf,u64))->Result<serde_json::Value,String>{
        let sha256=file_sha256(path)?;
        let current=std::fs::metadata(path).map_err(|error|format!("{}: {error}",path.display()))?;
        if current.len()!=*bytes{return Err(format!("Результат изменился во время хеширования: {}",path.display()))}
        Ok(serde_json::json!({"path":path.to_string_lossy(),"bytes":bytes,"sha256":sha256}))
    }
    // Сначала распределяем крупные файлы. Одна очередь на поток, до четырёх
    // потоков, без барьера посередине комплекта. Порядок манифеста прежний.
    let mut indices:Vec<_>=(0..outputs.len()).collect();
    indices.sort_by_key(|&i|std::cmp::Reverse(outputs[i].1));
    let mut lanes=vec![(0u128,Vec::<usize>::new());outputs.len().clamp(1,4)];
    for i in indices {
        let lane=lanes.iter_mut().min_by_key(|l|l.0).unwrap();
        lane.0+=outputs[i].1 as u128;
        lane.1.push(i);
    }
    let read=|lane:&[usize]|lane.iter().map(|&i|(i,verify(&outputs[i]))).collect::<Vec<_>>();
    let mut rows=std::thread::scope(|scope|->Result<_,String>{
        let jobs:Vec<_>=lanes.iter().skip(1).map(|(_,lane)|
            (lane,std::thread::Builder::new().spawn_scoped(scope,move||read(lane)))).collect();
        let mut rows=read(&lanes[0].1);
        for (lane,job) in jobs{
            rows.extend(match job{
                Ok(h)=>h.join().map_err(|_|"Ошибка проверки SHA-256")?,
                Err(_)=>read(lane)
            });
        }
        Ok(rows)
    })?;
    rows.sort_by_key(|row|row.0);
    rows.into_iter().map(|(_,value)|value).collect()
}
// Avoid touching identical sidecars: Cargo/Tauri can reuse unchanged build inputs.
fn copy_if_changed(from:&Path,to:&Path)->std::io::Result<bool>{
    use std::io::Read;
    let mut source=std::fs::File::open(from)?;
    if let Ok(mut dest)=std::fs::File::open(to){
        let size=source.metadata()?.len();
        if size==dest.metadata()?.len(){
            let mut a=[0u8;65536];let mut b=[0u8;65536];let mut left=size;
            let mut equal=true;
            while left>0{
                let n=left.min(a.len() as u64) as usize;
                source.read_exact(&mut a[..n])?;
                dest.read_exact(&mut b[..n])?;
                if a[..n]!=b[..n]{equal=false;break}
                left-=n as u64;
            }
            if equal{return Ok(false)}
        }
    }
    drop(source);
    std::fs::copy(from,to)?;
    Ok(true)
}
// Resolve the actual DLL, not a CI-specific directory.
fn clang_directory(candidates: impl IntoIterator<Item=PathBuf>)->Option<PathBuf>{
    candidates.into_iter().find(|p|p.join("libclang.dll").is_file()||p.join("clang.dll").is_file())
}
#[cfg(windows)]
fn discover_clang(hint:&str)->Option<PathBuf>{
    let mut paths=Vec::new();
    if let Ok(p)=config_file("dependencies"){paths.push(p.join("libclang-18.1.1").join("clang").join("native"));paths.push(p.join("clang+llvm-23.1.7-x86_64-pc-windows-msvc").join("bin"));}
    if let Some(p)=std::env::var_os("LIBCLANG_PATH"){paths.push(PathBuf::from(p));}
    if !hint.is_empty(){paths.push(PathBuf::from(hint));}
    if let Some(p)=std::env::var_os("PATH"){paths.extend(std::env::split_paths(&p));}
    for key in ["ProgramFiles","ProgramW6432","LOCALAPPDATA"]{
        if let Some(p)=std::env::var_os(key){
            let root=PathBuf::from(p);
            paths.push(root.join("LLVM").join("bin"));
            paths.push(root.join("Programs").join("LLVM").join("bin"));
        }
    }
    clang_directory(paths)
}
#[cfg(windows)]
fn prepare_clang(hint:&str,state:&Arc<Mutex<JobState>>,report:&Reporter)->Result<PathBuf,String>{
    report("info","Toolchain: проверка установленного libclang и локального кэша".into(),0);
    if let Some(p)=discover_clang(hint){
        report("info",format!("libclang найден: {} (скачивание пропущено)",p.display()),0);
        return Ok(p)
    }
    let base=config_file("dependencies")?;
    std::fs::create_dir_all(&base).map_err(|e|e.to_string())?;
    report("info","LLVM отсутствует. Загрузка Compact libclang 18.1.1 x64 (26.4 MB).".into(),0);
    let script=r#"
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
Write-Output 'DBM_PHASE:LLVM: checking local cache'
$root=$env:DBM_DEPENDENCIES
$name='libclang-18.1.1'
$dest=Join-Path $root $name
if(Test-Path (Join-Path $dest 'clang\native\libclang.dll')){exit 0}
$stage=Join-Path $root ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $stage | Out-Null
try {
 $archive=Join-Path $stage 'libclang.zip'
 [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
 $ProgressPreference='SilentlyContinue'
 Write-Output 'DBM_PHASE:LLVM: downloading verified libclang 18.1.1'
 Invoke-WebRequest -UseBasicParsing -TimeoutSec 300 -Uri 'https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl' -OutFile $archive
 if((Get-FileHash -Algorithm SHA256 $archive).Hash -ne '4dd2d3b82fab35e2bf9ca717d7b63ac990a3519c7e312f19fa8e86dcc712f7fb'){throw 'libclang SHA256 mismatch'}
 $source=Join-Path $stage 'out'
 Write-Output 'DBM_PHASE:LLVM: extracting verified archive'
 Expand-Archive -LiteralPath $archive -DestinationPath $source
 $dll=Get-ChildItem -LiteralPath $source -Recurse -File | Where-Object {$_.Name -in @('libclang.dll','clang.dll')} | Select-Object -First 1
 if(!$dll){throw ('Compact archive missing clang DLL; files: '+((Get-ChildItem -LiteralPath $source -Recurse -File | Select-Object -ExpandProperty Name) -join ', '))}
 Write-Output ("Found clang library: "+$dll.FullName)
 $normalized=Join-Path $stage 'normalized'
 $native=Join-Path $normalized 'clang\native'
 New-Item -ItemType Directory -Path $native -Force | Out-Null
 Copy-Item -Path (Join-Path $dll.DirectoryName '*') -Destination $native -Recurse -Force
 if($dll.Name -eq 'clang.dll'){Copy-Item -LiteralPath (Join-Path $native 'clang.dll') -Destination (Join-Path $native 'libclang.dll')}
 $source=$normalized
 if(Test-Path $dest){Move-Item -LiteralPath $dest -Destination ($dest+'.incomplete-'+[guid]::NewGuid().ToString())}
 Move-Item -LiteralPath $source -Destination $dest
 Write-Output 'Compact libclang ready'
} finally {Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue}
"#;
    let mut cmd=Command::new("powershell.exe");
    cmd.args(["-NoProfile","-NonInteractive","-Command",script]).env("DBM_DEPENDENCIES",&base).stdout(Stdio::piped()).stderr(Stdio::piped());
    run_preflight(&mut cmd,state,report,"Подготовка LLVM",Duration::from_secs(1800))?;
    discover_clang(hint).ok_or_else(||"LLVM libclang не найден после распаковки".to_owned())
}
#[cfg(test)]
#[test]
fn clang_resolver_skips_missing_directory(){
    let root=std::env::temp_dir().join(format!("dbm-clang-test-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("libclang.dll"),b"fixture").unwrap();
    assert_eq!(clang_directory([root.join("missing"),root.clone()]),Some(root.clone()));
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(windows)]
fn portable_build_tools_ready(native:bool,node_version:&str)->bool{
    let Ok(deps)=config_file("dependencies") else{return false};
    portable_tools_ready_at(&deps,native,node_version)
}
#[cfg(windows)]
fn portable_tools_ready_at(deps:&Path,native:bool,node_version:&str)->bool{
    let rust=deps.join("rust");
    if !rust.join("bin/cargo.exe").is_file() || !rust.join("bin/rustc.exe").is_file() || !rust.join("lib/rustlib/x86_64-pc-windows-msvc/lib").is_dir(){return false}
    if native && (!deps.join("cmake/bin/cmake.exe").is_file() || !deps.join("ninja/ninja.exe").is_file()){return false}
    if !node_version.is_empty(){
        let node=deps.join("node/node.exe");
        if !node.is_file() || !deps.join("node/npm.cmd").is_file(){return false}
        let Ok(out)=Command::new(node).arg("--version").output() else{return false};
        if !out.status.success() || String::from_utf8_lossy(&out.stdout).trim()!=format!("v{}",node_version.trim_start_matches('v')){return false}
    }
    true
}
#[cfg(all(test,windows))]
#[test]
fn provisioning_fast_path_fails_closed_when_missing_or_mismatched(){
    let root=std::env::temp_dir().join(format!("dbm-provision-test-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // Require a truly complete portable toolchain, never accept a bare binary.
    assert!(!portable_tools_ready_at(&root,true,"22.23.5"));
    for file in ["rust/bin/cargo.exe","rust/bin/rustc.exe","cmake/bin/cmake.exe","ninja/ninja.exe"]{
        let path=root.join(file);std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,b"fixture").unwrap();
    }
    std::fs::create_dir_all(root.join("rust/lib/rustlib/x86_64-pc-windows-msvc/lib")).unwrap();
    assert!(portable_tools_ready_at(&root,true,""));
    assert!(!portable_tools_ready_at(&root,true,"22.23.5"));
    std::fs::remove_file(root.join("ninja/ninja.exe")).unwrap();
    assert!(!portable_tools_ready_at(&root,true,""));
    std::fs::remove_dir_all(&root).unwrap();
}
// Проверяем только необходимость установки. Результат не заменяет проверку
// фактического PATH сборки, версий и SHA-256 в verify_toolchain.
#[cfg(windows)]
fn installed_tools_ready(
    deps: &Path,
    path: &std::ffi::OsStr,
    native: bool,
    node_version: &str,
    rust: &str,
    probe: impl Fn(&Path, &[&str]) -> ProbeResult + Sync,
) -> bool {
    // Установщик умеет восстанавливать частичный portable Rust. Не обходим его.
    if rust != "1.100.1" || deps.join("rust").try_exists().unwrap_or(true) { return false; }
    let find = |name: &str| std::env::split_paths(path)
        .filter(|dir| dir.is_absolute()).map(|dir| dir.join(name)).find(|p| p.is_file());
    if find("cargo.exe").is_none() || find("rustc.exe").is_none() { return false; }
    let Some(rustup) = find("rustup.exe") else { return false; };
    if native {
        for (dir, exe) in [("cmake/bin", "cmake.exe"), ("ninja", "ninja.exe")] {
            if !deps.join(dir).join(exe).is_file() && find(exe).is_none() { return false; }
        }
    }
    if !node_version.is_empty() {
        let local = deps.join("node/node.exe");
        let node = if local.is_file() {
            if !deps.join("node/npm.cmd").is_file() { return false; }
            local
        } else {
            let Some(node) = find("node.exe") else { return false; };
            if find("npm.cmd").is_none() { return false; }
            node
        };
        let expected = format!("v{}", node_version.trim_start_matches('v'));
        return std::thread::scope(|scope|{
            let compiler=scope.spawn(||probe(&rustup,&["run",rust,"rustc","--version"]));
            let actual=probe(&node,&["--version"]);
            let rust_ok=matches!(compiler.join(),Ok(ProbeResult::Version(v)) if v.starts_with(&format!("rustc {rust} ")));
            actual==ProbeResult::Version(expected) && rust_ok
        });
    }
    // rustup run без --install не устанавливает недостающий toolchain.
    matches!(probe(&rustup, &["run", rust, "rustc", "--version"]),
        ProbeResult::Version(v) if v.starts_with(&format!("rustc {rust} ")))
}

#[cfg(all(test,windows))]
#[test]
fn installed_tools_require_real_pins_and_preserve_provisioning_fallback() {
    let root = std::env::temp_dir().join(format!("dbm-installed-{}", std::process::id()));
    let bin = root.join("bin");
    let deps = root.join("dependencies");
    std::fs::create_dir_all(&bin).unwrap();
    for exe in ["cargo.exe","rustc.exe","rustup.exe","node.exe","npm.cmd","cmake.exe","ninja.exe"] {
        std::fs::write(bin.join(exe), b"fixture").unwrap();
    }
    let path = std::env::join_paths([&bin]).unwrap();
    let check = |node: &str, rust: &str, answer: ProbeResult| {
        installed_tools_ready(&deps, &path, true, node, rust, |exe, args| {
            if exe == bin.join("node.exe").as_path() {
                assert_eq!(args, ["--version"]);
                return ProbeResult::Version("v22.23.5".into());
            }
            assert_eq!(exe, bin.join("rustup.exe").as_path());
            assert_eq!(args, ["run", "1.100.1", "rustc", "--version"]);
            match &answer {
                ProbeResult::Version(v) => ProbeResult::Version(v.clone()),
                _ => ProbeResult::TimedOut,
            }
        })
    };
    let valid = || ProbeResult::Version("rustc 1.100.1 (fixture)".into());
    let ready = || check("22.23.5", "1.100.1", valid());
    assert!(ready());
    assert!(!check("22.23.4", "1.100.1", valid()));
    assert!(!check("22.23.5", "1.100.2", valid()));
    assert!(!check("22.23.5", "1.100.1", ProbeResult::TimedOut));
    assert!(!check("22.23.5", "1.100.1", ProbeResult::Version("rustc 1.100.10 (fixture)".into())));
    std::fs::remove_file(bin.join("ninja.exe")).unwrap();
    assert!(!ready());
    std::fs::create_dir_all(deps.join("ninja")).unwrap();
    std::fs::write(deps.join("ninja/ninja.exe"), b"fixture").unwrap();
    assert!(ready());
    std::fs::create_dir_all(deps.join("rust")).unwrap();
    assert!(!ready());
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
fn prepare_build_tools(state:&Arc<Mutex<JobState>>,report:&Reporter,native:bool,node_version:&str,rust:&str)->Result<(),String>{
    let deps=config_file("dependencies")?;
    std::fs::create_dir_all(&deps).map_err(|e|e.to_string())?;
    if portable_build_tools_ready(native,node_version){
        report("info","Toolchain: portable bundle present; provisioning subprocess skipped (full verification follows)".into(),0);
        return Ok(())
    }
    let probe = |exe:&Path,args:&[&str]| {
        if state.lock().map_or(true, |s| s.cancel) { return ProbeResult::Missing; }
        let Some(path) = exe.to_str() else { return ProbeResult::Missing; };
        probe_version_with_timeout(path, args, Duration::from_secs(3))
    };
    let installed = std::env::var_os("PATH").is_some_and(|path|
        installed_tools_ready(&deps, &path, native, node_version, rust, probe));
    if state.lock().map_err(|e|e.to_string())?.cancel { return Err("Остановлено пользователем".into()); }
    if installed {
        report("info","Toolchain: установленные инструменты найдены. Установка пропущена, далее полная проверка версий и SHA-256.".into(),0);
        return Ok(());
    }
    let script=include_str!("prepare-build-tools.ps1");
    let mut cmd=Command::new("powershell.exe");
    cmd.args(["-NoProfile","-NonInteractive","-Command",script]).env("DBM_DEPENDENCIES",&deps).env("DBM_NATIVE_TOOLS",if native{"true"}else{"false"}).env("DBM_NODE_VERSION",node_version).stdout(Stdio::piped()).stderr(Stdio::piped());
    run_preflight(&mut cmd,state,report,"Подготовка Rust/Node/CMake/Ninja",Duration::from_secs(900))
}
#[cfg(windows)]
fn valid_vulkan_sdk(p:&Path)->bool{
    p.join("Include/vulkan/vulkan.h").is_file() && p.join("Lib/vulkan-1.lib").is_file() && p.join("Bin/glslc.exe").is_file()
}
#[cfg(windows)]
fn discover_vulkan_sdk()->Option<PathBuf>{
    let mut candidates=Vec::new();
    if let Some(p)=std::env::var_os("VULKAN_SDK"){candidates.push(PathBuf::from(p));}
    if let Ok(p)=config_file("dependencies"){candidates.push(p.join("vulkan"));candidates.push(p.join("vulkan").join("1.4.363.1"));}
    // Prefer explicit and portable SDKs without probing unrelated drives.
    if let Some(sdk)=candidates.into_iter().find(|p|valid_vulkan_sdk(p)){return Some(sdk)}
    let mut candidates=Vec::new();
    for drive in 'C'..='Z'{
        let root=PathBuf::from(format!("{drive}:\\VulkanSDK"));
        if let Ok(entries)=std::fs::read_dir(root){
            let mut versions:Vec<_>=entries.flatten().map(|e|e.path()).collect();
            versions.sort();versions.reverse();candidates.extend(versions);
        }
    }
    candidates.into_iter().find(|p|valid_vulkan_sdk(p))
}
#[cfg(windows)]
fn prepare_vulkan_sdk(state:&Arc<Mutex<JobState>>,report:&Reporter)->Result<PathBuf,String>{
    report("info","Vulkan: поиск установленного SDK и локального кэша".into(),0);
    if let Some(p)=discover_vulkan_sdk(){
        report("info",format!("Vulkan SDK найден: {} (загрузка не требуется)",p.display()),0);
        return Ok(p)
    }
    let _=(state,report);
    Err("Vulkan SDK не найден: необходимы Include/vulkan/vulkan.h, Lib/vulkan-1.lib и Bin/glslc.exe. Автоматическая компактная загрузка пока недоступна.".into())
}
#[cfg(windows)]
#[derive(Clone)]
struct MsvcActivation {
    vc:PathBuf,
    env:Vec<(String,std::ffi::OsString)>,
    // Exact inherited state which can influence vcvars64.bat.
    inherited:Vec<(String,Option<std::ffi::OsString>)>,
    signatures:Vec<(PathBuf,u64,String)>,
}
#[cfg(windows)]
static MSVC_ACTIVATION:std::sync::OnceLock<Mutex<Option<MsvcActivation>>>=std::sync::OnceLock::new();
#[cfg(windows)]
fn msvc_inherited()->Vec<(String,Option<std::ffi::OsString>)>{
    ["PATH","INCLUDE","LIB","LIBPATH","ProgramFiles(x86)","ProgramFiles","SystemRoot","VSINSTALLDIR",
     "VCINSTALLDIR","VCToolsInstallDir","VCToolsVersion","WindowsSdkDir","WindowsSDKVersion",
     "UniversalCRTSdkDir","UCRTVersion","VSCMD_ARG_HOST_ARCH","VSCMD_ARG_TGT_ARCH","__VSCMD_PREINIT_PATH",
     "VisualStudioVersion","VSCMD_VER","VSCMD_SKIP_SENDTELEMETRY","VSCMD_DEBUG","VSCMD_START_DIR",
     "PROCESSOR_ARCHITECTURE","PROCESSOR_IDENTIFIER","PreferredToolArchitecture","Platform","CommandPromptType"]
       .into_iter().map(|k|(k.to_owned(),std::env::var_os(k))).collect()
}
#[cfg(windows)]
fn msvc_file_signature(path:&Path)->Result<(PathBuf,u64,String),String>{
    let meta=std::fs::metadata(path).map_err(|e|format!("MSVC cache file unavailable {}: {e}",path.display()))?;
    if !meta.is_file(){return Err(format!("MSVC cache file unavailable: {}",path.display()))}
    Ok((path.to_path_buf(),meta.len(),file_sha256(path)?))
}
#[cfg(windows)]
fn msvc_optional_signature(path:&Path)->Result<(PathBuf,u64,String),String>{
    match std::fs::metadata(path){
        Ok(meta) if meta.is_file()=>Ok((path.to_path_buf(),meta.len(),file_sha256(path)?)),
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Ok((path.to_path_buf(),0,String::new())),
        other=>Err(format!("MSVC optional cache file {}: {:?}",path.display(),other))
    }
}
#[cfg(windows)]
fn msvc_signatures(vc:&Path,env:&[(String,std::ffi::OsString)])->Result<Vec<(PathBuf,u64,String)>,String>{
    let vswhere=PathBuf::from(std::env::var_os("ProgramFiles(x86)").ok_or("ProgramFiles(x86) не задан")?)
        .join("Microsoft Visual Studio/Installer/vswhere.exe");
    let cl=resolve_env_exe(env,"cl.exe").ok_or("MSVC x64 compiler not found")?;
    let link=cl.with_file_name("link.exe");
    let vc_dir=vc.parent().ok_or("vcvars64 parent missing")?;
    let vcinstall=env.iter().find(|(k,_)|k.eq_ignore_ascii_case("VCINSTALLDIR")).map(|(_,v)|PathBuf::from(v));
    let sdk=env.iter().find(|(k,_)|k.eq_ignore_ascii_case("WindowsSdkDir")).map(|(_,v)|PathBuf::from(v)).ok_or("WindowsSdkDir missing")?;
    let sdk_version=env.iter().find(|(k,_)|k.eq_ignore_ascii_case("WindowsSDKVersion"))
        .map(|(_,v)|v.to_string_lossy().trim_matches(['\\','/']).to_owned()).filter(|v|!v.is_empty()).ok_or("WindowsSDKVersion missing")?;
    let mut required=vec![vswhere,vc.to_path_buf(),vc_dir.join("vcvarsall.bat"),cl,link,sdk.join("Include").join(sdk_version).join("um/windows.h")];
    let mut optional=Vec::new();
    if let Some(dir)=vcinstall{
        optional.push(dir.join("Auxiliary/Build/Microsoft.VCToolsVersion.default.txt"));
        optional.push(dir.join("Auxiliary/Build/Microsoft.VCToolsVersion.v143.default.txt"));
    }
    required.sort();required.dedup();
    optional.sort();optional.dedup();
    let mut result=required.iter().map(|path|msvc_file_signature(path)).collect::<Result<Vec<_>,_>>()?;
    result.extend(optional.iter().map(|path|msvc_optional_signature(path)).collect::<Result<Vec<_>,_>>()?);
    result.sort_by(|a,b|a.0.cmp(&b.0));
    Ok(result)
}
#[cfg(all(test,windows))]
fn msvc_cache_matches(previous:&MsvcActivation,vc:&Path,inherited:&[(String,Option<std::ffi::OsString>)],signatures:&[(PathBuf,u64,String)])->bool{
    msvc_cache_miss_reason(previous,vc,inherited,signatures).is_none()
}
#[cfg(all(test,windows))]
#[test]
fn msvc_cache_reason_explains_misses_without_exposing_environment(){
    let vc=PathBuf::from("C:/Program Files/Microsoft Visual Studio/VC/Auxiliary/Build/vcvars64.bat");
    let inherited=vec![("PATH".into(),Some(std::ffi::OsString::from("private-environment")))];
    let signatures=vec![(vc.clone(),3,"hash".into())];
    let entry=MsvcActivation{vc:vc.clone(),env:Vec::new(),inherited:inherited.clone(),signatures:signatures.clone()};
    assert_eq!(msvc_cache_miss_reason(&entry,&vc,&inherited,&signatures),None);
    assert_eq!(msvc_cache_miss_reason(&entry,&vc.with_file_name("other.bat"),&inherited,&signatures),Some("Visual Studio installation selection changed"));
    let changed=vec![("PATH".into(),Some(std::ffi::OsString::from("another-private-environment")))];
    assert_eq!(msvc_cache_miss_reason(&entry,&vc,&changed,&signatures),Some("inherited process environment changed"));
    let changed_signatures=vec![(vc.clone(),3,"newhash".into())];
    assert_eq!(msvc_cache_miss_reason(&entry,&vc,&inherited,&changed_signatures),Some("MSVC/SDK file signatures changed"));
}
#[cfg(all(test,windows))]
#[test]
fn msvc_activation_cache_invalidates_on_changes(){
    let root=std::env::temp_dir().join(format!("dbm-msvc-cache-test-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let vc=root.join("vcvars64.bat");
    let other=root.join("other-vcvars64.bat");
    std::fs::write(&vc,b"set A=1").unwrap();
    let digest=file_sha256(&vc).unwrap();
    let inherited=vec![("PATH".to_owned(),Some(std::ffi::OsString::from("fixture")))];
    let signatures=vec![(vc.clone(),7,digest.clone())];
    let entry=MsvcActivation{vc:vc.clone(),env:Vec::new(),inherited:inherited.clone(),signatures:signatures.clone()};
    assert!(msvc_cache_matches(&entry,&vc,&inherited,&signatures));
    assert!(!msvc_cache_matches(&entry,&other,&inherited,&signatures));
    let changed_env=vec![("PATH".to_owned(),Some(std::ffi::OsString::from("changed")))];
    assert!(!msvc_cache_matches(&entry,&vc,&changed_env,&signatures));
    std::fs::write(&vc,b"set A=2").unwrap();
    let changed=vec![(vc.clone(),7,file_sha256(&vc).unwrap())];
    assert_ne!(digest,changed[0].2);
    assert!(!msvc_cache_matches(&entry,&vc,&inherited,&changed));
    let mut missing=signatures.clone();missing[0].2.clear();
    assert!(!msvc_cache_matches(&entry,&vc,&inherited,&missing));
    let absent=root.join("optional-missing.txt");
    let missing_optional=msvc_optional_signature(&absent).unwrap();
    assert_eq!(missing_optional.1,0);
    assert!(missing_optional.2.is_empty());
    std::fs::write(&absent,b"appeared").unwrap();
    assert_ne!(missing_optional,msvc_optional_signature(&absent).unwrap());
    std::fs::remove_file(&vc).unwrap();
    assert!(msvc_file_signature(&vc).is_err(),"missing MSVC script must invalidate the cache");
    std::fs::remove_dir_all(&root).unwrap();
}
#[cfg(windows)]
fn msvc_cache_miss_reason(previous:&MsvcActivation,vc:&Path,inherited:&[(String,Option<std::ffi::OsString>)],signatures:&[(PathBuf,u64,String)])->Option<&'static str>{
    if previous.vc!=vc{return Some("Visual Studio installation selection changed")}
    if previous.inherited!=inherited{return Some("inherited process environment changed")}
    if previous.signatures!=signatures{return Some("MSVC/SDK file signatures changed")}
    None
}
#[cfg(windows)]
static MSVC_DISCOVERY:Mutex<()>=Mutex::new(());

#[cfg(windows)]
type EarlyMsvc=Option<(MsvcActivation,Duration)>;
#[cfg(not(windows))]
type EarlyMsvc=Option<()>;

#[cfg(windows)]
fn validated_msvc_snapshot()->EarlyMsvc {
    let started=std::time::Instant::now();
    let _guard=MSVC_DISCOVERY.try_lock().ok()?;
    let previous=MSVC_ACTIVATION.get()?.lock().ok()?.clone()?;
    let inherited=msvc_inherited();
    if previous.inherited!=inherited{return None}
    let (vc,signatures)=std::thread::scope(|scope|{
        let discovery=scope.spawn(msvc_setup_script);
        let signatures=msvc_signatures(&previous.vc,&previous.env);
        (discovery.join(),signatures)
    });
    let vc=vc.ok()?.ok()?;
    let signatures=signatures.ok()?;
    if msvc_cache_miss_reason(&previous,&vc,&inherited,&signatures).is_some(){return None}
    Some((previous,started.elapsed()))
}

#[cfg(windows)]
fn prewarm_studio_msvc(){
    // Only on Studio selection. Never wait on the UI or start provisioning.
    static START:std::sync::Once=std::sync::Once::new();
    START.call_once(||{
        let _=std::thread::Builder::new().name("studio-msvc".into()).spawn(||{
            let Ok(_guard)=MSVC_DISCOVERY.try_lock() else{return};
            let cache=MSVC_ACTIVATION.get_or_init(||Mutex::new(None));
            if !cache.lock().is_ok_and(|entry|entry.is_none()){return}
            let quiet:Reporter=Arc::new(|_,_,_|{});
            // Failures are not cached. The build always validates or retries.
            let _=msvc_activation_locked(&quiet);
        });
    });
}

#[cfg(windows)]
fn msvc_activation_cached(report:&Reporter)->Result<(PathBuf,Vec<(String,std::ffi::OsString)>),String>{
    let started=std::time::Instant::now();
    let _guard=MSVC_DISCOVERY.lock().map_err(|_|"MSVC discovery lock poisoned")?;
    report("timing",format!("Performance: MSVC discovery wait {} ms",started.elapsed().as_millis()),0);
    msvc_activation_locked(report)
}

#[cfg(windows)]
fn msvc_activation_locked(report:&Reporter)->Result<(PathBuf,Vec<(String,std::ffi::OsString)>),String>{
    let inherited=msvc_inherited();
    let cache=MSVC_ACTIVATION.get_or_init(||Mutex::new(None));
    let previous=cache.lock().map_err(|_|"MSVC activation cache poisoned")?.clone();
    if let Some(previous)=previous{
        // Re-run discovery before cache reuse so an updated VS installation is noticed.
        match msvc_setup_script(){
            Ok(vc)=>match msvc_signatures(&vc,&previous.env){
                Ok(signatures)=>{
                    if let Some(reason)=msvc_cache_miss_reason(&previous,&vc,&inherited,&signatures){
                        report("info",format!("MSVC: in-process activation cache invalidated: {reason}"),0);
                    }else{
                        report("info","MSVC: in-process activation cache hit; compiler and SDK validation follows".into(),0);
                        return Ok((vc,previous.env))
                    }
                }
                Err(error)=>report("info",format!("MSVC: in-process activation cache unavailable: {error}; activating fresh environment"),0),
            },
            Err(error)=>report("info",format!("MSVC: in-process activation cache unavailable: {error}; retrying discovery"),0),
        }
        *cache.lock().map_err(|_|"MSVC activation cache poisoned")?=None;
    }else{
        report("info","MSVC: in-process activation cache empty; activating fresh environment".into(),0);
    }
    let vc=msvc_setup_script()?;
    let mut cmd=msvc_activation_command(&vc)?;
    let env=read_msvc_environment(&mut cmd)?;
    // File signatures are solely a cache optimization, never a prerequisite
    // for using a successfully activated environment.
    match msvc_signatures(&vc,&env){
        Ok(signatures)=>{
            *cache.lock().map_err(|_|"MSVC activation cache poisoned")?=Some(MsvcActivation{
                vc:vc.clone(),env:env.clone(),inherited,signatures
            });
            report("info","MSVC: in-process activation cache primed; compiler and SDK validation follows".into(),0);
        }
        Err(error)=>{
            report("info",format!("MSVC: in-process activation cache not primed: {error}; fresh environment retained for full toolchain validation"),0);
        }
    }
    Ok((vc,env))
}
#[cfg(windows)]
fn msvc_setup_script()->Result<PathBuf,String>{
    let pf=std::env::var_os("ProgramFiles(x86)").ok_or("ProgramFiles(x86) не задан")?;
    let vswhere=PathBuf::from(pf).join("Microsoft Visual Studio").join("Installer").join("vswhere.exe");
    if !vswhere.is_file(){return Err(format!("vswhere.exe не найден: {}",vswhere.display()))}
    let out=Command::new(&vswhere).args(["-latest","-prerelease","-products","*","-requires","Microsoft.VisualStudio.Component.VC.Tools.x86.x64","-utf8","-property","installationPath"]).output().map_err(|e|format!("vswhere: {e}"))?;
    if !out.status.success(){return Err(format!("vswhere: {}",String::from_utf8_lossy(&out.stderr)))}
    let root=String::from_utf8(out.stdout).map_err(|e|format!("vswhere UTF-8: {e}"))?;
    let root=root.trim_start_matches('\u{feff}').trim();
    if root.is_empty(){return Err("vswhere не нашёл Visual Studio с компонентом MSVC x64/x86".into())}
    let vc=PathBuf::from(root).join("VC").join("Auxiliary").join("Build").join("vcvars64.bat");
    if !vc.is_file(){return Err(format!("vcvars64.bat не найден: {}",vc.display()))}
    Ok(vc)
}
#[cfg(windows)]
fn msvc_activation_command(vc:&Path)->Result<Command,String>{
    use std::os::windows::process::CommandExt;
    let vc=vc.to_str().ok_or("Некорректный Unicode в пути vcvars64.bat")?;
    // cmd's /s /c quoting is not the standard Windows argv quoting.
    // Reject shell metacharacters in the installer-provided path before raw_arg.
    if vc.chars().any(|c|matches!(c,'"'|'%'|'!'|'^'|'&'|'|'|'<'|'>'|'\r'|'\n')){
        return Err("Неподдерживаемые символы в пути vcvars64.bat".into())
    }
    let system=std::env::var_os("SystemRoot").ok_or("SystemRoot не задан")?;
    let mut cmd=Command::new(PathBuf::from(system).join("System32").join("cmd.exe"));
    cmd.args(["/d","/u","/s","/c"]).raw_arg(format!("\"call \"{vc}\" >nul && set\"")).creation_flags(0x08000000);
    Ok(cmd)
}
#[cfg(windows)]
fn read_msvc_environment(cmd:&mut Command)->Result<Vec<(String,std::ffi::OsString)>,String>{
    let out=cmd.output().map_err(|e|format!("Запуск vcvars64: {e}"))?;
    if !out.status.success(){return Err(format!("vcvars64 exit {}: {}",out.status,String::from_utf8_lossy(&out.stderr)))}
    let decoded=String::from_utf16_lossy(&out.stdout.chunks_exact(2).map(|b|u16::from_le_bytes([b[0],b[1]])).collect::<Vec<_>>());
    let mut env=Vec::new();
    for line in decoded.trim_start_matches('\u{feff}').lines(){
        if let Some((key,value))=line.split_once('='){
            if ["PATH","INCLUDE","LIB","LIBPATH","WindowsSdkDir","WindowsSDKVersion","VCToolsInstallDir","VCToolsVersion","VCINSTALLDIR","VSINSTALLDIR","UniversalCRTSdkDir","UCRTVersion"].iter().any(|k|k.eq_ignore_ascii_case(key)){
                env.push((key.to_owned(),std::ffi::OsString::from(value)));
            }
        }
    }
    for required in ["PATH","INCLUDE","LIB","LIBPATH","WindowsSdkDir","VCToolsInstallDir"]{
        if !env.iter().any(|(key,value)|key.eq_ignore_ascii_case(required)&&!value.is_empty()){
            return Err(format!("vcvars64 не предоставил {required}"))
        }
    }
    let cl=resolve_env_exe(&env,"cl.exe").ok_or("vcvars64 PATH не содержит cl.exe")?;
    if !cl.to_string_lossy().to_ascii_lowercase().ends_with("\\bin\\hostx64\\x64\\cl.exe"){
        return Err(format!("vcvars64 выбрал не MSVC x64: {}",cl.display()))
    }
    Ok(env)
}
#[cfg(windows)]
fn resolve_env_exe(env:&[(String,std::ffi::OsString)],name:&str)->Option<PathBuf>{
    let path=env.iter().find(|(k,_)|k.eq_ignore_ascii_case("PATH"))?.1.as_os_str();
    std::env::split_paths(path).map(|dir|dir.join(name)).find(|p|p.is_file())
}
#[cfg(windows)]
fn portable_environment(report:&Reporter,activation:Result<(PathBuf,Vec<(String,std::ffi::OsString)>),String>)->Result<Vec<(String,std::ffi::OsString)>,String>{
    let deps=config_file("dependencies")?;
    let cache=config_file("cache")?;
    let temp=cache.join("temp");
    for p in [&deps,&cache,&temp]{std::fs::create_dir_all(p).map_err(|e|e.to_string())?;}
    let mut compiler_env=Vec::new();
    match activation{
        Ok((vc,env))=>{compiler_env=env;report("info",format!("MSVC: {}",vc.display()),0);}
        Err(error)=>report("info",format!("MSVC: {error}; проверяем унаследованный PATH"),0),
    }
    let mut paths=Vec::new();
    for p in [deps.join("rust").join("bin"),deps.join("cmake").join("bin"),deps.join("ninja"),deps.join("node"),deps.join("python")]{
        if p.is_dir(){paths.push(p);}
    }
    if let Some(p)=compiler_env.iter().find(|(k,_)|k.eq_ignore_ascii_case("PATH")).map(|(_,v)|v.clone()).or_else(||std::env::var_os("PATH")){paths.extend(std::env::split_paths(&p));}
    let path=std::env::join_paths(paths).map_err(|e|e.to_string())?;
    let mut env=vec![("PATH".into(),path.clone()),("TEMP".into(),temp.clone().into_os_string()),("TMP".into(),temp.into_os_string()),("CMAKE_BUILD_PARALLEL_LEVEL".into(),"1".into())];
    env.extend(compiler_env.into_iter().filter(|(k,_)|!k.eq_ignore_ascii_case("PATH")));
    // Preserve existing rustup toolchains unless a complete portable toolchain is present.
    let rust=deps.join("rust");
    if rust.join("bin").join("cargo.exe").is_file()&&rust.join("bin").join("rustc.exe").is_file(){
        let cargo=cache.join("cargo");std::fs::create_dir_all(&cargo).map_err(|e|e.to_string())?;
        env.push(("CARGO_HOME".into(),cargo.into_os_string()));
    }
    for tool in ["cargo.exe","rustc.exe","cmake.exe","ninja.exe","cl.exe"]{
        let found=std::env::split_paths(&path).any(|p|p.join(tool).is_file());
        report("info",format!("Environment Doctor: {tool}: {}",if found{"PATH OK"}else{"не найден в PATH"}),0);
    }
    let sdk=env.iter().find(|(k,_)|k.eq_ignore_ascii_case("WindowsSdkDir")).map(|(_,v)|PathBuf::from(v)).or_else(||std::env::var_os("WindowsSdkDir").map(PathBuf::from)).or_else(||std::env::var_os("ProgramFiles(x86)").map(|p|PathBuf::from(p).join("Windows Kits").join("10")));
    report("info",format!("Windows SDK: {}",sdk.filter(|p|p.join("Include").is_dir()).map(|p|p.display().to_string()).unwrap_or_else(||"не обнаружен".into())),0);
    report("info",format!("Portable cache: {}",cache.display()),0);
    Ok(env)
}
// Cargo, not rustc, distinguishes a rustup proxy from a standalone binary.
// Standalone rustc can report --version even when passed an unsupported +toolchain.
fn select_rust_invocation(required:&str,mut probe:impl FnMut(&str,&[&str])->Result<String,String>)->Result<(String,String,bool),String>{
    let plus=format!("+{required}");
    let (rust,cargo,standalone)=match probe("cargo",&[&plus,"--version"]){
        Ok(cargo)=>(probe("rustc",&[&plus,"--version"])?,cargo,false),
        Err(pinned_error)=>{
            let cargo=probe("cargo",&["--version"]).map_err(|error|format!("{pinned_error}; standalone Cargo: {error}"))?;
            (probe("rustc",&["--version"])?,cargo,true)
        }
    };
    if rust.split_whitespace().nth(1)!=Some(required){return Err(format!("Нужен Rust {required}, обнаружен {rust}"))}
    if cargo.split_whitespace().nth(1)!=Some(required){return Err(format!("Нужен Cargo {required}, обнаружен {cargo}"))}
    Ok((rust,cargo,standalone))
}
fn rust_step_args<'a>(executable:&str,args:&'a [String],standalone:bool,required:Option<&str>)->Result<&'a [String],String>{
    if standalone&&matches!(executable,"cargo"|"rustc"){
        if let Some(pin)=args.first().and_then(|a|a.strip_prefix('+')){
            if Some(pin)!=required{return Err(format!("Portable Rust: профиль запрашивает неподтверждённый toolchain +{pin}"))}
            return Ok(&args[1..])
        }
    }
    Ok(args)
}
#[cfg(test)]
#[test]
fn rust_mode_is_decided_by_cargo_not_rustc(){
    let mut calls=Vec::new();
    let (rust,cargo,standalone)=select_rust_invocation("1.100.1",|exe,args|{
        calls.push(format!("{exe} {}",args.join(" ")));
        if exe=="cargo"&&args[0]=="+1.100.1"{return Err("no such command: +1.100.1".into())}
        Ok(format!("{exe} 1.100.1 (fixture)"))
    }).unwrap();
    assert!(standalone);
    assert_eq!(rust,"rustc 1.100.1 (fixture)");
    assert_eq!(cargo,"cargo 1.100.1 (fixture)");
    assert_eq!(calls,["cargo +1.100.1 --version","cargo --version","rustc --version"]);
    let args=vec!["+1.100.1".to_string(),"metadata".to_string(),"--locked".to_string()];
    assert_eq!(rust_step_args("cargo",&args,true,Some("1.100.1")).unwrap(),&args[1..]);
    assert_eq!(rust_step_args("rustc",&args,true,Some("1.100.1")).unwrap(),&args[1..]);
    assert_eq!(rust_step_args("cargo",&args,false,Some("1.100.1")).unwrap(),&args[..]);
    assert!(rust_step_args("cargo",&args,true,Some("1.99.0")).is_err());
}
#[cfg(test)]
#[test]
fn rust_mode_rejects_mismatched_cargo_and_preserves_rustup(){
    let (_,_,standalone)=select_rust_invocation("1.100.1",|exe,_|Ok(format!("{exe} 1.100.1 (fixture)"))).unwrap();
    assert!(!standalone);
    let mismatch=select_rust_invocation("1.100.1",|exe,args|{
        if exe=="cargo"&&args[0].starts_with('+'){return Err("not a proxy".into())}
        Ok(if exe=="cargo"{"cargo 1.99.0".into()}else{"rustc 1.100.1".into()})
    }).unwrap_err();
    assert!(mismatch.contains("Нужен Cargo 1.100.1"));
}
#[cfg(all(test,windows))]
#[test]
fn actual_standalone_cargo_executes_pinned_profile_without_rustup_directive(){
    // rustup which returns the actual binaries, not the rustup proxy in .cargo/bin.
    let which=Command::new("rustup").args(["which","--toolchain","1.100.1","cargo"]).output().expect("rustup in Windows CI");
    assert!(which.status.success(),"{}",String::from_utf8_lossy(&which.stderr));
    let cargo=PathBuf::from(String::from_utf8(which.stdout).unwrap().trim());
    let rustc=cargo.with_file_name("rustc.exe");
    let probe=|exe:&str,args:&[&str]|{
        let out=Command::new(if exe=="cargo"{&cargo}else{&rustc}).args(args).output().map_err(|e|e.to_string())?;
        if !out.status.success(){return Err(String::from_utf8_lossy(&out.stderr).into_owned())}
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    assert!(probe("cargo",&["+1.100.1","--version"]).is_err());
    let (_,_,standalone)=select_rust_invocation("1.100.1",probe).unwrap();
    assert!(standalone);
    let directory=std::env::temp_dir().join(format!("dbm-direct-cargo-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(directory.join("src")).unwrap();
    std::fs::write(directory.join("Cargo.toml"),"[package]\nname=\"dbm_direct_cargo\"\nversion=\"0.0.0\"\nedition=\"2021\"\n").unwrap();
    std::fs::write(directory.join("src/main.rs"),"fn main(){}").unwrap();
    let args=["+1.100.1","metadata","--offline","--no-deps","--format-version","1"].map(str::to_string);
    let out=Command::new(&cargo).args(rust_step_args("cargo",&args,standalone,Some("1.100.1")).unwrap()).current_dir(&directory).env("RUSTC",&rustc).output().unwrap();
    let _=std::fs::remove_dir_all(&directory);
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("dbm_direct_cargo"));
}
#[cfg(all(test,windows))]
#[test]
fn actual_msvc_activation_from_non_developer_shell(){
    let vc=msvc_setup_script().unwrap();
    let mut cmd=msvc_activation_command(&vc).unwrap();
    let system=PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    cmd.env("PATH",std::env::join_paths([system.join("System32"),system.clone()]).unwrap());
    for key in ["INCLUDE","LIB","LIBPATH","WindowsSdkDir","WindowsSDKVersion","VCToolsInstallDir","VCToolsVersion","VCINSTALLDIR","VSINSTALLDIR","UniversalCRTSdkDir","UCRTVersion","VSCMD_VER","VSCMD_ARG_HOST_ARCH","VSCMD_ARG_TGT_ARCH","__VSCMD_PREINIT_PATH"]{cmd.env_remove(key);}
    let env=read_msvc_environment(&mut cmd).unwrap();
    let cl=resolve_env_exe(&env,"cl.exe").unwrap();
    assert!(cl.with_file_name("link.exe").is_file());
    println!("Cold MSVC activation PASS: {}",cl.display());
}
#[cfg(windows)]
fn tool_probe(root:&Path,env:&[(String,std::ffi::OsString)],report:&Reporter,exe:&str,args:&[&str])->Result<String,String>{
        use std::os::windows::process::CommandExt;
        let resolved=if matches!(exe,"cargo"|"rustc"){
            resolve_env_exe(env,&format!("{exe}.exe")).ok_or_else(||format!("Не найден {exe} в PATH сборки"))?
        }else{PathBuf::from(exe)};
        let started=std::time::Instant::now();
        let out=Command::new(resolved).args(args).envs(env.iter().map(|(k,v)|(k,v))).current_dir(external_path(root))
            .creation_flags(0x08000000).output().map_err(|e|format!("Не найден {exe}: {e}"))?;
        report("timing",format!("Performance: toolchain probe {exe} {} ms",started.elapsed().as_millis()),0);
        if !out.status.success(){return Err(format!("Проверка {exe} {:?}: {}",args,String::from_utf8_lossy(&out.stderr)))}
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
#[cfg(windows)]
fn verify_toolchain(root:&Path,build:&BuildProfile,env:&[(String,std::ffi::OsString)],report:&Reporter,
    npm:Option<std::thread::ScopedJoinHandle<'_,Result<String,String>>>)->Result<(String,bool),String>{
    let probe=|exe:&str,args:&[&str]|tool_probe(root,env,report,exe,args);
    let timed_hash=|label:&str,path:&Path|->Result<String,String>{
        let started=std::time::Instant::now();
        let result=file_sha256(path);
        report("timing",format!("Performance: toolchain hash {label} {} ms",started.elapsed().as_millis()),0);
        result
    };
    let required=build.prerequisites.get("rust").map(String::as_str).ok_or("Профиль не содержит версию Rust")?;
    // Each group reads the already assembled environment. Resolve the real tools
    // and hash their bytes on every invocation, even when Smart Skip will hit.
    // Wait for EVERY group before returning an error; no detached verification.
    let (rust_result,git_result,msvc_result,node_result,vulkan_result,clang_result)=std::thread::scope(|scope|{
        let rust=scope.spawn(||select_rust_invocation(required,|exe,args|probe(exe,args)));
        let git=scope.spawn(||probe("git",&["--version"]));
        let msvc=scope.spawn(||->Result<(PathBuf,String),String>{
            let cl=resolve_env_exe(env,"cl.exe").ok_or("MSVC x64: cl.exe не найден после активации Visual Studio. Проверьте компонент C++ Build Tools (MSVC x64/x86) и журнал MSVC/vswhere выше.")?;
            let sha=timed_hash("msvc",&cl)?;
            Ok((cl,sha))
        });
        let node=scope.spawn(||->Result<Option<(String,Vec<(&str,Result<String,String>)>)>,String>{
            let Some(node_file)=build.prerequisites.get("nodeVersionFile") else{return Ok(None)};
            let expected=std::fs::read_to_string(safe_relative(root,node_file)?).map_err(|e|e.to_string())?;
            // All five read the same finalized environment; npm --version
            // does not depend on the result of the separate Node probe.
            // Join every reader before returning even on a wrong Node version.
            let started=std::time::Instant::now();
            let (actual,results)=std::thread::scope(|inner|{
                let handles=["python","cmake","ninja"].into_iter()
                    .map(|tool|(tool,std::thread::Builder::new().spawn_scoped(inner,move ||probe(tool,&["--version"]))))
                    .collect::<Vec<_>>();
                let actual=probe("node",&["--version"]);
                let npm_version=match npm {
                    Some(handle)=>handle.join().unwrap_or_else(|_|Err("Проверка npm: поток завершился аварийно".into())),
                    None=>probe("npm.cmd",&["--version"]),
                };
                let results=std::iter::once(("npm.cmd",npm_version)).chain(handles.into_iter().map(|(tool,handle)|{
                    let result=match handle {
                        Ok(handle)=>handle.join().unwrap_or_else(|_|Err(format!("Проверка {tool}: поток завершился аварийно"))),
                        Err(_)=>probe(tool,&["--version"]),
                    };
                    (tool,result)
                })).collect::<Vec<_>>();
                (actual,results)
            });
            report("timing",format!("Performance: toolchain node fanout {} ms",started.elapsed().as_millis()),0);
            let actual=actual?;
            if actual.trim_start_matches('v')!=expected.trim().trim_start_matches('v'){
                return Err(format!("Нужен Node.js {}, обнаружен {actual}. Установите указанную версию Node.js.",expected.trim()))
            }
            Ok(Some((actual,results)))
        });
        let vulkan=scope.spawn(||->Result<Option<String>,String>{
            let Some(expected)=build.prerequisites.get("vulkanSdk") else{return Ok(None)};
            let sdk=env.iter().find(|(k,_)|k=="VULKAN_SDK").map(|(_,v)|PathBuf::from(v)).ok_or("Vulkan SDK не найден")?;
            if !valid_vulkan_sdk(&sdk){return Err("Vulkan SDK неполный".into())}
            // CI compact bundle has its own manifest verification. Other SDKs
            // retain the exact header and executable-byte SHA checks.
            let header=std::fs::read_to_string(sdk.join("Include/vulkan/vulkan_core.h")).map_err(|e|e.to_string())?;
            let patch=expected.rsplit('.').nth(1).ok_or("Неверная версия Vulkan SDK")?;
            if !header.lines().any(|l|l.split_whitespace().collect::<Vec<_>>()==["#define","VK_HEADER_VERSION",patch]){
                return Err(format!("Нужен Vulkan SDK {expected}; версия headers не соответствует"))
            }
            let sha=timed_hash("glslc",&sdk.join("Bin/glslc.exe"))?;
            Ok(Some(format!("{} · glslc {sha}",sdk.display())))
        });
        let clang=scope.spawn(||->Result<Option<String>,String>{
            let Some(hint)=build.steps.iter().find_map(|s|s.env.get("LIBCLANG_PATH")) else{return Ok(None)};
            let clang=discover_clang(hint).ok_or("Libclang не найден")?;
            let dll=if clang.join("libclang.dll").is_file(){clang.join("libclang.dll")}else{clang.join("clang.dll")};
            Ok(Some(timed_hash("libclang",&dll)?))
        });
        // Joining all verification threads before applying any result preserves
        // the deterministic failure and final BTreeMap insertion order.
        let rust=rust.join().unwrap_or_else(|_|Err("Проверка Rust: поток завершился аварийно".into()));
        let git=git.join().unwrap_or_else(|_|Err("Проверка git: поток завершился аварийно".into()));
        let msvc=msvc.join().unwrap_or_else(|_|Err("Проверка MSVC: поток завершился аварийно".into()));
        let node=node.join().unwrap_or_else(|_|Err("Проверка Node: поток завершился аварийно".into()));
        let vulkan=vulkan.join().unwrap_or_else(|_|Err("Проверка Vulkan: поток завершился аварийно".into()));
        let clang=clang.join().unwrap_or_else(|_|Err("Проверка libclang: поток завершился аварийно".into()));
        (rust,git,msvc,node,vulkan,clang)
    });
    let mut versions=std::collections::BTreeMap::new();
    let (rust,cargo,standalone)=rust_result?;
    report("info",format!("Rust mode: {}",if standalone{"portable/standalone (без +toolchain)"}else{"rustup (+toolchain)"}),0);
    versions.insert("rustc".to_owned(),rust);
    versions.insert("cargo".into(),cargo);
    versions.insert("git".into(),git_result?);
    let (cl,cl_sha)=msvc_result?;
    versions.insert("where.exe".into(),cl.to_string_lossy().into_owned());
    versions.insert("msvc-sha256".into(),cl_sha);
    for key in ["RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","CC","CXX","CFLAGS","CXXFLAGS","CARGO_TARGET_DIR","CARGO_BUILD_TARGET","RUSTUP_TOOLCHAIN","CMAKE_PREFIX_PATH","CMAKE_TOOLCHAIN_FILE","RUSTC_WRAPPER","RUSTC_WORKSPACE_WRAPPER"]{
        if let Some(value)=std::env::var_os(key){versions.insert(format!("env:{key}"),value.to_string_lossy().into_owned());}
    }
    if let Some((actual,results))=node_result?{
        versions.insert("node".into(),actual);
        for (tool,result) in results{versions.insert(tool.into(),result?);}
    }
    if let Some(sdk)=vulkan_result?{versions.insert("vulkan-sdk".into(),sdk);}
    for (k,v) in env.iter().filter(|(k,_)|!matches!(k.as_str(),"TEMP"|"TMP")){
        versions.insert(format!("env:{k}"),v.to_string_lossy().into_owned());
    }
    if let Some(sha)=clang_result?{versions.insert("libclang".into(),sha);}
    // Record tool versions, not the full inherited process environment.
    for (k,v) in versions.iter().filter(|(k,_)|!k.starts_with("env:")){report("toolchain",format!("{k}: {v}"),0);}
    let encoded=serde_json::to_string(&versions).map_err(|e|e.to_string())?;
    Ok((build_graph::digest(encoded.as_bytes()),standalone))
}
fn execute_profile(root:&Path,build:&BuildProfile,state:Arc<Mutex<JobState>>,early_msvc:EarlyMsvc,report:Reporter)->Result<bool,String>{
    let profile_started=std::time::Instant::now();
    let prepare_dependencies=||->Result<Option<PathBuf>,String>{
    #[cfg(windows)]
    if build.repository.is_some() && !build.steps.iter().any(|s|s.env.contains_key("LIBCLANG_PATH")){
        let node=build.prerequisites.get("nodeVersionFile").map(|file|std::fs::read_to_string(safe_relative(root,file)?).map_err(|e|e.to_string())).transpose()?.unwrap_or_default();
        prepare_build_tools(&state,&report,!node.trim().is_empty(),node.trim(),build.prerequisites.get("rust").map_or("",String::as_str))?;
    }
    report("timing",format!("Performance: dependency preparation (without clang) {} ms",profile_started.elapsed().as_millis()),0);
    let clang_started=std::time::Instant::now();
    #[cfg(windows)]
    report("info","Toolchain: начинается подготовка компонентов до компиляции".into(),0);
    let clang=match build.steps.iter().find_map(|s|s.env.get("LIBCLANG_PATH")){
        Some(hint)=>{
            let version=match build.prerequisites.get("nodeVersionFile"){Some(file)=>std::fs::read_to_string(safe_relative(root,file)?).map_err(|e|e.to_string())?,None=>String::new()};
            prepare_build_tools(&state,&report,true,version.trim(),build.prerequisites.get("rust").map_or("",String::as_str))?;let p=prepare_clang(hint,&state,&report)?;report("info",format!("LLVM LIBCLANG_PATH: {}",p.display()),0);Some(p)},
        None=>None
    };
    report("timing",format!("Performance: clang/dependency preparation {} ms",clang_started.elapsed().as_millis()),0);
    Ok(clang)
    };
    #[cfg(windows)]
    let (clang,mut portable_env)=std::thread::scope(|scope|->Result<_,String>{
        // MSVC discovery reads installed tools; provisioning writes portable tools.
        // Join before constructing the final PATH.
        report("info","MSVC: поиск vswhere и активация установленного окружения".into(),0);
        let activation=scope.spawn(||{
            let started=std::time::Instant::now();
            if let Some((snapshot,elapsed))=early_msvc {
                if snapshot.inherited==msvc_inherited(){
                    report("timing",format!("Performance: MSVC validation {} ms (parallel with Git)",elapsed.as_millis()),0);
                    report("info","MSVC: in-process activation cache hit; compiler and SDK validation follows".into(),0);
                    return (Ok((snapshot.vc,snapshot.env)),started.elapsed());
                }
            }
            let result=msvc_activation_cached(&report);
            (result,started.elapsed())
        });
        let clang=prepare_dependencies();
        let environment_started=std::time::Instant::now();
        let (activation,elapsed)=activation.join().map_err(|_|"MSVC activation thread panicked".to_owned())?;
        let clang=clang?;
        report("timing",format!("Performance: MSVC activation (overlapping dependency preparation) {} ms",elapsed.as_millis()),0);
        let env=portable_environment(&report,activation)?;
        report("timing",format!("Performance: portable environment (remaining wait and assembly) {} ms",environment_started.elapsed().as_millis()),0);
        Ok((clang,env))
    })?;
    #[cfg(not(windows))]
    let clang=prepare_dependencies()?;
    let vulkan_started=std::time::Instant::now();
    #[cfg(windows)]
    if build.steps.iter().any(|s|s.args.iter().any(|a|a.split(',').any(|f|f=="vulkan"))){
        let sdk=prepare_vulkan_sdk(&state,&report)?;
        report("info",format!("VULKAN_SDK: {}",sdk.display()),0);
        if let Some((_,path))=portable_env.iter_mut().find(|(k,_)|k=="PATH"){
            let paths=std::iter::once(sdk.join("Bin")).chain(std::env::split_paths(path));
            *path=std::env::join_paths(paths).map_err(|e|e.to_string())?;
        }
        let prefix=std::iter::once(sdk.clone()).chain(std::env::var_os("CMAKE_PREFIX_PATH").iter().flat_map(|p|std::env::split_paths(p)).collect::<Vec<_>>());
        portable_env.push(("CMAKE_PREFIX_PATH".into(),std::env::join_paths(prefix).map_err(|e|e.to_string())?));
        portable_env.push(("VULKAN_SDK".into(),sdk.into_os_string()));
    }
    report("timing",format!("Performance: Vulkan discovery {} ms",vulkan_started.elapsed().as_millis()),0);
    report("timing",format!("Performance: toolchain preparation {} ms",profile_started.elapsed().as_millis()),0);
    let verification_started=std::time::Instant::now();
    let production=load_settings()?.production_build || (std::env::var("CI").as_deref()==Ok("true")&&std::env::var_os("DBM_CI_GUI_WORKSPACE").is_some()&&std::env::var("DBM_CI_SMART_SKIP").as_deref()!=Ok("true"));
    let (mut graph,standalone_rust)=std::thread::scope(|scope|->Result<_,String>{
        // Самая длинная проверка стартует на готовом PATH до обхода дерева
        // и массового чтения DLL. Вывод npm никогда не переносится между запусками.
        #[cfg(windows)]
        let npm=if build.repository.is_some() && build.prerequisites.contains_key("nodeVersionFile"){
            std::thread::Builder::new().spawn_scoped(scope,||tool_probe(root,&portable_env,&report,"npm.cmd",&["--version"])).ok()
        }else{None};
        let tree=scope.spawn(||build_graph::Graph::read_tree(root,build));
        // Запросы версий остаются обязательными. Пока они идут, SHA читается
        // под защитой от записи. Неудача лишь отключает оптимизацию.
        let scan=std::thread::Builder::new().spawn_scoped(scope,||{
            let started=std::time::Instant::now();
            let files=build_graph::warm_outputs(root,build,production);
            (files,started.elapsed())
        });
        #[cfg(windows)]
        let (tools,standalone_rust)=if build.repository.is_some(){verify_toolchain(root,build,&portable_env,&report,npm)?}else{(String::new(),false)};
        #[cfg(not(windows))]
        let (tools,standalone_rust)=(String::new(),false);
        report("timing",format!("Performance: toolchain verification {} ms",verification_started.elapsed().as_millis()),0);
        let graph_started=std::time::Instant::now();
        let tree=tree.join().map_err(|_|"Ошибка чтения дерева Git")??;
        let mut graph=build_graph::Graph::from_tree(root,build,tools,production,tree)?;
        if let Ok(handle)=scan {
            if let Ok((files,elapsed))=handle.join(){
                if let Some(graph)=graph.as_mut(){
                    report("timing",format!("Performance: protected output SHA {} ms (parallel), ready={}",elapsed.as_millis(),files.is_some()),0);
                    graph.warm=files;
                }
            }
        }
        report("timing",format!("Performance: graph initialization {} ms (remaining)",graph_started.elapsed().as_millis()),0);
        Ok((graph,standalone_rust))
    })?;
    #[cfg(windows)]
    let compiler_cache=if std::env::var("DBM_NATIVE_COMPILER_CACHE").as_deref()==Ok("1")
        && compiler_cache::eligible(build.repository.as_deref(),build.source_sha.as_deref()) {
        let setup=(||->Result<compiler_cache::Cache,String>{
            for key in ["RUSTC_WRAPPER","RUSTC_WORKSPACE_WRAPPER","CMAKE_CXX_COMPILER_LAUNCHER"]{
                if std::env::var_os(key).is_some_and(|v|!v.is_empty()){return Err(format!("existing {key} preserved"))}
            }
            let managed=config_file("dependencies")?.join("sccache").join("sccache.exe");
            let exe=if managed.is_file(){managed}else{resolve_env_exe(&portable_env,"sccache.exe").ok_or("sccache 0.23.0 not installed")?};
            let dir=std::path::absolute(config_file("cache")?.join("native-compiler-v1")).map_err(|e|e.to_string())?;
            let cache=compiler_cache::Cache::open(external_path(&exe),external_path(&dir))?;
            report("info",format!("DBM compiler cache active: {} (C++ direct=false; Rust strict paths)",dir.display()),0);
            Ok(cache)
        })();
        match setup{Ok(cache)=>Some(cache),Err(error)=>{report("info",format!("DBM compiler cache unavailable; unchanged build: {error}"),0);None}}
    }else{None};
    let mut current_group=String::new();
    let mut group_key=String::new();
    let mut group_cached=false;
    let mut cached_only=!production && graph.is_some() && !build.steps.is_empty();
    let total=build.steps.len();
    let build_started=std::time::Instant::now();
    let mut costs=std::collections::BTreeMap::<String,Duration>::new();
    report("info",format!("Профиль: {} шагов. Исходники остаются неизменными.",total),0);
    for (i,step) in build.steps.iter().enumerate(){
        if state.lock().map_err(|e|e.to_string())?.cancel{return Err("Остановлено пользователем".into())}
        if let Some(graph)=graph.as_mut(){
            if step.component!=current_group{
                if !current_group.is_empty() && !group_cached{graph.finish(&current_group,std::mem::take(&mut group_key))?;}
                current_group=step.component.clone();
                let cache_started=std::time::Instant::now();
                let reason;
                (group_key,group_cached,reason)=graph.start(&current_group,&build.steps)?;
                report("info",format!("Cache decision: {}: {}",current_group,reason),i+1);
                report("timing",format!("Performance: component {} cache decision {} ms; hit={}",current_group,cache_started.elapsed().as_millis(),group_cached),i+1);
            }
        }
        if step.production_only && !production {
            report("step",format!("{}/{} · Production only",i+1,total),i+1);
            report("skipped","Fast: тестовый шаг не выполнялся".into(),i+1);
            report("timing",format!("Шаг {}/{}: 0 мс (пропущен)",i+1,total),i+1);continue
        }
        if group_cached {
            report("step",format!("{}/{} · {}: проверенный кэш",i+1,total,step.component),i+1);
            report("cached",format!("{}: SHA входов и результатов совпали",step.component),i+1);
            report("timing",format!("Шаг {}/{}: 0 мс (кэш)",i+1,total),i+1);continue
        }
        cached_only=false;
        report("step",format!("{}/{} · {} {} {}",i+1,total,step.operation,step.executable,step.args.join(" ")),i+1);
        let cwd=safe_relative(&root,&step.cwd)?;
        let step_started=std::time::Instant::now();
        match step.operation.as_str(){
            "process"=>{
                let allowed=["cargo","npm","python","dotnet","rustc"];
                if !allowed.contains(&step.executable.as_str()){return Err(format!("Команда не разрешена: {}",step.executable))}
                let executable=if step.executable=="npm"{"npm.cmd"}else{step.executable.as_str()};
                #[cfg(windows)]
                let executable=if matches!(executable,"cargo"|"rustc"){
                    resolve_env_exe(&portable_env,&format!("{executable}.exe")).ok_or_else(||format!("Не найден {executable} в PATH сборки"))?
                }else{PathBuf::from(executable)};
                #[cfg(windows)]
                let cache_for_step=compiler_cache.as_ref().filter(|_|compiler_cache::release_compile(&step.executable,&step.args,&step.component));
                let native_target_name=step.env.get("CARGO_TARGET_DIR").map(String::as_str);
                #[cfg(windows)]
                let native_target_name=if cache_for_step.is_some() && step.component=="worker"
                    && native_target_name==Some(".dbm-vk") {Some(compiler_cache::NATIVE_TARGET)}else{native_target_name};
                #[cfg(windows)]
                let native_drive=if step.executable=="cargo" && step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL") && native_target_name.is_some_and(|target|native_short_path_required(&cwd,target)) {
                    let mapping=NativeDrive::new(&cwd)?;
                    report("info",format!("Native short path: {} -> {}",cwd.display(),mapping.root.display()),i+1);
                    Some(mapping)
                }else{None};
                #[cfg(windows)]
                if step.executable=="cargo" && step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL"){
                    if let Some(target)=native_target_name{
                        safe_relative(&cwd,target)?;
                        let native_root=native_drive.as_ref().map(|mapping|mapping.root.clone()).unwrap_or_else(||external_path(&cwd));
                        report("info",format!("Native target audit: {}",native_root.join(target).display()),i+1);
                        for backup in migrate_native_cmake(&native_root.join(target))?{
                            report("info",format!("Native CMake migration: preserved incompatible tree at {}",backup.display()),i+1);
                        }
                    }
                }
                let mut native_retry=0;
                loop {
                #[cfg(windows)]
                if step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL"){
                    let ninja=resolve_env_exe(&portable_env,"ninja.exe").ok_or("Native Doctor: ninja.exe not found")?;
                    let cmake=resolve_env_exe(&portable_env,"cmake.exe").ok_or("Native Doctor: cmake.exe not found")?;
                    let mut probe=Command::new(&ninja);
                    probe.arg("--version").current_dir(external_path(&cwd)).envs(portable_env.iter().map(|(k,v)|(k,v)));
                    let result=probe.output().map_err(|e|format!("Native Doctor: {}: {e}",ninja.display()))?;
                    if !result.status.success(){return Err("Native Doctor: ninja --version failed".into())}
                    report("info",format!("Native Doctor: Ninja {} at {}; CMake {}",decode_output(&result.stdout).trim(),ninja.display(),cmake.display()),i+1);
                }
                let args=rust_step_args(&step.executable,&step.args,standalone_rust,build.prerequisites.get("rust").map(String::as_str))?;
                let args:Vec<String>=args.into_iter().map(|arg|if arg=="__DBM_STABLE_RUNTIME__" {studio::runtime_script()}else if studio::is_038_marker(&arg) {profile_folder().map(|p|external_path(&p.join("drmllmstudio-stable-038/stable_runtime_038_v2.py")).to_string_lossy().into_owned())}else if arg=="__DBM_MODULAR_TOOLS__" {profile_folder().map(|p|external_path(&p.join("drmllmstudio-modular-745")).to_string_lossy().into_owned())}else if arg=="__DBM_LOCAL_MODULAR_TOOLS__" {profile_folder().map(|p|external_path(&p.join("drmllmstudio-modular-local")).to_string_lossy().into_owned())}else{Ok(arg.clone())}).collect::<Result<_,String>>()?;
                let native=step.executable=="cargo" && step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL");
                let target=native_target_name.filter(|_|native).map(|p|cwd.join(p));
                let before=target.as_deref().and_then(ninja_objects);
                if let Some(old)=&before{
                    report("info",format!("Ninja · записей объектов до запуска: {}",old.len()),i+1);
                }
                let mut args=args;
                if native{args.push("-vv".to_string());}
                let direct=||{let mut c=Command::new(&executable);c.args(&args);c};
                #[cfg(windows)]
                let mut cmd=if native{
                    if let Some(c)=utf8_native_command(&executable,&args){
                        report("info","MSVC · консоль UTF-8 до запуска Cargo".into(),i+1);
                        c
                    }else{direct()}
                }else{direct()};
                #[cfg(not(windows))]
                let mut cmd=direct();
                cmd.current_dir(external_path(&cwd)).stdout(Stdio::piped()).stderr(Stdio::piped());
                // Scope the watchdog to dependency installation; never time-limit Rust builds.
                let npm_ci=step.executable=="npm" && step.args.first().map(String::as_str)==Some("ci");
                if npm_ci{
                    cmd.args(["--loglevel=verbose","--progress=false"]);
                    report("info","npm ci: подробный журнал; предупреждение без вывода 300 с, общий лимит 1800 с; npm-кэш сохраняется".into(),i+1);
                }
                #[cfg(windows)]
                {
                    cmd.envs(portable_env.iter().map(|(k,v)|(k,v)));
                    if let Some(mapping)=&native_drive{cmd.current_dir(&mapping.root);}
                }
                if step.executable=="python" && step.args.iter().any(|arg|studio::is_038_marker(arg)){
                    let shared=std::path::absolute(config_file("cache")?.join("components-v1")).map_err(|e|e.to_string())?;
                    cmd.env("DBM_RUNTIME_CAS",external_path(&shared));
                    report("info",format!("Runtime CAS: {}",shared.display()),i+1);
                }
                let env_allowed=["LLAMA_BUILD_SHARED_LIBS","GGML_CCACHE","GGML_NATIVE","CMAKE_BUILD_PARALLEL_LEVEL","CMAKE_GENERATOR","CARGO_TARGET_DIR","LIBCLANG_PATH","DRM_BUILD_RELEASE_TAG"];
                for (key,value) in &step.env {if !env_allowed.contains(&key.as_str()){return Err(format!("Переменная окружения не разрешена: {key}"))}cmd.env(key,value);}
                if step.executable=="cargo" && step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL"){
                    let limit=4;
                    let jobs=step.env.get("CMAKE_BUILD_PARALLEL_LEVEL").and_then(|v|v.parse::<usize>().ok()).unwrap_or(2).clamp(1,limit).to_string();
                    #[cfg(windows)]
                    {
                        let ninja=resolve_env_exe(&portable_env,"ninja.exe").ok_or("Ninja unavailable")?;
                        let cmake=resolve_env_exe(&portable_env,"cmake.exe").ok_or("CMake unavailable")?;
                        cmd.env("CMAKE",external_path(&cmake)).env("CMAKE_MAKE_PROGRAM",external_path(&ninja));
                    }
                    #[cfg(windows)]
                    if let Some(target)=native_target_name{
                        let root=native_drive.as_ref().map(|m|m.root.clone()).unwrap_or_else(||external_path(&cwd));
                        let absolute=root.join(target);
                        cmd.env("CARGO_TARGET_DIR",&absolute);
                        report("info",format!("Native Cargo target override: {}",absolute.display()),i+1);
                    }
                    // cc-rs может необратимо заменить локальные байты на U+FFFD ещё до Cargo.
                    // Запрашиваем ASCII-совместимые сообщения MSVC до запуска build scripts.
                    #[cfg(windows)]
                    cmd.env("VSLANG","1033");
                    cmd.env("CARGO_TERM_COLOR","never");

                    cmd.env("CARGO_BUILD_JOBS",&jobs).env("NUM_JOBS",&jobs).env("CMAKE_BUILD_PARALLEL_LEVEL",&jobs).env("CMAKE_BUILD_VERBOSE","1");
                    cmd.env_remove("CARGO_MAKEFLAGS").env_remove("MAKEFLAGS").env_remove("MFLAGS");
                    report("info",format!("Native build: Cargo / CMake jobs={jobs}"),i+1);
                }
                #[cfg(windows)]
                if step.env.contains_key("LIBCLANG_PATH"){if let Some(p)=&clang{cmd.env("LIBCLANG_PATH",p);}}
                #[cfg(windows)]
                let cache_port=if let Some(cache)=cache_for_step {
                    let cmake=if native{Some(external_path(&resolve_env_exe(&portable_env,"cmake.exe").ok_or("CMake unavailable")?))}else{None};
                    let compiler_root=native_drive.as_ref().map(|m|m.root.clone()).unwrap_or_else(||external_path(&cwd));
                    Some(cache.apply(&mut cmd,cmake.as_deref().map(|c|(c,compiler_root.as_path())))?)
                }else{None};
                #[cfg(windows)]
                let (mut child,job)={
                    let (used,limit)=process_tree::commit_bytes()?;
                    if process_tree::critical_commit(used,limit){return Err("Недостаточный резерв Commit перед запуском шага".into())}
                    process_tree::Job::spawn(&mut cmd)
                }
                    .map_err(|e|format!("Windows Job Object / {}: {e}",step.executable))?;
                #[cfg(not(windows))]
                let mut child=cmd.spawn().map_err(|e|format!("{}: {}",step.executable,e))?;
                let stderr=child.stderr.take().ok_or("Нет stderr")?;
                let stdout=child.stdout.take().ok_or("Нет stdout")?;
                let process_started=std::time::Instant::now();
                let activity=npm_ci.then(||Arc::new(Mutex::new(process_started)));
                let a=report.clone();let number=i+1;let err_activity=activity.clone();
                let err_thread=std::thread::spawn(move||log_lines(stderr,a,number,err_activity));
                let a=report.clone();let out_activity=activity.clone();
                let out_thread=std::thread::spawn(move||log_lines(stdout,a,number,out_activity));
                let mut next_heartbeat=std::time::Instant::now()+Duration::from_secs(12);
                let mut npm_quiet_warned=false;
                #[cfg(windows)]
                let mut next_memory=std::time::Instant::now();
                #[cfg(windows)]
                let mut peak_logged=0u64;
                let status=loop{
                    #[cfg(windows)]
                    if std::time::Instant::now()>=next_memory{
                        next_memory=std::time::Instant::now()+Duration::from_secs(1);
                        match process_tree::commit_bytes(){
                            Ok((used,limit))=>{
                                if let Ok(peak)=job.peak_commit(){
                                    if peak_logged==0 || peak.saturating_sub(peak_logged)>=256*1024*1024 {
                                        report("info",format!("Memory Guard: PID {}; шаг {}; Commit {:.2}/{:.2} GiB; пик дерева {:.2} GiB",child.id(),step.executable,used as f64/1073741824.0,limit as f64/1073741824.0,peak as f64/1073741824.0),i+1);
                                        peak_logged=peak.max(1);
                                    }
                                }
                                if process_tree::critical_commit(used,limit){
                                    report("error",format!("Memory Guard: Commit {:.2}/{:.2} GiB; остановка дерева сборки",used as f64/1073741824.0,limit as f64/1073741824.0),i+1);
                                    job.terminate()?;
                                    let _=child.wait();
                                    drop(job);
                                    let _=out_thread.join();let _=err_thread.join();
                                    return Err("Сборка остановлена: критический резерв Commit".into())
                                }
                            }
                            Err(e)=>report("info",format!("Memory Guard: {e}"),i+1)
                        }
                    }
                    if state.lock().map_err(|e|e.to_string())?.cancel{
                        #[cfg(windows)]
                        job.terminate()?;
                        #[cfg(not(windows))]
                        let _=child.kill();
                        let _=child.wait();
                        let _=out_thread.join();let _=err_thread.join();
                        return Err("Сборка остановлена".into())
                    }
                    match child.try_wait().map_err(|e|e.to_string())?{
                        Some(status)=>break status,
                        None=>{
                            let elapsed=process_started.elapsed();
                            let quiet=activity.as_ref().and_then(|a|a.lock().ok().map(|last|last.elapsed()));
                            if npm_ci {
                                let warn=npm_watchdog::quiet_warning(quiet);
                                if warn && !npm_quiet_warned {
                                    report("info","npm ci: более 5 минут без вывода. Это не доказывает зависание; установка продолжится до общего лимита или Stop.".into(),i+1);
                                }
                                npm_quiet_warned=warn;
                                if let Some(reason)=npm_watchdog::timeout_reason(elapsed){
                                    let detail=format!("npm ci: {reason}; {} с с запуска, {} с без вывода. Проверьте последние сообщения npm (реестр, install-скрипты, доступ к файлам). Кэш не очищается.",elapsed.as_secs(),quiet.map(|q|q.as_secs().to_string()).unwrap_or_else(||"неизвестно".into()));
                                    report("error",detail.clone(),i+1);
                                    #[cfg(windows)]
                                    {let _=job.terminate();drop(job);}
                                    let _=child.kill();let _=child.wait();
                                    let _=out_thread.join();let _=err_thread.join();
                                    return Err(detail)
                                }
                            }
                            if std::time::Instant::now()>=next_heartbeat {
                                let quiet_text=quiet.map(|q|format!("; без вывода {} сек",q.as_secs())).unwrap_or_default();
                                report("heartbeat",format!("Шаг {}/{}: {} выполняется {} сек{} (Stop доступен)",i+1,total,step.executable,elapsed.as_secs(),quiet_text),i+1);
                                next_heartbeat=std::time::Instant::now()+Duration::from_secs(12);
                            }
                            std::thread::sleep(Duration::from_millis(120));
                        }
                    }
                };
                #[cfg(windows)]
                if let (Some(cache),Some(port))=(cache_for_step,cache_port){
                    if let Some(stats)=cache.stats(port){for line in stats.lines(){report("info",format!("Compiler cache: {line}"),i+1);}}
                    else{report("info","Compiler cache: no live server (no measured compiler requests)".into(),i+1);}
                }
                #[cfg(windows)]
                drop(job);
                let _=out_thread.join();let _=err_thread.join();
                if let Some(path)=target.as_deref(){
                    let message=match (before,ninja_objects(path)){
                        (Some(old),Some(new)) if !new.is_empty()=>format!("Ninja · новых или обновлённых объектов: {} · записей после сборки: {}",object_delta(&old,&new),new.len()),
                        _=>"Ninja · нет полных данных .ninja_log для сравнения".to_string()
                    };
                    report("ninja",message,i+1);
                }
                if !status.success(){
                    if step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL"){
                        report("info","Native build failed; Cargo build-script diagnostics follow (cache preserved).".into(),i+1);
                        if let Some(target)=native_target_name{
                            if let Ok(dir)=safe_relative(&cwd,target){
                                if let Ok(entries)=native_build_entries(&dir){
                                    for entry in entries{
                                        let dirs=[entry];
                                        for dir in dirs{
                                            for name in ["output","stderr"]{
                                                let file=dir.join(name);
                                                if let Ok(data)=std::fs::read(&file){
                                                    report("log",format!("Diagnostic: {}",file.display()),i+1);
                                                    let decoded=decode_output(&data);
                                                    let lines:Vec<_>=decoded.lines().collect();
                                                    for line in lines.iter().skip(lines.len().saturating_sub(300)){report("log",(*line).to_owned(),i+1);}
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    #[cfg(windows)]
                    if native_retry==0 && step.env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL"){
                        if let Some(target)=native_target_name{
                            let dir=safe_relative(&cwd,target)?;
                            let dir=native_drive.as_ref().map(|mapping|mapping.root.join(target)).unwrap_or_else(||external_path(&dir));
                            let ninja=resolve_env_exe(&portable_env,"ninja.exe").ok_or("Ninja unavailable")?;
                            let mut repaired=false;
                            if let Ok(entries)=native_build_entries(&dir){
                                for entry in entries{
                                    let nested=entry.join("out/build/ggml/src/ggml-vulkan/vulkan-shaders-gen-prefix/src/vulkan-shaders-gen-build");
                                    let cache=nested.join("CMakeCache.txt");
                                    if !cache.is_file(){continue}
                                    let mut probe=Command::new(&ninja);
                                    probe.arg("--version").current_dir(external_path(&nested)).envs(portable_env.iter().map(|(k,v)|(k,v)));
                                    match probe.output(){
                                        Ok(o) if o.status.success()=>{},
                                        other=>{report("info",format!("Native Doctor: nested Ninja probe failed at {}: {:?}",nested.display(),other),i+1);continue}
                                    }
                                    let contents=std::fs::read_to_string(&cache).map_err(|e|e.to_string())?;
                                    let expected=external_path(&ninja).to_string_lossy().replace('\\',"/");
                                    let stale=contents.lines().find_map(|line|line.strip_prefix("CMAKE_MAKE_PROGRAM:FILEPATH=")).map(|v|!v.eq_ignore_ascii_case(&expected)).unwrap_or(false);
                                    if stale {
                                        let backup=nested.join(format!("CMakeCache.dbm-backup-{}.txt",std::process::id()));
                                        if backup.exists(){continue}
                                        std::fs::rename(&cache,&backup).map_err(|e|e.to_string())?;
                                        report("info",format!("Native Recovery: stale nested CMake cache preserved at {}",backup.display()),i+1);
                                        repaired=true;
                                    }
                                }
                            }
                            if repaired{native_retry+=1;report("info","Native Recovery: retry once after targeted cache repair".into(),i+1);continue}
                        }
                    }
                    return Err(format!("Шаг {} завершился с кодом {:?}",i+1,status.code()))
                }
                #[cfg(windows)]
                if native_target_name==Some(compiler_cache::NATIVE_TARGET) && cache_for_step.is_some(){
                    // Copy only a successfully linked worker to the unchanged profile output.
                    let from=safe_relative(&cwd,&format!("{}/release/drm-stdio-local-worker.exe",compiler_cache::NATIVE_TARGET))?;
                    let to=safe_relative(&cwd,".dbm-vk/release/drm-stdio-local-worker.exe")?;
                    std::fs::create_dir_all(to.parent().ok_or("Missing worker output parent")?).map_err(|e|e.to_string())?;
                    copy_if_changed(&from,&to).map_err(|e|e.to_string())?;
                    if file_sha256(&from)?!=file_sha256(&to)?{return Err("Compiler cache worker copy SHA mismatch".into())}
                    report("info","Compiler cache: linked worker copied and SHA-256 verified".into(),i+1);
                }
                break;
                }
            }
            "mkdir"=>std::fs::create_dir_all(safe_relative(&cwd,&step.to)?).map_err(|e|e.to_string())?,
            "copy"=>{
                let from=safe_relative(&root,&step.from)?;
                let to=safe_relative(&root,&step.to)?;
                if let Some(parent)=to.parent(){std::fs::create_dir_all(parent).map_err(|e|e.to_string())?}
                if !copy_if_changed(&from,&to).map_err(|e|e.to_string())?{report("info","Файл не изменился: повторное копирование не требуется".into(),i+1);}
            }
            _=>return Err(format!("Операция профиля не поддерживается: {}",step.operation))
        }
        let elapsed=step_started.elapsed();
        let operation=if step.operation=="process"{
            let command=step.args.iter().find(|arg|!arg.starts_with('+')).map(String::as_str).unwrap_or("");
            format!("{} {command}",step.executable)
        }else{step.operation.clone()};
        *costs.entry(format!("{} {operation}",step.component)).or_default()+=elapsed;
        report("timing",format!("Шаг {}/{}: {} мс",i+1,total,elapsed.as_millis()),i+1);
    }
    if let Some(graph)=graph.as_mut(){if !current_group.is_empty()&&!group_cached{graph.finish(&current_group,group_key)?;}}
    let step_total=costs.values().copied().sum::<Duration>();
    let overhead=build_started.elapsed().saturating_sub(step_total);
    let mut ranked=costs.into_iter().collect::<Vec<_>>();
    ranked.sort_by_key(|(_,time)|std::cmp::Reverse(*time));
    let breakdown=ranked.iter().map(|(name,time)|format!("{name} {} мс",time.as_millis())).collect::<Vec<_>>().join(" · ");
    report("info",format!("Время операций: {} · граф, проверки и журнал {} мс",if breakdown.is_empty(){"нет выполненных команд"}else{breakdown.as_str()},overhead.as_millis()),total);
    report("timing",format!("Все шаги профиля: {} мс",build_started.elapsed().as_millis()),total);
    let output_started=std::time::Instant::now();
    for (path,bytes) in verify_outputs(&root,&build.outputs)? {
        report("info",format!("Результат: {} · {} bytes",path.display(),bytes),total);
    }
    report("timing",format!("Performance: output verification {} ms",output_started.elapsed().as_millis()),total);
    report("timing",format!("Performance: complete profile {} ms",profile_started.elapsed().as_millis()),total);
    Ok(cached_only && group_cached)
}
#[tauri::command]
async fn start_build(app:tauri::AppHandle,state:tauri::State<'_,AppState>,dev:tauri::State<'_,dev_mode::DevState>,workspace:String,profile_id:String,launch:bool,expected_sha:String)->Result<(),String>{
    {
        let mut job=state.0.lock().map_err(|e|e.to_string())?;
        if dev_activation_pending(){return Err("Завершите переключение DEV перед новой сборкой".into())}
        if dev.active(){return Err("Stable-сборка недоступна пока активен изолированный DEV".into())}
        if job.running||job.updating||launched_app_running()?{return Err("Сборка, обновление или запущенное приложение уже выполняется".into())}
        job.running=true;job.cancel=false;
    }
    let current=state.0.clone();
    tauri::async_runtime::spawn(async move{
        let clone=current.clone();let handle=app.clone();
        let result=tauri::async_runtime::spawn_blocking(move||
            run_profile(handle,workspace,profile_id,clone,launch,expected_sha)).await;
        let message=match result{
            Ok(Ok(()))=>("done","Сборка завершена успешно".to_string()),
            Ok(Err(e))=>("error",e),
            Err(e)=>("error",e.to_string())
        };
        if let Ok(mut job)=current.lock(){job.running=false;job.cancel=false;}
        emit(&app,message.0,message.1,0);
    });
    Ok(())
}
#[tauri::command]
fn stop_build(state:tauri::State<'_,AppState>)->Result<(),String>{
    let mut job=state.0.lock().map_err(|e|e.to_string())?;
    if job.running{job.cancel=true;}
    Ok(())
}
#[tauri::command]
fn build_state(state:tauri::State<'_,AppState>)->Result<bool,String>{
    Ok(state.0.lock().map_err(|e|e.to_string())?.running)
}
#[tauri::command]
fn output_location(workspace:String,profile_id:String)->Result<String,String>{
    let project=inspect(workspace)?;
    let build=read_profile(&profile_id)?;
    if !build.matches_repository(&project.origin){return Err("Профиль предназначен для другого репозитория".into())}
    let expected_sha=build.resolve_source_sha(Path::new(&project.workspace))?;
    if !expected_sha.eq_ignore_ascii_case(&project.sha){return Err("Профиль не соответствует SHA проекта".into())}
    let output=build.outputs.iter().find(|o|o.kind=="desktop").ok_or("Не указан выходной EXE")?;
    let path=safe_relative(Path::new(&project.workspace),&output.path)?;
    Ok(path.parent().ok_or("Нет каталога результата")?.to_string_lossy().to_string())
}
#[tauri::command]
async fn open_output(path:String)->Result<(),String>{
    let p=PathBuf::from(&path).canonicalize().map_err(|e|e.to_string())?;
    if !p.is_dir(){return Err("Выберите существующую папку".into())}
    #[cfg(windows)] {Command::new("explorer.exe").arg(p).spawn().map_err(|e|e.to_string())?;}
    Ok(())
}
#[tauri::command]
fn window_action(window:tauri::Window,action:String,state:tauri::State<'_,AppState>,dev:tauri::State<'_,dev_mode::DevState>)->Result<(),String>{
    let result=match action.as_str(){
        "drag"=>window.start_dragging(),
        "minimize"=>window.hide(),
        "toggle_maximize"=>if window.is_maximized().map_err(|e|e.to_string())?{window.unmaximize()}else{window.maximize()},
        "close"=>{
            let job=state.0.lock().map_err(|e|e.to_string())?;
            if job.running||job.updating{return Err("Дождитесь завершения сборки или обновления".into())}
            if dev.busy(){return Err("Остановите DEV кнопкой возврата к Stable до завершения операции".into())}
            window.app_handle().exit(0);Ok(())
        },
        _=>return Err("Unknown window action".into())
    };result.map_err(|e|e.to_string())
}
#[tauri::command]
fn folder_exists(workspace:String)->bool{Path::new(&workspace).is_dir()}
fn verify_release_tag(exe:&Path,build:&BuildProfile)->Result<(),String>{
 if let Some(tag)=&build.release_tag{
  let status=Command::new(exe).args(["--verify-build-tag",tag]).current_dir(exe.parent().ok_or("Нет папки EXE")?).status().map_err(|e|e.to_string())?;
  if !status.success(){return Err(format!("Версия EXE не соответствует {tag}"))}
 }
 Ok(())
}
fn existing_output(workspace:String,profile_id:String)->Result<(PathBuf,BuildProfile),String>{
 let project=inspect(workspace)?;
 let bytes=std::fs::read(profile_file(&profile_id)?).map_err(|e|e.to_string())?;
 let hash=build_graph::digest(&bytes);
 let build:BuildProfile=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
 if !build.matches_repository(&project.origin){return Err("Профиль предназначен для другого репозитория".into())}
 let expected_sha=build.resolve_source_sha(Path::new(&project.workspace))?;
 if !expected_sha.eq_ignore_ascii_case(&project.sha){return Err("Профиль не соответствует SHA проекта".into())}
 verified_receipt(&project,&profile_id,&hash,&build)?;
 let output=build.outputs.iter().find(|o|o.kind=="desktop").ok_or("Нет desktop EXE")?;
 let exe=safe_relative(Path::new(&project.workspace),&output.path)?;
 Ok((exe,build))
}
#[derive(Serialize)]
struct OutputInfo{bytes:Option<u64>,mode:Option<String>}
#[tauri::command]
async fn output_info(workspace:String,profile_id:String)->Result<OutputInfo,String>{
 tauri::async_runtime::spawn_blocking(move||{
 let (exe,_build)=existing_output(workspace,profile_id)?;
 let bytes=std::fs::metadata(&exe).ok().filter(|m|m.is_file()).map(|m|m.len());
 let mode=Some(if load_settings()?.production_build{"Production".into()}else{"Fast".into()});
 Ok(OutputInfo{bytes,mode})
 }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn launch_existing(workspace:String,profile_id:String,expected_sha:String,state:tauri::State<'_,AppState>)->Result<(),String>{
 let shared=state.0.clone();
 tauri::async_runtime::spawn_blocking(move||{
  let guard=shared.lock().map_err(|e|e.to_string())?;
  if dev_activation_pending(){return Err("Завершите переключение DEV перед запуском приложения".into())}
  if guard.running||guard.updating{return Err("Сборка или обновление приложения выполняется".into())}
  let project=inspect(workspace.clone())?;
  if !expected_sha.eq_ignore_ascii_case(&project.sha){return Err("Ревизия изменилась после выбора запуска. Проверьте проект.".into())}
  let (exe,build)=existing_output(workspace.clone(),profile_id)?;
  if !build.resolve_source_sha(Path::new(&project.workspace))?.eq_ignore_ascii_case(&expected_sha){return Err("Профиль не соответствует выбранной ревизии".into())}
 verify_release_tag(&exe,&build)?;
 let current=inspect(workspace)?;
 if current.sha!=project.sha||current.origin!=project.origin||current.dirty!=project.dirty||current.workspace!=project.workspace{return Err("Рабочая копия изменилась во время проверки запуска".into())}
 if !exe.is_file()||!exe.extension().and_then(|v|v.to_str()).map(|v|v.eq_ignore_ascii_case("exe")).unwrap_or(false){return Err("EXE не найден".into())}
 launch_tracked_app(&exe)?;Ok(())
 }).await.map_err(|e|e.to_string())?
}
// The evidence sink is usable only inside a dedicated Windows CI fixture run.
// Production launches cannot write to this endpoint.
#[tauri::command]
fn ci_gui_evidence(evidence:String)->Result<(),String>{
    if std::env::var("CI").as_deref()!=Ok("true") || std::env::var_os("DBM_CI_GUI_WORKSPACE").is_none(){
        return Err("GUI evidence is restricted to CI".into())
    }
    let file=std::env::var_os("DBM_CI_GUI_EVIDENCE").ok_or("GUI evidence path missing")?;
    std::fs::write(PathBuf::from(file),evidence).map_err(|e|e.to_string())
}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
struct DoctorCheck {
    tool:String,
    status:String,
    #[serde(skip_serializing_if="Option::is_none")]
    version:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    path:Option<String>,
    detail:String,
}

#[derive(Debug,PartialEq,Eq)]
enum ProbeResult {
    Version(String),
    Missing,
    Failed(String),
    TimedOut,
}

fn probe_version(executable:&str,args:&[&str])->ProbeResult{
    probe_version_with_timeout(executable,args,Duration::from_secs(10))
}

fn probe_version_with_timeout(executable:&str,args:&[&str],timeout:Duration)->ProbeResult{
    // Do not pipe stdout while polling the process: a child or descendant can
    // retain the write handle after the direct child exits and block read_to_end.
    // Redirect output to a unique file, then read it only after the child exits.
    let output=std::env::temp_dir().join(format!(
        "drm-doctor-{}-{}.txt",std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default().as_nanos()
    ));
    let file=match std::fs::OpenOptions::new().write(true).create_new(true).open(&output){
        Ok(file)=>file,
        Err(error)=>return ProbeResult::Failed(format!("Не удалось создать временный файл версии: {error}")),
    };
    let mut command=Command::new(executable);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child=match command.args(args)
        .stdout(Stdio::from(file)).stderr(Stdio::null()).spawn(){
        Ok(child)=>child,
        Err(error)=>{
            let _=std::fs::remove_file(&output);
            return if error.kind()==std::io::ErrorKind::NotFound{ProbeResult::Missing}
                else{ProbeResult::Failed(format!("Не удалось запустить: {error}"))}
        }
    };
    let deadline=std::time::Instant::now()+timeout;
    let result=loop {
        match child.try_wait(){
            Ok(Some(status))=>{
                if !status.success(){break ProbeResult::Failed(format!("Код завершения: {status}"))}
                let version=std::fs::read(&output)
                    .map(|bytes|String::from_utf8_lossy(&bytes).into_owned())
                    .map_err(|error|format!("Не удалось прочитать версию: {error}"));
                break match version {
                    Ok(version)=>{
                        let line=version.lines().next().unwrap_or("").trim().to_string();
                        if line.is_empty(){ProbeResult::Failed("Команда не вернула версию".into())}
                        else{ProbeResult::Version(line)}
                    }
                    Err(error)=>ProbeResult::Failed(error),
                }
            }
            Ok(None) if std::time::Instant::now()<deadline=>
                wait_process_slice(&child,25),
            Ok(None)=>{
                let _=child.kill();
                let _=child.wait();
                break ProbeResult::TimedOut
            }
            Err(error)=>{
                let _=child.kill();
                let _=child.wait();
                break ProbeResult::Failed(format!("Не удалось дождаться команды: {error}"))
            }
        }
    };
    let _=std::fs::remove_file(&output);
    result
}

fn doctor_probe(tool:&str,executable:&str,args:&[&str])->DoctorCheck{
    doctor_probe_result(tool,executable,probe_version(executable,args))
}

fn doctor_probe_result(tool:&str,executable:&str,result:ProbeResult)->DoctorCheck{
    match result{
        ProbeResult::Version(version)=>DoctorCheck{tool:tool.into(),status:"OK".into(),version:Some(version),path:None,detail:String::new()},
        ProbeResult::Missing=>DoctorCheck{tool:tool.into(),status:"MISSING".into(),version:None,path:None,detail:format!("{executable}: команда не найдена")},
        ProbeResult::Failed(reason)=>DoctorCheck{tool:tool.into(),status:"ERROR".into(),version:None,path:None,detail:format!("{executable}: {reason}")},
        ProbeResult::TimedOut=>DoctorCheck{tool:tool.into(),status:"TIMEOUT".into(),version:None,path:None,detail:format!("{executable}: время ожидания версии превысило 10 с")},
    }
}

#[cfg(windows)]
fn doctor_msvc()->DoctorCheck{
    let found=(||->Option<(String,PathBuf)>{
        let pf=std::env::var_os("ProgramFiles(x86)")?;
        let vswhere=PathBuf::from(pf).join("Microsoft Visual Studio").join("Installer").join("vswhere.exe");
        if !vswhere.is_file(){return None}
        let out=Command::new(&vswhere).args(["-latest","-prerelease","-products","*","-requires","Microsoft.VisualStudio.Component.VC.Tools.x86.x64","-property","installationPath"]).output().ok()?;
        if !out.status.success(){return None}
        let root=String::from_utf8_lossy(&out.stdout).trim().to_string();
        if root.is_empty(){return None}
        let msvc=PathBuf::from(&root).join("VC").join("Tools").join("MSVC");
        let version=std::fs::read_dir(&msvc).ok()?.flatten().map(|e|e.file_name().to_string_lossy().into_owned()).max()?;
        let cl=msvc.join(&version).join("bin").join("Hostx64").join("x64").join("cl.exe");
        if !cl.is_file(){return None}
        Some((version,cl))
    })();
    match found{
        Some((version,cl))=>DoctorCheck{tool:"msvc".into(),status:"OK".into(),version:Some(version),path:Some(cl.to_string_lossy().into_owned()),detail:String::new()},
        None=>DoctorCheck{tool:"msvc".into(),status:"MISSING".into(),version:None,path:None,detail:"MSVC cl.exe не найден через vswhere".into()}
    }
}

#[cfg(windows)]
fn doctor_windows_sdk()->DoctorCheck{
    let root=std::env::var_os("WindowsSdkDir").map(PathBuf::from)
        .or_else(||std::env::var_os("ProgramFiles(x86)").map(|p|PathBuf::from(p).join("Windows Kits").join("10")));
    let version=std::env::var("WindowsSDKVersion").ok();
    match root{
        Some(r) if r.join("Include").is_dir()=>DoctorCheck{tool:"windows-sdk".into(),status:"OK".into(),version,path:Some(r.to_string_lossy().into_owned()),detail:String::new()},
        _=>DoctorCheck{tool:"windows-sdk".into(),status:"MISSING".into(),version:None,path:None,detail:"Windows SDK Include не найден".into()}
    }
}

#[cfg(windows)]
fn doctor_webview2()->DoctorCheck{
    let version=Command::new("reg.exe").args(["query",r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}","/v","pv"]).output().ok()
        .filter(|o|o.status.success())
        .and_then(|o|String::from_utf8_lossy(&o.stdout).lines().find(|l|l.contains("pv")).and_then(|l|l.split_whitespace().last().map(|v|v.to_string())))
        .filter(|v|!v.is_empty());
    match version{
        Some(v)=>DoctorCheck{tool:"webview2".into(),status:"OK".into(),version:Some(v),path:None,detail:String::new()},
        None=>DoctorCheck{tool:"webview2".into(),status:"MISSING".into(),version:None,path:None,detail:"WebView2 Runtime не найден в реестре".into()}
    }
}

#[cfg(windows)]
fn doctor_libclang()->DoctorCheck{
    match discover_clang(""){
        Some(p)=>DoctorCheck{tool:"libclang".into(),status:"OK".into(),version:None,path:Some(p.to_string_lossy().into_owned()),detail:String::new()},
        None=>DoctorCheck{tool:"libclang".into(),status:"MISSING".into(),version:None,path:None,detail:"libclang.dll не найден".into()}
    }
}

#[cfg(windows)]
fn doctor_vulkan()->DoctorCheck{
    match discover_vulkan_sdk(){
        Some(p)=>DoctorCheck{tool:"vulkan-sdk".into(),status:"OK".into(),version:None,path:Some(p.to_string_lossy().into_owned()),detail:String::new()},
        None=>DoctorCheck{tool:"vulkan-sdk".into(),status:"MISSING".into(),version:None,path:None,detail:"Vulkan SDK не найден (Include/vulkan/vulkan.h, Lib/vulkan-1.lib, Bin/glslc.exe)".into()}
    }
}

fn run_doctor()->Vec<DoctorCheck>{
    let mut checks=vec![
        doctor_probe("git","git",&["--version"]),
        doctor_probe("rustc","rustc",&["--version"]),
        doctor_probe("cargo","cargo",&["--version"]),
        doctor_probe("node","node",&["--version"]),
        doctor_probe("npm","npm.cmd",&["--version"]),
        doctor_probe("python","python",&["--version"]),
        doctor_probe("cmake","cmake",&["--version"]),
        doctor_probe("ninja","ninja",&["--version"]),
        doctor_probe("nsis","makensis",&["-VERSION"]),
    ];
    #[cfg(windows)]
    {
        checks.push(doctor_msvc());
        checks.push(doctor_windows_sdk());
        checks.push(doctor_webview2());
        checks.push(doctor_libclang());
        checks.push(doctor_vulkan());
    }
    checks
}

fn manifest_history_summary(record:&serde_json::Value,workspace:Option<&str>)->Option<serde_json::Value>{
    if record["schemaVersion"].as_u64()!=Some(1){return None}
    let id=record["runId"].as_str()?;
    let status=record["status"].as_str()?;
    if !matches!(status,"PASS"|"FAIL"|"CANCELLED"){return None}
    let source=record["source"]["workspace"].as_str()?;
    if workspace.is_some_and(|expected|expected!=source){return None}
    let sha=record["source"]["sha"].as_str()?;
    let profile=record["profile"]["id"].as_str()?;
    let steps=record["steps"].as_array()?;
    // Report measured step durations only; this is not end-to-end startup time.
    // Stable tie-break by step index keeps diagnostics deterministic.
    let slowest=steps.iter().enumerate()
        .filter_map(|(index,step)|{
            let duration=step["durationMs"].as_u64()?;
            if !matches!(step["status"].as_str(),Some("PASS")|Some("FAIL")|Some("CANCELLED")){return None}
            Some((index+1,duration))
        }).max_by_key(|(index,duration)|(*duration,std::cmp::Reverse(*index)));
    let measured_steps=steps.iter().filter(|step|step["durationMs"].is_u64()).count();
    let measured_ms=steps.iter().filter_map(|step|step["durationMs"].as_u64()).fold(0u64,u64::saturating_add);
    Some(serde_json::json!({
        "runId":id,"status":status,"sourceSha":sha,"profileId":profile,
        "measuredSteps":measured_steps,"stepDurationSumMs":measured_ms,
        "slowestStep":slowest.map(|(number,duration)|serde_json::json!({"number":number,"durationMs":duration})),
        "cacheHits":steps.iter().filter(|step|step["status"]=="CACHED").count(),
        "skippedSteps":steps.iter().filter(|step|step["status"]=="SKIPPED").count(),
        "failedSteps":steps.iter().filter(|step|step["status"]=="FAIL"||step["status"]=="CANCELLED").count(),
        "totalSteps":steps.len()
    }))
}
fn cache_decision_summary(log:&[u8])->Vec<serde_json::Value>{
    // Inspect only the bounded local log belonging to the selected run.
    String::from_utf8_lossy(log).lines()
        .filter_map(|line|{
            let (_,value)=line.split_once("Cache decision: ")?;
            let (component,reason)=value.split_once(": ")?;
            if component.is_empty() || reason.is_empty(){return None}
            let component=component.chars().take(80).collect::<String>();
            let reason=reason.chars().take(180).collect::<String>();
            Some(serde_json::json!({"component":component,"reason":reason}))
        })
        .take(20).collect()
}

fn read_recent_builds(workspace:Option<String>,limit:Option<usize>)->Result<Vec<serde_json::Value>,String>{
    let dir=config_file("logs")?;
    if !dir.is_dir(){return Ok(Vec::new())}
    let mut files=std::fs::read_dir(dir).map_err(|error|error.to_string())?
        .filter_map(Result::ok).map(|entry|entry.path())
        .filter(|path|path.file_name().and_then(|value|value.to_str())
            .is_some_and(|name|name.starts_with("build-")&&name.ends_with(".manifest.json")))
        .collect::<Vec<_>>();
    files.sort();files.reverse();
    let mut result=Vec::new();
    for file in files{
        if result.len()>=limit.unwrap_or(5).clamp(1,10){break}
        if std::fs::metadata(&file).map(|value|value.len()>1024*1024).unwrap_or(true){continue}
        let Some(record)=std::fs::read(&file).ok().and_then(|bytes|serde_json::from_slice::<serde_json::Value>(&bytes).ok()) else {continue};
        if let Some(mut summary)=manifest_history_summary(&record,workspace.as_deref()){
            // Derive the paired log name from the selected local manifest, never
            // trust an arbitrary absolute path embedded in the JSON record.
            if let Some(name)=file.file_name().and_then(|value|value.to_str()){
                if let Some(prefix)=name.strip_suffix(".manifest.json"){
                    let log=file.with_file_name(format!("{prefix}.log"));
                    if std::fs::metadata(&log).map(|meta|meta.is_file()&&meta.len()<=8*1024*1024).unwrap_or(false){
                        if let Ok(bytes)=std::fs::read(&log){
                            summary["cacheDecisions"]=serde_json::json!(cache_decision_summary(&bytes));
                        }
                    }
                }
            }
            result.push(summary);
        }
    }
    Ok(result)
}
#[tauri::command]
async fn recent_builds(workspace:Option<String>,limit:Option<usize>)->Result<Vec<serde_json::Value>,String>{
    // Large log directories are read only on the blocking pool, never on the UI executor.
    tauri::async_runtime::spawn_blocking(move||read_recent_builds(workspace,limit))
        .await.map_err(|error|error.to_string())?
}
#[cfg(test)]
#[test]
fn cache_decisions_ignore_unrelated_events_and_limit_entries(){
    let log=b"[info] [step 1] Cache decision: frontend: output digest changed: app.exe\n[error] fail\n[info] [step 2] Cache decision: worker: verified inputs and outputs\n";
    let reasons=cache_decision_summary(log);
    assert_eq!(reasons.len(),2);
    assert_eq!(reasons[0]["component"],"frontend");
    assert_eq!(reasons[0]["reason"],"output digest changed: app.exe");
    assert_eq!(reasons[1]["reason"],"verified inputs and outputs");
}

#[cfg(test)]
#[test]
fn build_history_summary_is_read_only_and_counts_cache(){
    let record=serde_json::json!({"schemaVersion":1,"runId":"100-42","status":"PASS",
        "source":{"workspace":"C:/repo","sha":"abc"},"profile":{"id":"fixture"},
        "steps":[{"status":"CACHED"},{"status":"PASS"},{"status":"SKIPPED"}]});
    let summary=manifest_history_summary(&record,Some("C:/repo")).unwrap();
    assert_eq!(summary["cacheHits"],1);
    assert_eq!(summary["skippedSteps"],1);
    assert_eq!(summary["totalSteps"],3);
    assert_eq!(summary["stepDurationSumMs"],0);
    assert!(summary["slowestStep"].is_null());
    assert!(manifest_history_summary(&record,Some("C:/other")).is_none());
    let with_timing=serde_json::json!({"schemaVersion":1,"runId":"101-42","status":"PASS",
        "source":{"workspace":"C:/repo","sha":"abc"},"profile":{"id":"fixture"},
        "steps":[{"status":"PASS","durationMs":42},{"status":"PASS","durationMs":42},
                 {"status":"CACHED","durationMs":0},{"status":"PASS","durationMs":12}]});
    let measured=manifest_history_summary(&with_timing,Some("C:/repo")).unwrap();
    assert_eq!(measured["slowestStep"]["number"],1);
    assert_eq!(measured["slowestStep"]["durationMs"],42);
    assert_eq!(measured["measuredSteps"],4);
    assert_eq!(measured["stepDurationSumMs"],96);
}

#[tauri::command]
async fn doctor()->Result<Vec<DoctorCheck>,String>{
    // Tool discovery may involve slow installed SDKs: never block the UI thread.
    tauri::async_runtime::spawn_blocking(run_doctor).await.map_err(|error|error.to_string())
}

#[cfg(windows)]
mod instance {
    use std::{fs::{File,OpenOptions},io,os::windows::fs::OpenOptionsExt,path::Path};
    // Keep the lock file on disk: deleting it would race a new owner.
    pub fn acquire(root:&Path)->io::Result<Option<File>> {
        match OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .share_mode(0).open(root.join(".builder-instance.lock")) {
            Ok(file)=>Ok(Some(file)),
            Err(e) if e.raw_os_error()==Some(32)=>Ok(None),
            Err(e)=>Err(e),
        }
    }
    #[test]
    fn exclusive_per_install_and_released_on_exit(){
        let root=std::env::temp_dir().join(format!("dbm-instance-{}",std::process::id()));
        let other=root.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let owner=acquire(&root).unwrap().unwrap();
        assert!(acquire(&root).unwrap().is_none());
        assert!(acquire(&other).unwrap().is_some());
        drop(owner);
        assert!(acquire(&root).unwrap().is_some());
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn main(){
    #[cfg(windows)]
    let (_instance_owner,activation)={
        let root=std::env::current_exe().and_then(|p|p.canonicalize())
            .expect("Cannot resolve Builder installation");
        let root=root.parent().expect("Missing installation directory");
        let activation=root.join(".builder-activate");
        match instance::acquire(root){
            Ok(Some(owner))=> (owner,activation),
            Ok(None)=>{
                let _=std::fs::write(&activation,b"activate");
                return;
            }
            Err(error)=>{
                eprintln!("Cannot acquire Builder instance lock: {error}");
                std::process::exit(4);
            }
        }
    };
    if let app_update::BootGuard::Exit(code)=app_update::boot_guard(){
        std::process::exit(code);
    }
    tauri::Builder::default().manage(AppState(Arc::new(Mutex::new(JobState::default()))))
        .manage(dev_mode::DevState::default())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window,event| {
            if let tauri::WindowEvent::CloseRequested { api, .. }=event {
                let state=window.state::<AppState>();
                if state.0.lock().map(|job|job.running||job.updating).unwrap_or(true){api.prevent_close();}
                if window.state::<dev_mode::DevState>().busy(){api.prevent_close();}
            }
        })
        .setup(move |app| {
            #[cfg(windows)]
            if let Some(window)=app.get_webview_window("main") {
                let activation=activation.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(Duration::from_millis(250));
                    if std::fs::remove_file(&activation).is_ok(){
                        let _=window.show();let _=window.unminimize();let _=window.set_focus();
                    }
                });
            }
            let mut tray = tauri::tray::TrayIconBuilder::new().tooltip("drmBuildManager").on_tray_icon_event(|tray,event| {
                if let tauri::tray::TrayIconEvent::Click { button: tauri::tray::MouseButton::Left, button_state: tauri::tray::MouseButtonState::Up, .. } = event {
                    if let Some(window)=tray.app_handle().get_webview_window("main"){let _=window.show();let _=window.unminimize();let _=window.set_focus();}
                }
            });
            if let Some(icon)=app.default_window_icon(){tray=tray.icon(icon.clone());}
            tray.build(app)?;

            #[cfg(windows)]
            if let Some(output)=std::env::var_os("DBM_CI_CAPTURE") {
                if std::env::var("CI").as_deref()==Ok("true") {
                    let window=app.get_webview_window("main").ok_or("Missing main webview")?;
                    let output=PathBuf::from(output);
                    std::thread::spawn(move || {
                        if let Some(evidence)=std::env::var_os("DBM_CI_GUI_EVIDENCE"){
                            let start=std::time::Instant::now();
                            while !Path::new(&evidence).is_file() && start.elapsed()<Duration::from_secs(3600){
                                std::thread::sleep(Duration::from_millis(200));
                            }
                            if !Path::new(&evidence).is_file(){
                                let _=std::fs::write(output.with_extension("error.txt"),"GUI acceptance evidence timed out");
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(1200));
                        }else{
                            std::thread::sleep(Duration::from_secs(8));
                        }
                        let _=window.with_webview(move |webview| {
                            // Use the existing WebView2 controller, not a remote debugging port.
                            unsafe {
                                let result=(|| -> Result<(),Box<dyn std::error::Error>> {
                                    let core=webview.controller().CoreWebView2()?;
                                    let stream=windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal(windows::Win32::Foundation::HGLOBAL::default(),true)?;
                                    let target=output.clone();
                                    let saved=stream.clone();
                                    let handler=webview2_com::CapturePreviewCompletedHandler::create(Box::new(move |status| {
                                        status?;
                                        use windows::Win32::System::Com::STREAM_SEEK_SET;
                                        saved.Seek(0,STREAM_SEEK_SET,None)?;
                                        let mut bytes=Vec::new();
                                        loop {
                                            let mut buf=[0u8;65536]; let mut read=0u32;
                                            saved.Read(buf.as_mut_ptr().cast(),buf.len() as u32,Some(&mut read)).ok()?;
                                            bytes.extend_from_slice(&buf[..read as usize]);
                                            if read==0 {break}
                                        }
                                        std::fs::write(&target,bytes).map_err(|_|windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))?;
                                        Ok(())
                                    }));
                                    core.CapturePreview(webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,&stream,&handler)?;
                                    Ok(())
                                })();
                                if let Err(e)=result {let _=std::fs::write(output.with_extension("error.txt"),e.to_string());}
                            }
                        });
                    });
                }
            }
            #[cfg(windows)]
            if std::env::var("CI").as_deref()==Ok("true"){
                if let Some(workspace)=std::env::var_os("DBM_CI_GUI_WORKSPACE"){
                    if let Some(window)=app.get_webview_window("main"){
                        let workspace=workspace.to_string_lossy().to_string();
                        std::thread::spawn(move||{
                            std::thread::sleep(Duration::from_secs(5));
                            let script=format!("{}{}{}{}{}window.__DBM_CI_AUTORUN?.({{workspace:{},requestedProfile:{}}});",
                                if std::env::var("DBM_CI_WARM_PAIR").as_deref()==Ok("1"){"window.__DBM_CI_WARM_PAIR=true;"}else{""},
                                if std::env::var("DBM_CI_VERSION_CASE").as_deref()==Ok("true"){"window.__DBM_CI_VERSION_CASE=true;"}else{""},
                                if std::env::var("DBM_CI_RESTART_CHECK").as_deref()==Ok("true"){"window.__DBM_CI_RESTART_CHECK=true;"}else{""},
                                if std::env::var("DBM_CI_MATCHING_STAGED_CASE").as_deref()==Ok("true"){"window.__DBM_CI_MATCHING_STAGED_CASE=true;"}else{""},
                                if std::env::var("DBM_CI_PROFILE_READY_CASE").as_deref()==Ok("restart"){"window.__DBM_CI_PROFILE_READY_CASE='restart';"}else if std::env::var("DBM_CI_PROFILE_READY_CASE").as_deref()==Ok("initial"){"window.__DBM_CI_PROFILE_READY_CASE='initial';"}else{""},
                                serde_json::to_string(&workspace).unwrap_or_else(|_|"null".to_string()),
                                serde_json::to_string(&std::env::var("DBM_CI_GUI_PROFILE").unwrap_or_default()).unwrap_or_else(|_|"null".to_string()));
                            if let Err(error)=window.eval(&script){
                                if let Some(path)=std::env::var_os("DBM_CI_GUI_EVIDENCE"){
                                    let _=std::fs::write(path,format!("{{\"pass\":false,\"error\":{}}}",
                                        serde_json::to_string(&error.to_string()).unwrap_or_default()));
                                }
                            }
                        });
                    }
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![sync_release_profile,resolve_project_revision,git_revisions,revision_details,latest_remote_revision,check_staged_update,update_project,launched_app_running,window_probe::launched_window_visible,stop_launched_app,app_build_timestamp,runtime_info,inspect_project,list_projects,save_project,remove_project,cleanup_service_projects,load_settings,save_settings,choose_workspace,choose_output,start_build,stop_build,build_state,output_location,open_output,window_action,folder_exists,output_info,launch_existing,list_build_profiles,ci_gui_evidence,doctor,recent_builds,app_version,builder_self_diagnostics,builder_public_provenance,app_update::check_app_update,app_update::install_app_update,app_update::update_boot_ready,dev_mode::dev_start,dev_mode::dev_restore,dev_mode::dev_checkpoint,dev_mode::dev_history,dev_mode::dev_ui_metric,dev_mode::dev_export,dev_mode::dev_status,dev_mode::dev_saved_sessions,dev_mode::dev_stop,dev_mode::dev_frontend_asset,dev_mode::dev_frontend_bundle,dev_mode::dev_frontend_javascript])
        .run(tauri::generate_context!()).expect("desktop runtime failed");
}
#[cfg(all(test,windows))]
mod failure_injection_tests {
    use super::*;

    struct Fixture { base: PathBuf, root: PathBuf, config: PathBuf, sha: String }

    fn fixture(name: &str) -> Fixture {
        let base = std::env::temp_dir().join(format!("dbm-fi-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo");
        let config = base.join("config");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        git(&root, &["init", "-b", "main", "."]).unwrap();
        git(&root, &["config", "user.email", "builder-tests@localhost"]).unwrap();
        git(&root, &["config", "user.name", "Builder Tests"]).unwrap();
        std::fs::write(root.join("fixture.txt"), "fixture").unwrap();
        git(&root, &["add", "fixture.txt"]).unwrap();
        git(&root, &["commit", "-m", "fixture"]).unwrap();
        let sha = git(&root, &["rev-parse", "HEAD"]).unwrap();
        Fixture { base, root: root.canonicalize().unwrap(), config: config.canonicalize().unwrap(), sha }
    }

    fn write_profile(f: &Fixture, id: &str, steps: serde_json::Value, outputs: serde_json::Value) {
        let dir = f.config.join("profiles").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let profile = serde_json::json!({ "sourceSha": f.sha.clone(), "steps": steps, "outputs": outputs });
        std::fs::write(dir.join("profile.json"), serde_json::to_vec_pretty(&profile).unwrap()).unwrap();
    }

    fn notify_sink() -> Arc<dyn Fn(&str, String, usize) + Send + Sync> {
        Arc::new(|_, _, _| {})
    }

    fn run(f: &Fixture, id: &str) -> (Result<(), String>, PathBuf) {
        std::env::set_var("DBM_CONFIG_DIR", &f.config);
        let state = Arc::new(Mutex::new(JobState { running: true, cancel: false, updating: false }));
        let result = run_profile_with_notify(notify_sink(), f.root.to_string_lossy().into_owned(), id.to_string(), state, false, &f.sha);
        std::env::remove_var("DBM_CONFIG_DIR");
        (result, f.config.join("logs"))
    }

    fn journal_contains(logs: &Path, needle: &str) -> bool {
        if let Ok(entries) = std::fs::read_dir(logs) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().map(|e| e == "log").unwrap_or(false) {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        if text.contains(needle) { return true; }
                    }
                }
            }
        }
        false
    }

    fn manifest(logs: &Path) -> serde_json::Value {
        let file = std::fs::read_dir(logs).unwrap().flatten().map(|e| e.path())
            .find(|p| p.file_name().map(|n| n.to_string_lossy().contains(".manifest.")).unwrap_or(false))
            .expect("manifest file must exist");
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    fn log_text(logs: &Path) -> String {
        let file = std::fs::read_dir(logs).unwrap().flatten().map(|e| e.path())
            .find(|p| p.extension().map(|e| e == "log").unwrap_or(false))
            .expect("journal file must exist");
        std::fs::read_to_string(file).unwrap()
    }

    fn cleanup(f: &Fixture) {
        let _ = std::fs::remove_dir_all(&f.base);
    }

    #[test]
    fn fi_build_inspection_matches_git_for_dirty_and_detached(){
        let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let f=fixture("build-inspect");
        let pinned:BuildProfile=serde_json::from_slice(include_bytes!("../../profiles/drmllmstudio-stable-038/profile.json")).unwrap();
        let workspace=f.root.to_string_lossy().to_string();
        assert!(inspect_build(workspace.clone(),Some(&pinned)).is_err());
        git(&f.root,&["tag","v0.1.38","HEAD"]).unwrap();
        let error=inspect_build(workspace,Some(&pinned)).err().expect("wrong tag must fail");
        assert!(error.contains("не совпадает"),"{error}");
        let check=||{
            let path=f.root.to_string_lossy().to_string();
            let ui=inspect(path.clone()).unwrap();
            let build=inspect_build(path,None).unwrap();
            assert_eq!((build.sha,build.branch,build.origin,build.dirty,build.changed_paths.len()),
                       (ui.sha,ui.branch,ui.origin,ui.dirty,ui.changed_paths.len()));
        };
        check();
        git(&f.root,&["checkout","--detach","HEAD"]).unwrap();
        std::fs::write(f.root.join("unexpected.txt"),"untracked").unwrap();
        check();
        git(&f.root,&["add","unexpected.txt"]).unwrap();
        check();
        cleanup(&f);
    }

    #[test]
    fn fi_parallel_artifacts_keep_order_and_recheck_bytes(){
        let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let f=fixture("parallel-hash");
        let files:Vec<_>=[3u64,100,6,9,1,55,17,29].into_iter().map(|n|{
            let path=f.root.join(format!("asset-{n}"));
            std::fs::write(&path,vec![42u8;n as usize]).unwrap();
            (path,n)
        }).collect();
        let first=collect_artifacts(files.clone()).unwrap();
        for (row,(path,_)) in first.iter().zip(&files){
            assert_eq!(row["sha256"],file_sha256(path).unwrap());
        }
        std::fs::write(&files[4].0,[43u8]).unwrap();
        let next=collect_artifacts(files.clone()).unwrap();
        assert_eq!(next.len(),files.len());
        assert_ne!(first[4],next[4]);
        std::fs::remove_file(&files[1].0).unwrap();
        assert!(collect_artifacts(files).is_err());
        cleanup(&f);
    }

    #[test]
    fn fi_local_first_builds_pinned_fixture_with_git_transport_disabled() {
        let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let mut f=fixture("local-first-offline");
        // Production-like origin identity, but Git itself refuses HTTPS transport.
        git(&f.root,&["remote","add","origin","https://github.com/dreamkinRU/drmLLMstudio.git"]).unwrap();
        git(&f.root,&["config","--local","protocol.https.allow","never"]).unwrap();
        std::fs::write(f.root.join("main.rs"),"fn main(){println!(\"offline fixture\");}").unwrap();
        std::fs::write(f.root.join(".gitignore"),"fixture.exe\nfixture.pdb\n").unwrap();
        git(&f.root,&["add","main.rs",".gitignore"]).unwrap();
        git(&f.root,&["commit","-m","offline fixture"]).unwrap();
        f.sha=git(&f.root,&["rev-parse","HEAD"]).unwrap();
        assert!(git(&f.root,&["fetch","origin"]).is_err(),"Git transport must be disabled");
        let id="offline";
        write_profile(&f,id,serde_json::json!([
            {"operation":"process","cwd":".","executable":"rustc","args":["main.rs","-o","fixture.exe"]}
        ]),serde_json::json!([{"kind":"desktop","path":"fixture.exe"}]));
        let (result,logs)=run(&f,id);
        assert!(result.is_ok(),"offline pinned source must build: {result:?}");
        assert_eq!(manifest(&logs)["status"],"PASS");
        assert!(journal_contains(&logs,"Local First:"));
        assert!(f.root.join("fixture.exe").is_file());
        let before=file_sha256(&f.root.join("fixture.exe")).unwrap();
        // Use the real Studio repository policy for rejection checks. The minimal
        // compile fixture intentionally has no toolchain provisioning requirement.
        let p=f.config.join("profiles").join(id).join("profile.json");
        let mut doc:serde_json::Value=serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        doc["repository"]=serde_json::json!("dreamkinru/drmllmstudio");
        std::fs::write(&p,serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        // Reject stale selection and dirty checkout before touching accepted output.
        std::env::set_var("DBM_CONFIG_DIR",&f.config);
        let state=Arc::new(Mutex::new(JobState{running:true,cancel:false,updating:false}));
        let stale=run_profile_with_notify(notify_sink(),f.root.to_string_lossy().into_owned(),id.into(),state.clone(),false,&"0".repeat(40)).unwrap_err();
        assert!(stale.contains("SHA изменился"),"{stale}");
        std::fs::write(f.root.join("main.rs"),"fn main(){panic!(\"dirty\");}").unwrap();
        let dirty=run_profile_with_notify(notify_sink(),f.root.to_string_lossy().into_owned(),id.into(),state,false,&f.sha).unwrap_err();
        assert!(dirty.contains("локальные изменения"),"{dirty}");
        assert_eq!(file_sha256(&f.root.join("fixture.exe")).unwrap(),before);
        std::env::remove_var("DBM_CONFIG_DIR");
        cleanup(&f);
    }

    #[test]
    fn fi_control_pass_writes_pass_manifest() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("control");
        std::fs::write(f.root.join("main.rs"), "fn main(){println!(\"fixture\");}").unwrap();
        write_profile(&f, "fi-control", serde_json::json!([
            { "operation": "process", "cwd": ".", "executable": "rustc", "args": ["main.rs", "-o", "fixture.exe"] }
        ]), serde_json::json!([{ "kind": "desktop", "path": "fixture.exe" }]));
        let (result, logs) = run(&f, "fi-control");
        assert!(result.is_ok(), "control run must pass: {:?}", result);
        let m = manifest(&logs);
        assert_eq!(m["status"], "PASS");
        assert_eq!(m["steps"][0]["status"], "PASS");
        assert_eq!(m["steps"][0]["exitCode"].as_i64(), Some(0));
        assert_eq!(m["artifacts"].as_array().map(|a| a.len()), Some(1));
        assert!(log_text(&logs).contains("Build finished successfully"));
        cleanup(&f);
    }

    #[test]
    fn fi_existing_unproven_exe_cannot_satisfy_successful_no_output_step() {
        let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let f=fixture("stale-output");
        std::fs::write(f.root.join("stale.exe"),b"old executable").unwrap();
        write_profile(&f,"stale",serde_json::json!([
            {"operation":"process","cwd":".","executable":"python","args":["-c","print('no output')"]}
        ]),serde_json::json!([{"kind":"desktop","path":"stale.exe"}]));
        let (result,logs)=run(&f,"stale");
        assert!(result.is_err());
        assert_eq!(manifest(&logs)["status"],"FAIL");
        assert!(!f.root.join("stale.exe").exists());
        assert!(f.config.join("cache/backups").is_dir());
        cleanup(&f);
    }

    #[test]
    fn fi_launch_receipt_rejects_modified_artifact() {
        let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let f=fixture("receipt");
        std::fs::write(f.root.join("main.rs"),"fn main(){}").unwrap();
        write_profile(&f,"receipt",serde_json::json!([
            {"operation":"process","cwd":".","executable":"rustc","args":["main.rs","-o","fixture.exe"]}
        ]),serde_json::json!([{"kind":"desktop","path":"fixture.exe"}]));
        let (result,_)=run(&f,"receipt");
        assert!(result.is_ok(),"{result:?}");
        std::env::set_var("DBM_CONFIG_DIR",&f.config);
        let workspace=f.root.to_string_lossy().into_owned();
        assert!(existing_output(workspace.clone(),"receipt".into()).is_ok());
        std::fs::write(f.root.join("main.rs"),"fn main(){println!(\"new\");}").unwrap();
        assert!(existing_output(workspace.clone(),"receipt".into()).is_err());
        std::fs::write(f.root.join("main.rs"),"fn main(){}").unwrap();
        assert!(existing_output(workspace.clone(),"receipt".into()).is_ok());
        std::fs::write(f.root.join("fixture.exe"),b"changed").unwrap();
        assert!(existing_output(workspace,"receipt".into()).is_err());
        std::env::remove_var("DBM_CONFIG_DIR");
        cleanup(&f);
    }

    #[test]
    fn fi_compiler_error_fails_with_manifest_and_journal() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("compiler");
        std::fs::write(f.root.join("broken.rs"), "fn main(){ let x = ; }").unwrap();
        write_profile(&f, "fi-compiler", serde_json::json!([
            { "operation": "process", "cwd": ".", "executable": "rustc", "args": ["broken.rs", "-o", "broken.exe"] }
        ]), serde_json::json!([]));
        let (result, logs) = run(&f, "fi-compiler");
        let error = result.expect_err("compiler error must fail the run");
        assert!(error.contains("Шаг 1 завершился с кодом"), "unexpected error: {error}");
        let m = manifest(&logs);
        assert_eq!(m["status"], "FAIL");
        assert_eq!(m["steps"][0]["status"], "FAIL");
        assert_eq!(m["steps"][0]["exitCode"].as_i64(), Some(1));
        assert!(m["error"].is_string());
        let journal = log_text(&logs);
        assert!(journal.contains("error"), "journal must keep compiler diagnostics");
        assert!(journal.contains("Build failed"));
        cleanup(&f);
    }

    #[test]
    fn fi_not_allowed_tool_is_rejected() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("allowlist");
        write_profile(&f, "fi-allowlist", serde_json::json!([
            { "operation": "process", "cwd": ".", "executable": "curl", "args": ["https://example.com"] }
        ]), serde_json::json!([]));
        let (result, logs) = run(&f, "fi-allowlist");
        let error = result.expect_err("not allowed tool must fail the run");
        assert!(error.contains("Команда не разрешена"), "unexpected error: {error}");
        let m = manifest(&logs);
        assert_eq!(m["status"], "FAIL");
        assert_eq!(m["steps"][0]["status"], "FAIL");
        cleanup(&f);
    }

    #[test]
    fn fi_missing_script_fails_with_diagnostics() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("missing-script");
        write_profile(&f, "fi-missing-script", serde_json::json!([
            { "operation": "process", "cwd": ".", "executable": "python", "args": ["definitely-missing-script.py"] }
        ]), serde_json::json!([]));
        let (result, logs) = run(&f, "fi-missing-script");
        let error = result.expect_err("missing script must fail the run");
        assert!(error.contains("Шаг 1 завершился с кодом"), "unexpected error: {error}");
        let m = manifest(&logs);
        assert_eq!(m["status"], "FAIL");
        assert_eq!(m["steps"][0]["exitCode"].as_i64(), Some(2));
        assert!(log_text(&logs).contains("can't open file"), "journal must keep tool diagnostics");
        cleanup(&f);
    }

    #[test]
    fn fi_network_break_fails_with_diagnostics() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("network");
        write_profile(&f, "fi-network", serde_json::json!([
            { "operation": "process", "cwd": ".", "executable": "python", "args": ["-c", "import socket; s=socket.socket(); s.settimeout(5); s.connect(('127.0.0.1',1))"] }
        ]), serde_json::json!([]));
        let (result, logs) = run(&f, "fi-network");
        assert!(result.is_err(), "network break must fail the run");
        let m = manifest(&logs);
        assert_eq!(m["status"], "FAIL");
        let journal = log_text(&logs);
        assert!(journal.contains("Traceback"), "journal must keep network diagnostics");
        assert!(journal.contains("ConnectionRefusedError"));
        cleanup(&f);
    }

    #[test]
    fn fi_io_error_fails_run() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("io");
        std::fs::write(f.root.join("blocker"), "file").unwrap();
        write_profile(&f, "fi-io", serde_json::json!([
            { "operation": "mkdir", "cwd": ".", "to": "blocker" }
        ]), serde_json::json!([]));
        let (result, logs) = run(&f, "fi-io");
        assert!(result.is_err(), "I/O error must fail the run");
        let m = manifest(&logs);
        assert_eq!(m["status"], "FAIL");
        assert_eq!(m["steps"][0]["status"], "FAIL");
        assert!(m["error"].is_string());
        cleanup(&f);
    }

    #[test]
    fn fi_profile_tamper_mid_run_is_rejected() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("tamper");
        std::fs::write(f.root.join("main.rs"), "fn main(){println!(\"fixture\");}").unwrap();
        write_profile(&f, "fi-tamper", serde_json::json!([
            { "operation": "process", "cwd": ".", "executable": "python", "args": ["-c", "import time; time.sleep(3)"] },
            { "operation": "process", "cwd": ".", "executable": "rustc", "args": ["main.rs", "-o", "fixture.exe"] }
        ]), serde_json::json!([{ "kind": "desktop", "path": "fixture.exe" }]));
        std::env::set_var("DBM_CONFIG_DIR", &f.config);
        let logs = f.config.join("logs");
        let profile_path = f.config.join("profiles").join("fi-tamper").join("profile.json");
        let tamper_logs = logs.clone();
        let tamper = std::thread::spawn(move || {
            let start = std::time::Instant::now();
            loop {
                if journal_contains(&tamper_logs, "1/2") {
                    std::fs::write(&profile_path, b"{\"tampered\":true}").unwrap();
                    return;
                }
                assert!(start.elapsed() < Duration::from_secs(60), "step did not start");
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let state = Arc::new(Mutex::new(JobState { running: true, cancel: false, updating: false }));
        let result = run_profile_with_notify(notify_sink(), f.root.to_string_lossy().into_owned(), "fi-tamper".to_string(), state, false, &f.sha);
        tamper.join().unwrap();
        std::env::remove_var("DBM_CONFIG_DIR");
        let error = result.expect_err("tampered profile must fail the run");
        assert!(error.contains("Профиль изменился во время сборки"), "unexpected error: {error}");
        let m = manifest(&logs);
        assert_eq!(m["status"], "FAIL");
        assert!(m["error"].as_str().map(|e| e.contains("Профиль изменился")).unwrap_or(false));
        cleanup(&f);
    }

    #[test]
    fn fi_cancellation_writes_cancelled_manifest() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture("cancel");
        write_profile(&f, "fi-cancel", serde_json::json!([
            { "operation": "process", "cwd": ".", "executable": "python", "args": ["-c", "import time; time.sleep(60)"] }
        ]), serde_json::json!([]));
        std::env::set_var("DBM_CONFIG_DIR", &f.config);
        let logs = f.config.join("logs");
        let state = Arc::new(Mutex::new(JobState { running: true, cancel: false, updating: false }));
        let cancel_state = state.clone();
        let cancel_logs = logs.clone();
        let canceller = std::thread::spawn(move || {
            let start = std::time::Instant::now();
            loop {
                if journal_contains(&cancel_logs, "1/1") {
                    cancel_state.lock().unwrap().cancel = true;
                    return;
                }
                assert!(start.elapsed() < Duration::from_secs(60), "step did not start");
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let started = std::time::Instant::now();
        let result = run_profile_with_notify(notify_sink(), f.root.to_string_lossy().into_owned(), "fi-cancel".to_string(), state, false, &f.sha);
        canceller.join().unwrap();
        std::env::remove_var("DBM_CONFIG_DIR");
        assert!(started.elapsed() < Duration::from_secs(30), "cancellation must be prompt");
        let error = result.expect_err("cancelled run must not succeed");
        assert!(error.to_lowercase().contains("останов"), "unexpected error: {error}");
        let m = manifest(&logs);
        assert_eq!(m["status"], "CANCELLED");
        assert_eq!(m["steps"][0]["status"], "CANCELLED");
        assert!(!log_text(&logs).is_empty(), "journal must be preserved");
        cleanup(&f);
    }

    #[test]
    fn doctor_reports_every_required_tool() {
        let checks = run_doctor();
        let tools: Vec<&str> = checks.iter().map(|c| c.tool.as_str()).collect();
        for required in ["git","rustc","cargo","node","npm","python","cmake","ninja","nsis","msvc","windows-sdk","webview2","libclang","vulkan-sdk"] {
            assert!(tools.contains(&required), "doctor must report {required}");
        }
        assert!(checks.iter().all(|c| matches!(c.status.as_str(),"OK"|"MISSING"|"ERROR"|"TIMEOUT")), "doctor status must be classified");
    }

    #[test]
    fn doctor_finds_guaranteed_ci_tools() {
        let checks = run_doctor();
        for tool in ["git","rustc","cargo","python","node"] {
            let check = checks.iter().find(|c| c.tool==tool).expect("tool must be reported");
            assert_eq!(check.status, "OK", "{tool} must be OK on CI: {}", check.detail);
            assert!(check.version.as_deref().map(|v| !v.is_empty()).unwrap_or(false), "{tool} must report a version");
        }
    }

    #[test]
    fn doctor_missing_probe_is_graceful() {
        assert_eq!(probe_version("definitely-missing-exe-xyz", &["--version"]),ProbeResult::Missing);
        let check = doctor_probe("phantom", "definitely-missing-exe-xyz", &["--version"]);
        assert_eq!(check.status, "MISSING");
        assert!(!check.detail.is_empty());
    }

    #[test]
    fn doctor_classifies_failed_and_empty_version_probes(){
        let failed=doctor_probe("fixture","python",&["-c","import sys; sys.exit(7)"]);
        assert_eq!(failed.status,"ERROR","{}",failed.detail);
        let empty=doctor_probe("fixture","python",&["-c","pass"]);
        assert_eq!(empty.status,"ERROR","{}",empty.detail);
    }

    #[test]
    fn doctor_classifies_timeout_probe(){
        let started=std::time::Instant::now();
        let result=probe_version_with_timeout("python",&["-c","import time; time.sleep(2)"],Duration::from_millis(50));
        assert_eq!(result,ProbeResult::TimedOut);
        let check=doctor_probe_result("fixture","python",ProbeResult::TimedOut);
        assert_eq!(check.status,"TIMEOUT","{}",check.detail);
        assert!(started.elapsed()<Duration::from_secs(5),"timeout must terminate the probe");
    }

    #[test]
    fn doctor_is_read_only() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("dbm-doctor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::env::set_var("DBM_CONFIG_DIR", &base);
        let checks = run_doctor();
        std::env::remove_var("DBM_CONFIG_DIR");
        assert!(!checks.is_empty());
        let remaining = std::fs::read_dir(&base).unwrap().count();
        assert_eq!(remaining, 0, "doctor must not create files or directories");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn doctor_writes_report_evidence() {
        if let Some(path) = std::env::var_os("DBM_DOCTOR_REPORT") {
            let checks = run_doctor();
            std::fs::write(&path, serde_json::to_vec_pretty(&checks).unwrap()).unwrap();
        }
    }
}
