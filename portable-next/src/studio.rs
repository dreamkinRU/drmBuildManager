//! Правила закреплённого выпуска Studio. Исторический 745 хранится отдельно.
use super::{BuildProfile, external_path, git, profile_folder};
use std::path::Path;

pub(crate) const PIN:&[u8]=include_bytes!("../../tools/modular/studio-stable-037.json");
pub(crate) const SCRIPT:&[u8]=include_bytes!("../../tools/modular/stable_runtime.py");
const PROFILE:&[u8]=include_bytes!("../../profiles/drmllmstudio-stable-037/profile.json");
const ID:&str="drmllmstudio-stable-037";
const SHA:&str="270aa252c51de0e52eddd7946573d5f5ef02513a";
const TAG:&str="v0.1.37";
pub(crate) const DESKTOP:&str="target/dbm-stable-037/candidate/drmLLMstudio.exe";
pub(crate) const STABLE_FILES:&[&str]=&[
    "target/dbm-stable-037/candidate/drm-stdio-local-worker.exe",
    "target/dbm-stable-037/candidate/ggml-base.dll",
    "target/dbm-stable-037/candidate/ggml-cpu.dll",
    "target/dbm-stable-037/candidate/ggml-vulkan.dll",
    "target/dbm-stable-037/candidate/ggml.dll",
    "target/dbm-stable-037/candidate/llama-common.dll",
    "target/dbm-stable-037/candidate/llama.dll"
];

pub(crate) fn profile_name(id:&str)->String{
    if id==ID {"Studio v0.1.37 · готовый Runtime".into()}else{id.into()}
}

pub(crate) fn install(folder:&Path)->Result<(),String>{
    use std::{fs,io::Write};
    let dir=folder.join(ID);
    fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    for (name,data) in [("profile.json",PROFILE),("studio-stable-037.json",PIN),("stable_runtime.py",SCRIPT)] {
        let path=dir.join(name);
        if !path.exists(){
            let mut file=fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e|e.to_string())?;
            file.write_all(data).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;
        }
        if path.is_symlink() || fs::read(&path).map_err(|e|e.to_string())?!=data {
            return Err(format!("Повреждён комплект {ID} — {name}"))
        }
    }
    Ok(())
}

pub(crate) fn runtime_script()->Result<String,String>{
    Ok(external_path(&profile_folder()?.join(ID).join("stable_runtime.py")).to_string_lossy().into_owned())
}

pub(crate) fn check_stable_profile(profile:&BuildProfile)->Result<(),String>{
    if profile.source_sha.as_deref()!=Some(SHA) || profile.release_tag.as_deref()!=Some(TAG)
        || profile.outputs.len()!=8 || !profile.outputs.iter().any(|o|o.kind=="desktop" && o.path==DESKTOP)
        || !STABLE_FILES.iter().all(|p|profile.outputs.iter().any(|o|o.path==*p && o.kind=="asset")) {
        return Err("Не совпадают ревизия, тег или состав Studio Stable".into())
    }
    Ok(())
}

pub(crate) fn check_tag(root:&Path,profile:&BuildProfile)->Result<(),String>{
    if profile.steps.iter().any(|s|s.component=="stable-runtime"){
        check_stable_profile(profile)?;
        let actual=git(root,&["rev-parse","--verify","--end-of-options",&format!("refs/tags/{TAG}^{{commit}}")])?;
        if actual!=SHA {return Err(format!("Тег {TAG} не совпадает с закреплённым SHA"))}
    }
    Ok(())
}

pub(crate) fn verify_asset(path:&Path,sha:Option<&String>)->Result<(),String>{
    let pin:serde_json::Value=serde_json::from_slice(PIN).map_err(|e|e.to_string())?;
    let name=path.file_name().and_then(|v|v.to_str()).ok_or("Недопустимое имя файла")?;
    let asset=&pin["assets"][name];
    let meta=std::fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if pin["tag"]!=TAG || pin["sourceSha"]!=SHA || !meta.is_file() || meta.len()==0 ||
        asset["size"].as_u64()!=Some(meta.len()) || sha.is_none() ||
        asset["sha256"].as_str()!=sha.map(String::as_str) {
        return Err(format!("Повреждение Runtime {TAG} — {name}"))
    }
    Ok(())
}
