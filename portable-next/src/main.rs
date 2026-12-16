#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde::{Serialize,Deserialize};
use std::{path::PathBuf,process::Command};
#[derive(Serialize,Deserialize)]
struct Project { workspace:String, origin:String, branch:String, sha:String, dirty:bool }
fn git(path:&std::path::Path,args:&[&str])->Result<String,String>{
    use std::os::windows::process::CommandExt;
    let out=Command::new("git").creation_flags(0x08000000).current_dir(path).args(args).output().map_err(|e|e.to_string())?;
    if !out.status.success(){return Err(String::from_utf8_lossy(&out.stderr).into_owned())}
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
#[tauri::command]
async fn inspect_project(workspace:String)->Result<Project,String>{
    tauri::async_runtime::spawn_blocking(move || {
        let path=PathBuf::from(&workspace).canonicalize().map_err(|e|e.to_string())?;
        let root=PathBuf::from(git(&path,&["rev-parse","--show-toplevel"])?).canonicalize().map_err(|e|e.to_string())?;
        if path!=root{return Err("Select the Git repository root".into())}
        Ok(Project{workspace,origin:git(&path,&["remote","get-url","origin"])?,branch:git(&path,&["rev-parse","--abbrev-ref","HEAD"])?,sha:git(&path,&["rev-parse","HEAD"])?,dirty:!git(&path,&["--no-optional-locks","status","--porcelain"])?.is_empty()})
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn runtime_info()->String{format!("{} / {}",std::env::consts::OS,std::env::consts::ARCH)}
fn main(){
    tauri::Builder::default().invoke_handler(tauri::generate_handler![runtime_info,inspect_project]).run(tauri::generate_context!()).expect("desktop runtime failed");
}
