#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde::{Serialize,Deserialize};
use std::{path::PathBuf,process::Command};
#[derive(Clone,Serialize,Deserialize)]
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
fn profile_path()->Result<PathBuf,String>{
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    Ok(exe.parent().ok_or("Executable directory unavailable")?.join("projects.json"))
}
#[tauri::command]
fn list_projects()->Result<Vec<Project>,String>{
    let path=profile_path()?;
    match std::fs::read_to_string(path){
        Ok(s)=>serde_json::from_str(&s).map_err(|e|e.to_string()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(Vec::new()),
        Err(e)=>Err(e.to_string())
    }
}
#[tauri::command]
async fn save_project(workspace:String)->Result<Vec<Project>,String>{
    let project=inspect_project(workspace).await?;
    let mut projects=list_projects()?;
    projects.retain(|p|!p.workspace.eq_ignore_ascii_case(&project.workspace));
    projects.push(project);
    let path=profile_path()?;
    let data=serde_json::to_vec_pretty(&projects).map_err(|e|e.to_string())?;
    std::fs::write(path,data).map_err(|e|e.to_string())?;
    Ok(projects)
}
fn main(){
    tauri::Builder::default().invoke_handler(tauri::generate_handler![runtime_info,inspect_project,list_projects,save_project]).run(tauri::generate_context!()).expect("desktop runtime failed");
}
