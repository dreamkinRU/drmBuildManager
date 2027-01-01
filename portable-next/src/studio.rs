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
const PIN_038:&[u8]=include_bytes!("../../tools/modular/studio-stable-038.json");
const SCRIPT_038:&[u8]=include_bytes!("../../tools/modular/stable_runtime_038.py");
// V1 remains the immutable receipt contract; V2 changes retrieval only.
const SCRIPT_038_V2:&[u8]=include_bytes!("../../tools/modular/stable_runtime_038_v2.py");
const PROFILE_038:&[u8]=include_bytes!("../../profiles/drmllmstudio-stable-038/profile.json");
const ID_038:&str="drmllmstudio-stable-038";
const SHA_038:&str="e87b15867672b87f578d87f13bb13114972c3edb";
const TAG_038:&str="v0.1.38";
const DESKTOP_038:&str="target/dbm-stable-038/candidate/drmLLMstudio.exe";
const STABLE_FILES_038:&[&str]=&[
    "target/dbm-stable-038/candidate/drm-stdio-local-worker.exe",
    "target/dbm-stable-038/candidate/ggml-base.dll",
    "target/dbm-stable-038/candidate/ggml-cpu.dll",
    "target/dbm-stable-038/candidate/ggml-vulkan.dll",
    "target/dbm-stable-038/candidate/ggml.dll",
    "target/dbm-stable-038/candidate/llama-common.dll",
    "target/dbm-stable-038/candidate/llama.dll"
];
pub(crate) const MARKER_038:&str="__DBM_STABLE_038_RUNTIME__";

const LOCAL_038:[(&str,&str);2]=[
    ("drmllmstudio-local-8028501f","8028501ff9be0f3fefe78aa6fbf3b6cea4298938"),
    ("drmllmstudio-local-4cddb241","4cddb241c9590df2bb2d097e0463176c86482de6"),
];
pub(crate) const LOCAL_MARKER:&str="__DBM_LOCAL_038_RUNTIME__";

// Release-specific Desktop profile, shared immutable Runtime. The checked
// recipe is deliberately not downloaded: remote metadata authorizes only an
// exact commit/tag and the seven already pinned bytes.
pub(crate) const RELEASE_MARKER:&str="__DBM_RELEASE_038_RUNTIME__";
const KNOWN_RELEASE_042_SHA:&str="a65e58277d190c470e196ac12db78b3e630fcf2b";
const KNOWN_RELEASE_042_TAG:&str="v0.1.42";
const RELEASE_PREFIX:&str="drmllmstudio-release-";
const RECIPE_INPUTS:[(&str,&str);6]=[
    (".github/workflows/desktop-candidate.yml","a42a91222374020c72274f2143f895c5e0920bb6"),
    (".github/ci/node-version","fb6111a48550cefad4f98cc98c7341344a3fdbde"),
    ("apps/desktop/package.json","323f64bed2a651b9bbeb4a702d0e3405b08131c5"),
    ("apps/desktop/scripts/make_icon.py","777ca09f1f266e1d750ebe25fba8ac9f674cc44e"),
    ("apps/desktop/src-tauri/Cargo.toml","d857ec5904aeec5ab9b37ab483e51fb9bc904ebb"),
    ("apps/desktop/src-tauri/build.rs","33f01300406e059ef1b487b25af0704506f60917"),
];
pub(crate) fn is_038_marker(arg:&str)->bool{
    matches!(arg, MARKER_038|LOCAL_MARKER|RELEASE_MARKER)
}
fn full_sha(sha:&str)->bool{sha.len()==40 && sha.bytes().all(|c|c.is_ascii_digit()||(b'a'..=b'f').contains(&c))}
fn release_tag_valid(tag:&str)->bool{
    let Some(version)=tag.strip_prefix('v') else{return false};
    let fields=version.split('.').collect::<Vec<_>>();
    fields.len()==3 && fields.iter().all(|v|!v.is_empty()&&v.len()<=5&&v.bytes().all(|b|b.is_ascii_digit())&&(v.len()==1||!v.starts_with('0')))
}
fn release_id(sha:&str)->String{format!("{RELEASE_PREFIX}{sha}")}
fn release_profile(sha:&str,tag:&str)->Result<Vec<u8>,String>{
    if !full_sha(sha)||!release_tag_valid(tag){return Err("Некорректный SHA или тег релиза Studio".into())}
    let mut recipe:serde_json::Value=serde_json::from_slice(PROFILE_038).map_err(|e|e.to_string())?;
    recipe["sourceSha"]=serde_json::json!(sha);
    recipe["releaseTag"]=serde_json::json!(tag);
    for step in recipe["steps"].as_array_mut().ok_or("Нет шагов Studio")? {
        step["source"]=serde_json::json!(format!("Studio {tag} {sha} / Runtime {TAG_038} {SHA_038}"));
        if let Some(args)=step.get_mut("args").and_then(serde_json::Value::as_array_mut){
            for arg in args.iter_mut(){if arg.as_str()==Some(MARKER_038){*arg=serde_json::json!(RELEASE_MARKER);}}
        }
        if let Some(env)=step.get_mut("env").and_then(serde_json::Value::as_object_mut){
            if env.contains_key("DRM_BUILD_RELEASE_TAG"){env.insert("DRM_BUILD_RELEASE_TAG".into(),serde_json::json!(tag));}
        }
    }
    serde_json::to_vec_pretty(&recipe).map_err(|e|e.to_string())
}
pub(crate) fn is_release_profile(profile:&BuildProfile)->bool {
    profile.steps.iter().any(|s|s.args.iter().any(|a|a==RELEASE_MARKER))
}
fn release_profile_valid(profile:&BuildProfile)->bool{
    let (Some(sha),Some(tag))=(&profile.source_sha,&profile.release_tag) else{return false};
    let Ok(bytes)=release_profile(sha,tag) else{return false};
    let Ok(expected)=serde_json::from_slice::<BuildProfile>(&bytes) else{return false};
    serde_json::to_value(profile).ok()==serde_json::to_value(expected).ok()
}
pub(crate) fn validate_generated_profile_file(id:&str,path:&Path)->Result<(),String>{
    if let Some(sha)=id.strip_prefix(DEV_PREFIX){
        if !full_sha(sha)||path.is_symlink()||path.parent().is_some_and(Path::is_symlink){return Err("Недопустимый путь локального профиля".into())}
        let bytes=std::fs::read(path).map_err(|e|e.to_string())?;
        let p:BuildProfile=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
        let (source,tag)=dev_identity(&p).ok_or("Недопустимый профиль разработки")?;
        if source!=sha||bytes!=dev_profile(sha,tag)?{return Err("Изменён локальный профиль Studio".into())}
        return Ok(())
    }
    let Some(sha)=id.strip_prefix(RELEASE_PREFIX) else{return Ok(())};
    if !full_sha(sha)||path.is_symlink()||path.parent().is_some_and(Path::is_symlink){
        return Err("Недопустимый путь проверенного профиля Studio".into())
    }
    let bytes=std::fs::read(path).map_err(|e|e.to_string())?;
    let profile:BuildProfile=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let tag=profile.release_tag.as_deref().ok_or("Нет тега проверенного профиля Studio")?;
    if profile.source_sha.as_deref()!=Some(sha)||bytes!=release_profile(sha,tag)?{
        return Err("Проверенный профиль Studio повреждён; исходники не изменены".into())
    }
    Ok(())
}
fn check_release_recipe(root:&Path,sha:&str,tag:&str)->Result<(),String>{
    if !full_sha(sha)||!release_tag_valid(tag){return Err("Некорректный SHA или тег релиза Studio".into())}
    let actual=git(root,&["rev-parse","--verify","--end-of-options",&format!("refs/tags/{tag}^{{commit}}")])?;
    if actual!=sha{return Err(format!("Тег {tag} не соответствует SHA {sha}"))}
    check_recipe_inputs(root,sha,tag)
}
// Only job-level CI routing is not part of the local build recipe.
// Keep every other line (including step-level if, run, env, permissions,
// runner image, dependencies and scripts) in the verified contract.
const WORKFLOW_CONTRACT_SHA256:&str="a368fffdf3b038bc20a7ba60d892de461701e1aa6523a13b0d8bf086b8438162";
// Studio #577: только точные ключи кэша, без миграции desktop_v2.
const RC_WORKFLOW_CONTRACT_SHA256:&str="4d8e80ad7c3934aacb849bea41bfb07b0a556a21dd3e26e67eb1b3ae5f69df6e";
fn accepted_workflow_contract(hash:&str)->bool{
    hash==WORKFLOW_CONTRACT_SHA256 || hash==RC_WORKFLOW_CONTRACT_SHA256
}
fn workflow_contract(text:&str)->String{
    let mut jobs=false;
    let lines:Vec<_>=text.trim().lines().filter(|line|{
        if *line=="jobs:"{jobs=true;}
        else if !line.is_empty() && !line.starts_with(' ') && !line.starts_with('#'){jobs=false;}
        !(jobs && line.starts_with("    if: "))
    }).collect();
    super::build_graph::digest(lines.join("\n").as_bytes())
}
fn check_recipe_inputs(root:&Path,sha:&str,tag:&str)->Result<(),String>{
    if !full_sha(sha)||!release_tag_valid(tag){return Err("Некорректная версия Studio".into())}
    // Полный SHA и список путей фиксированы. Требуем все шесть ответов по порядку.
    let objects=RECIPE_INPUTS.map(|(path,_)|format!("{sha}:{path}"));
    let mut args=vec!["rev-parse","--revs-only","--end-of-options"];
    args.extend(objects.iter().map(String::as_str));
    // Оба запроса адресованы одному полному SHA, независимо от HEAD.
    let (blobs,conf)=std::thread::scope(|scope|{
        let config=scope.spawn(||git(root,&["show","--end-of-options",&format!("{sha}:apps/desktop/src-tauri/tauri.conf.json")]));
        (git(root,&args),config.join())
    });
    let blobs=blobs?;
    let mut lines=blobs.lines();
    for (path,blob) in RECIPE_INPUTS {
        let actual=lines.next().ok_or_else(||format!("Не найден вход рецепта Studio: {path}"))?;
        if actual==blob{continue;}
        if path==".github/workflows/desktop-candidate.yml" && full_sha(actual){
            let contents=git(root,&["show","--end-of-options",&format!("{sha}:{path}")])?;
            if accepted_workflow_contract(&workflow_contract(&contents)){continue;}
        }
        return Err(format!("Изменён контракт сборки Studio: {path}; требуется новый проверенный рецепт"))
    }
    if lines.next().is_some(){return Err("Лишние результаты проверки рецепта Studio".into())}
    let conf=conf.map_err(|_|"Ошибка чтения конфигурации Studio")??;
    let conf:serde_json::Value=serde_json::from_str(&conf).map_err(|e|e.to_string())?;
    let version=conf["version"].as_str().ok_or("Не найдена версия Studio в коммите")?.trim();
    if format!("v{version}")!=tag{return Err("Версия исходников не соответствует тегу Studio".into())}
    if conf["build"]["frontendDist"]!="../dist"||conf["bundle"]["externalBin"]!=serde_json::json!(["binaries/drm-stdio-local-worker"]) {
        return Err("Изменён контракт frontend/worker Studio".into())
    }
    Ok(())
}
fn release_metadata_matches(release:&serde_json::Value,tag:&str)->Result<(),String>{
    if release["tag_name"]!=tag||release["draft"]!=false||release["prerelease"]!=false{return Err("Требуется опубликованный Stable-релиз Studio".into())}
    let pin:serde_json::Value=serde_json::from_slice(PIN_038).map_err(|e|e.to_string())?;
    let assets=release["assets"].as_array().ok_or("Нет списка файлов релиза Studio")?;
    for (name,spec) in pin["assets"].as_object().ok_or("Некорректный Runtime pin")? {
        let matches=assets.iter().filter(|a|a["name"].as_str()==Some(name.as_str())).collect::<Vec<_>>();
        let digest=format!("sha256:{}",spec["sha256"].as_str().ok_or("Нет SHA-256 Runtime")?);
        if matches.len()!=1||matches[0]["size"]!=spec["size"]||matches[0]["digest"].as_str()!=Some(digest.as_str()){
            return Err(format!("Runtime {tag} отличается: {name}; требуется проверенный рецепт нового Runtime"))
        }
    }
    Ok(())
}
fn studio_api(path:&str)->Result<serde_json::Value,String>{
    use std::{io::Read,time::Duration};
    // Fixed official repository, no redirects and bounded metadata only.
    let client=reqwest::blocking::Client::builder().timeout(Duration::from_secs(12)).connect_timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none()).user_agent("drmBuildManager-Studio-profile/1").build().map_err(|e|e.to_string())?;
    let response=client.get(format!("https://api.github.com/repos/dreamkinRU/drmLLMstudio/{path}")).send().map_err(|e|e.to_string())?;
    if !response.status().is_success(){return Err(format!("GitHub Studio: HTTP {}",response.status()))}
    let mut bytes=Vec::new();
    response.take(1_048_577).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>1_048_576{return Err("Слишком большие метаданные Studio".into())}
    serde_json::from_slice(&bytes).map_err(|e|e.to_string())
}
fn verify_release_metadata(tag:&str,sha:&str,mut fetch:impl FnMut(&str)->Result<serde_json::Value,String>)->Result<(),String>{
    if !release_tag_valid(tag)||!full_sha(sha){return Err("Некорректный тег/SHA Studio".into())}
    let mut object=fetch(&format!("git/ref/tags/{tag}"))?["object"].clone();
    for _ in 0..4 {
        let value=object["sha"].as_str().filter(|s|full_sha(s)).ok_or("Некорректный GitHub тег Studio")?;
        match object["type"].as_str(){
            Some("commit") if value==sha=>{
                return release_metadata_matches(&fetch(&format!("releases/tags/{tag}"))?,tag);
            }
            Some("tag")=>object=fetch(&format!("git/tags/{value}"))?["object"].clone(),
            _=>return Err("GitHub тег Studio не соответствует проверяемому SHA".into())
        }
    }
    Err("Слишком длинная цепочка тегов Studio".into())
}
fn persist_release_profile(folder:&Path,sha:&str,tag:&str)->Result<(),String>{
    persist_exact(folder,&release_id(sha),tag,&release_profile(sha,tag)?)
}
fn persist_exact(folder:&Path,id:&str,tag:&str,bytes:&[u8])->Result<(),String>{
    use std::{fs,io::Write};
    let dir=folder.join(id);
    fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    if dir.is_symlink(){return Err("Недопустимый каталог профиля Studio".into())}
    let path=dir.join("profile.json");
    if !path.exists(){
        match fs::OpenOptions::new().write(true).create_new(true).open(&path){
            Ok(mut file)=>{if let Err(error)=file.write_all(bytes).and_then(|_|file.sync_all()){drop(file);let _=fs::remove_file(&path);return Err(error.to_string())}}
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
            Err(e)=>return Err(e.to_string())
        }
    }
    if path.is_symlink()||fs::read(&path).map_err(|e|e.to_string())?!=bytes{return Err(format!("Проверенный профиль {tag} повреждён; исходники не изменены"))}
    Ok(())
}
pub(crate) fn has_builtin_source(sha:&str)->bool{
    sha==SHA||sha==SHA_038||sha==KNOWN_RELEASE_042_SHA||LOCAL_038.iter().any(|(_,v)|*v==sha)
}
pub(crate) const DEV_PREFIX:&str="drmllmstudio-dev-";
fn dev_profile(sha:&str,version_tag:&str)->Result<Vec<u8>,String>{
    let bytes=release_profile(sha,version_tag)?;
    let mut recipe:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let label=format!("{version_tag}-dev.{}",&sha[..12]);
    recipe["releaseTag"]=serde_json::json!(label);
    for step in recipe["steps"].as_array_mut().ok_or("Нет шагов Studio")?{
        step["source"]=serde_json::json!(format!("Studio {label} {sha} / Runtime {TAG_038} {SHA_038}"));
        if let Some(args)=step.get_mut("args").and_then(serde_json::Value::as_array_mut){
            for arg in args{if arg.as_str()==Some(RELEASE_MARKER){*arg=serde_json::json!(LOCAL_MARKER);}}
        }
        if let Some(env)=step.get_mut("env").and_then(serde_json::Value::as_object_mut){
            if env.contains_key("DRM_BUILD_RELEASE_TAG"){env.insert("DRM_BUILD_RELEASE_TAG".into(),serde_json::json!(label));}
        }
    }
    serde_json::to_vec_pretty(&recipe).map_err(|e|e.to_string())
}
fn dev_identity(p:&BuildProfile)->Option<(&str,&str)>{
    let sha=p.source_sha.as_deref().filter(|s|full_sha(s))?;
    let tag=p.release_tag.as_deref()?.strip_suffix(format!("-dev.{}",&sha[..12]).as_str())?;
    if !release_tag_valid(tag)||!p.steps.iter().any(|s|s.args.iter().any(|a|a==LOCAL_MARKER)){return None}
    Some((sha,tag))
}
fn dev_valid(p:&BuildProfile)->bool{
    let Some((sha,tag))=dev_identity(p) else{return false};
    let Ok(bytes)=dev_profile(sha,tag) else{return false};
    let Ok(expected)=serde_json::from_slice::<BuildProfile>(&bytes) else{return false};
    serde_json::to_value(p).ok()==serde_json::to_value(expected).ok()
}
fn check_dev(root:&Path,sha:&str,tag:&str)->Result<(),String>{
    if !full_sha(sha)||!release_tag_valid(tag){return Err("Некорректная ревизия Studio".into())}
    let (recipe,runtime,upstream,tags)=std::thread::scope(|scope|{
        let recipe=scope.spawn(||check_recipe_inputs(root,sha,tag));
        let runtime=scope.spawn(||git(root,&["merge-base","--is-ancestor",SHA_038,sha]));
        let upstream=scope.spawn(||git(root,&["merge-base","--is-ancestor",sha,"refs/remotes/origin/main"]));
        let tags=git(root,&["for-each-ref","--points-at",sha,"--format=%(refname:strip=2)","refs/tags"]);
        (recipe.join(),runtime.join(),upstream.join(),tags)
    });
    recipe.map_err(|_|"Ошибка чтения рецепта Studio")??;
    runtime.map_err(|_|"Ошибка истории Runtime")?.map_err(|_|"Нет подтверждённой истории Runtime Studio")?;
    upstream.map_err(|_|"Ошибка истории Studio")?.map_err(|_|"Ревизия вне истории origin/main")?;
    let tags=tags?;
    if tags.lines().any(release_tag_valid){return Err("Для релизного коммита требуется проверенный профиль релиза".into())}
    Ok(())
}
pub(crate) fn prepare_dev(folder:&Path,root:&Path,sha:&str)->Result<String,String>{
    if !full_sha(sha){return Err("Некорректный SHA Studio".into())}
    let version=super::commit_version(root,sha).ok_or("Не найдена версия Studio")?;
    let tag=format!("v{version}");
    check_dev(root,sha,&tag)?;
    let id=format!("{DEV_PREFIX}{sha}");
    persist_exact(folder,&id,&tag,&dev_profile(sha,&tag)?)?;
    Ok(format!("Локальная сборка Studio {} · Runtime 7/7 закреплён",&sha[..12]))
}
pub(crate) fn prepare_release_profile(folder:&Path,root:&Path,sha:&str)->Result<String,String>{
    if !full_sha(sha){return Err("Некорректная ревизия Studio".into())}
    if sha==SHA||sha==SHA_038{return Ok(format!("Закреплённый профиль Studio {} уже установлен · Runtime 7/7 закреплён",&sha[..12]))}
    if let Some((id,_))=LOCAL_038.iter().find(|(_,pin)|*pin==sha){
        let file=folder.join(id).join("profile.json");
        if file.is_symlink() || std::fs::read(&file).map_err(|e|e.to_string())?!=local_profile(sha)?{
            return Err("Повреждён локальный профиль Studio".into())
        }
        check_tag(root,&serde_json::from_slice::<BuildProfile>(&local_profile(sha)?).map_err(|e|e.to_string())?)?;
        return Ok(format!("Локальный профиль Studio {} · Runtime 7/7 закреплён",&sha[..12]))
    }
    let version=super::commit_version(root,sha).ok_or("Не найдена версия Studio")?;
    let tag=format!("v{version}");
    if !release_tag_valid(&tag){return Err("Некорректная версия Studio".into())}
    let base=git(root,&["rev-parse","--verify","--end-of-options",&format!("refs/tags/{tag}^{{commit}}")]);
    if base.as_deref()!=Ok(sha){return prepare_dev(folder,root,sha)}
    check_release_recipe(root,sha,&tag)?;
    let path=folder.join(release_id(sha)).join("profile.json");
    if !path.exists(){verify_release_metadata(&tag,sha,studio_api)?;}
    persist_release_profile(folder,sha,&tag)?;
    Ok(format!("Профиль {tag} · {} · Runtime 7/7 закреплён",&sha[..12]))
}


fn local_profile(sha:&str)->Result<Vec<u8>,String>{
    let mut recipe:serde_json::Value=serde_json::from_slice(PROFILE_038).map_err(|e|e.to_string())?;
    recipe["sourceSha"]=serde_json::json!(sha);
    for step in recipe["steps"].as_array_mut().ok_or("Нет шагов Studio")? {
        step["source"]=serde_json::json!(format!("Studio {sha} / Runtime {TAG_038} {SHA_038}"));
        if let Some(args)=step.get_mut("args").and_then(serde_json::Value::as_array_mut){
            for arg in args.iter_mut(){
                if arg.as_str()==Some(MARKER_038){*arg=serde_json::json!(LOCAL_MARKER);}
            }
        }
    }
    serde_json::to_vec_pretty(&recipe).map_err(|e|e.to_string())
}

fn valid_source(profile:&BuildProfile,release:&str)->bool{
    if dev_identity(profile).is_some(){return release==SHA_038 && dev_valid(profile)}
    if is_release_profile(profile){return release==SHA_038 && release_profile_valid(profile)}
    if profile.steps.iter().any(|s|s.args.iter().any(|a|a==LOCAL_MARKER)){
        return release==SHA_038 && profile.source_ref.is_none()
            && LOCAL_038.iter().any(|(_,sha)|profile.source_sha.as_deref()==Some(*sha));
    }
    profile.source_sha.as_deref()==Some(release)
}

pub(crate) fn profile_name(id:&str)->String{
    if let Some(sha)=id.strip_prefix(DEV_PREFIX).filter(|v|full_sha(v)){return format!("Studio · {} · локальная сборка",&sha[..12])}
    if let Some(sha)=id.strip_prefix(RELEASE_PREFIX).filter(|v|full_sha(v)){return format!("Studio · {} · проверенный релиз",&sha[..12])}
    for (local,sha) in LOCAL_038 {
        if id==local{return format!("Studio · {} · Runtime 0.1.38",&sha[..8])}
    }
    if id==ID {"Studio v0.1.37 · Stable".into()}else if id==ID_038 {"Studio v0.1.38 · Stable".into()}else{id.into()}
}

pub(crate) fn install(folder:&Path)->Result<(),String>{
    let mut kits=vec![
        (ID,vec![("profile.json",PROFILE),("studio-stable-037.json",PIN),("stable_runtime.py",SCRIPT)]),
        (ID_038,vec![("profile.json",PROFILE_038),("studio-stable-038.json",PIN_038),("stable_runtime_038.py",SCRIPT_038),("stable_runtime_038_v2.py",SCRIPT_038_V2)])];
    let local=LOCAL_038.iter().map(|(id,sha)|local_profile(sha).map(|data|(*id,data))).collect::<Result<Vec<_>,String>>()?;
    for (id,data) in &local{kits.push((*id,vec![("profile.json",data.as_slice())]));}
    for (id,kit) in kits {
        for (name,data) in kit {
            super::profile_recovery::install(folder,id,name,data)?;
        }
    }
    persist_release_profile(folder,KNOWN_RELEASE_042_SHA,KNOWN_RELEASE_042_TAG)?;
    Ok(())
}

pub(crate) fn runtime_script()->Result<String,String>{
    Ok(external_path(&profile_folder()?.join(ID).join("stable_runtime.py")).to_string_lossy().into_owned())
}

fn stable_release(profile:&BuildProfile)->Option<(&'static str,&'static str,&'static str,&'static [&'static str],&'static str,&'static [u8])>{
    if profile.steps.iter().any(|s|s.component=="stable-runtime") {
        Some((SHA,TAG,DESKTOP,STABLE_FILES,"stable-runtime",PIN))
    } else if profile.steps.iter().any(|s|s.args.iter().any(|a|is_038_marker(a))) {
        Some((SHA_038,TAG_038,DESKTOP_038,STABLE_FILES_038,"worker",PIN_038))
    } else {
        None
    }
}

pub(crate) fn check_stable_profile(profile:&BuildProfile)->Result<(),String>{
    let Some((sha,tag,desktop,files,_,_))=stable_release(profile) else {return Ok(())};
    if !valid_source(profile,sha) || (!is_release_profile(profile)&&dev_identity(profile).is_none()&&profile.release_tag.as_deref()!=Some(tag))
        || profile.outputs.len()!=8 || !profile.outputs.iter().any(|o|o.kind=="desktop" && o.path==desktop)
        || !files.iter().all(|p|profile.outputs.iter().any(|o|o.path==*p && o.kind=="asset")) {
        return Err("Не совпадают ревизия, тег или состав Studio Stable".into())
    }
    Ok(())
}

// Проверяем тот же локальный тег одновременно с получением корня рабочей копии.
// Для динамических релизов сохраняется дополнительная проверка контракта.
pub(crate) fn build_root(root:&Path,profile:Option<&BuildProfile>)->Result<String,String>{
    if let Some(profile)=profile {
        if let Some((sha,tag,_,_,_,_))=stable_release(profile){
            check_stable_profile(profile)?;
            let location=||git(root,&["rev-parse","--show-toplevel","--verify","--end-of-options",&format!("refs/tags/{tag}^{{commit}}")]);
            let (response,dev)=if let Some((source,version))=dev_identity(profile){
                std::thread::scope(|scope|{
                    let check=scope.spawn(||check_dev(root,source,version));
                    (location(),check.join().unwrap_or_else(|_|Err("Ошибка проверки профиля Studio".into())))
                })
            }else{(location(),Ok(()))};
            let response=response?;
            let (path,actual)=response.rsplit_once('\n').ok_or("Нет SHA локального тега")?;
            if actual!=sha{return Err(format!("Тег {tag} не совпадает с закреплённым SHA"))}
            dev?;
            if is_release_profile(profile){
                check_release_recipe(root,profile.source_sha.as_deref().ok_or("Нет SHA")?,profile.release_tag.as_deref().ok_or("Нет тега")?)?;
            }
            return Ok(path.trim_end_matches('\r').to_owned());
        }
    }
    git(root,&["rev-parse","--show-toplevel"])
}

pub(crate) fn check_tag(root:&Path,profile:&BuildProfile)->Result<(),String>{
    if let Some((sha,tag,_,_,_,_))=stable_release(profile){
        check_stable_profile(profile)?;
        let actual=git(root,&["rev-parse","--verify","--end-of-options",&format!("refs/tags/{tag}^{{commit}}")])?;
        if actual!=sha {return Err(format!("Тег {tag} не совпадает с закреплённым SHA"))}
        if let Some((source,version))=dev_identity(profile){check_dev(root,source,version)?;}
        if is_release_profile(profile){check_release_recipe(root,profile.source_sha.as_deref().ok_or("Нет SHA")?,profile.release_tag.as_deref().ok_or("Нет тега")?)?;}
    }
    Ok(())
}

pub(crate) fn verify_asset(path:&Path,sha:Option<&String>)->Result<(),String>{
    verify_asset_release(path,sha,PIN,SHA,TAG)
}

pub(crate) fn verify_asset_038(path:&Path,sha:Option<&String>)->Result<(),String>{
    verify_asset_release(path,sha,PIN_038,SHA_038,TAG_038)
}

fn verify_asset_release(path:&Path,sha:Option<&String>,pin_bytes:&[u8],source_sha:&str,tag:&str)->Result<(),String>{
    let pin:serde_json::Value=serde_json::from_slice(pin_bytes).map_err(|e|e.to_string())?;
    let name=path.file_name().and_then(|v|v.to_str()).ok_or("Недопустимое имя файла")?;
    let asset=&pin["assets"][name];
    let meta=std::fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if pin["tag"]!=tag || pin["sourceSha"]!=source_sha || !meta.is_file() || meta.len()==0 ||
        asset["size"].as_u64()!=Some(meta.len()) || sha.is_none() ||
        asset["sha256"].as_str()!=sha.map(String::as_str) {
        return Err(format!("Повреждение Runtime {tag} — {name}"))
    }
    Ok(())
}

use super::{BuildStep, safe_relative, build_graph::{digest,hash_path,hash_exe_pair}};
use std::collections::BTreeMap;

pub(crate) const BACKUPS:&str="apps/desktop/src-tauri/target/dbm-backups";

pub(crate) fn paths(name: &str) -> &'static [&'static str] {
    match name {
        "frontend" => &["apps/desktop/dist", "apps/desktop/src-tauri/icons/icon.ico"],
        "worker" => &[".dbm-vk/release/drm-stdio-local-worker.exe", "apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe"],
        "desktop" => &["apps/desktop/src-tauri/target/release/drmLLMstudio.exe", "apps/desktop/src-tauri/target/release/drm-stdio-local-worker.exe"],
        "stable-runtime" => STABLE_FILES,
        "runtime" => &["target/dbm-modular-local/candidate/drm-stdio-local-worker.exe", "target/dbm-modular-local/candidate/ggml-base.dll", "target/dbm-modular-local/candidate/ggml-cpu.dll", "target/dbm-modular-local/candidate/ggml-vulkan.dll", "target/dbm-modular-local/candidate/ggml.dll", "target/dbm-modular-local/candidate/llama-common.dll", "target/dbm-modular-local/candidate/llama.dll"],
        "shader" => &["target/dbm-modular-local/candidate/drm-shaders.pack"],
        _ => &[],
    }
}

// Unknown paths are conservatively retained. Only the known frontend-only
// paths are excluded from the worker key. The desktop depends on both groups.
fn input_for(name: &str, path: &str) -> bool {
    if path == "README.md" || path.starts_with("docs/") { return false; }
    match name {
        "worker" | "runtime" | "shader" => !(path.starts_with("apps/desktop/src/") || path.starts_with("apps/desktop/public/") ||
            matches!(path, "apps/desktop/index.html" | "apps/desktop/package.json" | "apps/desktop/package-lock.json") ||
            path.starts_with("apps/desktop/vite.config.")),
        "frontend" => !path.starts_with("tools/llama-native/"),
        _ => true,
    }
}

fn modular_input_for(name:&str,path:&str)->bool {
    // The loader header is a shared Runtime/Shader interface, not a packaging tool.
    let shader_only=matches!(path,"tools/engineering/shader_pack.py"|"tools/engineering/verify_shader_artifact.py");
    let frontend_only=path.starts_with("packages/visual/") || path.starts_with("apps/desktop/src/") || path.starts_with("apps/desktop/public/") ||
        matches!(path,"apps/desktop/index.html"|"apps/desktop/package.json"|"apps/desktop/package-lock.json"|"apps/desktop/build.mjs"|"apps/desktop/scripts/make_icon.py");
    let runtime_only=path.starts_with("tools/llama-native/");
    if shader_only && matches!(name,"frontend"|"runtime"){return false;}
    if frontend_only && matches!(name,"runtime"|"shader"){return false;}
    if runtime_only && name=="frontend"{return false;}
    input_for(name,path)
}
pub(crate) fn input_tree(name: &str, tree: &str, modular:bool) -> String {
    tree.lines().filter(|line| {
        let path = line.split_once('\t').map(|(_, p)| p).unwrap_or(line);
        // Quoted/unknown names included, not guessed.
        if modular {modular_input_for(name,path)} else {input_for(name,path)}
    }).collect::<Vec<_>>().join("\n")
}

// Версии рецептов меняются при несовместимых изменениях соответствующих правил.
fn recipe_revision(name: &str) -> u32 {
    match name {
        "frontend" => 1,
        "worker" => 1,
        "runtime" | "shader" | "stable-runtime" => 1,
        "desktop" => 1,
        _ => unreachable!("unsupported component"),
    }
}

pub(crate) fn factors(name: &str, tree: &str, steps: &[BuildStep], environment: &str, deps: &[String], modular:bool) -> Result<BTreeMap<String,String>, String> {
    let steps: Vec<_> = steps.iter().filter(|s| s.component == name).map(|s| {
        // Лимит потоков Cargo меняется по свободной памяти, состав продукта сохраняется.
        let env: BTreeMap<_,_> = s.env.iter().filter(|(k,_)|
            !(s.executable == "cargo" && k.as_str() == "CMAKE_BUILD_PARALLEL_LEVEL")
        ).collect();
        serde_json::json!({"operation":s.operation,"cwd":s.cwd,"executable":s.executable,"args":s.args,
            "env":env,"to":s.to,"from":s.from,"productionOnly":s.production_only})
    }).collect();
    let mut values=BTreeMap::from([
        ("правила".to_owned(),format!("2/{name}/{}",recipe_revision(name))),
        ("исходники".to_owned(),digest(input_tree(name,tree,modular).as_bytes())),
        ("команды и параметры".to_owned(),digest(&serde_json::to_vec(&steps).map_err(|e|e.to_string())?)),
        ("инструменты и окружение".to_owned(),environment.to_owned()),
        ("зависимости".to_owned(),digest(&serde_json::to_vec(deps).map_err(|e|e.to_string())?)),
    ]);
    if modular {
        values.insert("материализация".into(),digest(include_bytes!("../../tools/modular/materialize.py")));
        values.insert("набор 745".into(),digest(include_bytes!("../../tools/modular/studio-preview-745.json")));
    }
    if name=="stable-runtime" {
        values.insert("комплект Studio".into(),digest(PIN));
        values.insert("материализация".into(),digest(SCRIPT));
    }
    Ok(values)
}


pub(crate) struct Plan {
    stable: bool,
    stable_038: bool,
    modular: bool,
}

impl Plan {
    pub(crate) fn parse(profile:&BuildProfile)->Result<Self,String>{
        if profile.repository.as_deref()!=Some("dreamkinRU/drmLLMstudio") {
            return Err("Component graph is supported only by the checked Studio adapter".into());
        }
        let mut order=Vec::new();
        for step in &profile.steps {
            if paths(&step.component).is_empty() { return Err("Unknown or missing graph component".into()); }
            if order.last()!=Some(&step.component) { order.push(step.component.clone()); }
        }
        let names=order.iter().map(String::as_str).collect::<Vec<_>>();
        let stable=names==vec!["frontend","stable-runtime","desktop"];
        let stable_038=!stable && profile.steps.iter().any(|s|s.args.iter().any(|a|is_038_marker(a)));
        if stable || stable_038 {
            check_stable_profile(profile)?;
            if stable_038 && (!valid_source(profile,SHA_038) || (!is_release_profile(profile)&&dev_identity(profile).is_none()&&profile.release_tag.as_deref()!=Some(TAG_038)) || names!=vec!["frontend","worker","desktop"]) {
                return Err("Runtime v0.1.38 requires exact Studio source, tag and component order".into())
            }
        }
        let modular=names==vec!["frontend","runtime","shader","desktop"];
        if modular && profile.source_sha.as_deref()!=Some("ebb1389c9bae9424e8907a6a2926a53ac4cc0766"){return Err("Frozen modular runtime requires exact Studio source 745".into());}
        if !stable && !stable_038 && !modular && names!=vec!["frontend","worker","desktop"] { return Err("Invalid component dependency order".into()); }
        Ok(Self{stable,stable_038,modular})
    }
    pub(crate) fn receipt(&self)->&'static str {
        if self.stable {"apps/desktop/src-tauri/target/dbm-graph-stable-037.json"}else if self.stable_038 {"apps/desktop/src-tauri/target/dbm-graph-stable-038-v1.json"}else if self.modular {"apps/desktop/src-tauri/target/dbm-graph-modular-local-v1.json"} else {"apps/desktop/src-tauri/target/dbm-graph-v1.json"}
    }
    pub(crate) fn dependencies(&self,component:&str)->&'static [&'static str]{
        match component {
            "desktop" if self.stable=>&["frontend","stable-runtime"],
            "desktop" if self.modular=>&["frontend","runtime","shader"],
            "desktop"=>&["frontend","worker"],
            "shader" if self.modular=>&["runtime"],
            _=>&[]
        }
    }
    pub(crate) fn immutable_runtime(&self,name:&str)->bool{self.stable_038&&name=="worker"}
    pub(crate) fn inputs(&self,name:&str,tree:&str,steps:&[BuildStep],env:&str,deps:&[String])->Result<BTreeMap<String,String>,String>{
        let env=if self.stable_038 {format!("{env}:{}:{}",digest(SCRIPT_038),digest(PIN_038))} else {env.to_owned()};
        if self.stable_038 && name=="worker" {
            return Ok(BTreeMap::from([
                ("правила".into(),"3/pinned-runtime/1".into()),
                ("комплект Studio".into(),digest(PIN_038)),
                ("материализация".into(),digest(SCRIPT_038)),
            ]));
        }
        factors(name,tree,steps,&env,deps,self.modular)
    }
    pub(crate) fn component_paths(&self,name:&str)->&'static [&'static str]{
        if self.stable_038 {
            match name {
                "worker"=>STABLE_FILES_038,
                "desktop"=>&[DESKTOP_038,"apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe","apps/desktop/src-tauri/binaries/ggml-base.dll","apps/desktop/src-tauri/binaries/ggml-cpu.dll","apps/desktop/src-tauri/binaries/ggml-vulkan.dll","apps/desktop/src-tauri/binaries/ggml.dll","apps/desktop/src-tauri/binaries/llama-common.dll","apps/desktop/src-tauri/binaries/llama.dll"],
                _=>paths(name)
            }
        } else if self.stable && name=="desktop" { &[DESKTOP] }else if self.modular && name=="desktop" { &["target/dbm-modular-local/candidate/drmLLMstudio.exe"] } else { paths(name) }
    }
    fn modular_budget(&self,root:&Path) -> Result<(),String> {
        let mut bytes=0u64;
        for p in paths("runtime").iter().chain(paths("shader")) {
            let path=safe_relative(root,p)?;
            let m=std::fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
            if !m.is_file() || m.file_type().is_symlink() || m.len()==0 ||
                !path.canonicalize().map_err(|e|e.to_string())?.starts_with(root) {
                return Err(format!("Invalid modular artifact: {p}"));
            }
            bytes=bytes.checked_add(m.len()).ok_or("Runtime size overflow")?;
        }
        if bytes>49_901_568 { return Err("Runtime exceeds legacy size budget".into()); }
        Ok(())
    }
    pub(crate) fn outputs(&self,root:&Path,name:&str) -> Result<BTreeMap<String,String>,String> {
        if self.modular && matches!(name,"shader"|"desktop") { self.modular_budget(root)?; }
        let mut result=BTreeMap::new();
        let mut pending = self.component_paths(name);
        if !self.stable && !self.stable_038 && !self.modular && matches!(name, "worker" | "desktop") {
            if let [first, second] = pending {
                result = hash_exe_pair(root, first, second)?;
                pending = &[];
            }
        }
        // The declared component output set is independent; keep current
        // hashes and pin checks while overlapping CPU/I/O work.
        result.extend(super::build_graph::hash_declared_paths(root,pending)?);
        self.validate_outputs(root,name,pending,result)
    }
    pub(super) fn validate_outputs(&self,root:&Path,name:&str,pending:&[&str],mut result:BTreeMap<String,String>)->Result<BTreeMap<String,String>,String>{
        for p in pending {
            let path=safe_relative(root,p)?;
            if matches!(name,"runtime"|"shader") && !std::fs::metadata(&path).is_ok_and(|m|m.is_file() && m.len()>0) { return Err(format!("Missing or empty modular artifact: {p}")); }
            if name=="stable-runtime" {verify_asset(&path,result.get(*p))?;}
            if self.stable_038 && name=="worker" {verify_asset_038(&path,result.get(*p))?;}
            if self.modular && matches!(name,"runtime"|"shader") {
                let pin:serde_json::Value=serde_json::from_slice(include_bytes!("../../tools/modular/studio-preview-745.json")).map_err(|e|e.to_string())?;
                let asset=path.file_name().and_then(|n|n.to_str()).ok_or("Invalid frozen asset name")?;
                if pin["assets"][asset]["sha256"].as_str()!=result.get(*p).map(String::as_str) || pin["assets"][asset]["size"].as_u64()!=Some(std::fs::metadata(&path).map_err(|e|e.to_string())?.len()) {
                    return Err(format!("Frozen asset differs from 745: {asset}"));
                }
            }
        }
        // A directory containing only empty subdirs is not a frontend hit.
        if name=="frontend" && !result.contains_key("apps/desktop/dist/index.html") { return Err("Frontend index missing".into()); }
        if name=="desktop" {
            let permissions=safe_relative(root,"apps/desktop/src-tauri/permissions")?;
            if permissions.exists(){hash_path(root,&permissions,&mut result)?;}
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release_fixture(tag:&str)->serde_json::Value{
        let pin:serde_json::Value=serde_json::from_slice(PIN_038).unwrap();
        let assets=pin["assets"].as_object().unwrap().iter().map(|(name,spec)|serde_json::json!({
            "name":name,"size":spec["size"],"digest":format!("sha256:{}",spec["sha256"].as_str().unwrap())
        })).collect::<Vec<_>>();
        serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":assets})
    }
    #[test]
    fn verified_release_profiles_pin_the_actual_desktop_tag_and_reuse_runtime(){
        let sha=KNOWN_RELEASE_042_SHA;
        let mut p:BuildProfile=serde_json::from_slice(&release_profile(sha,KNOWN_RELEASE_042_TAG).unwrap()).unwrap();
        assert_eq!(p.source_sha.as_deref(),Some(sha));
        assert_eq!(p.release_tag.as_deref(),Some(KNOWN_RELEASE_042_TAG));
        assert!(p.steps.iter().filter(|s|s.executable=="cargo").all(|s|s.env.get("DRM_BUILD_RELEASE_TAG").map(String::as_str)==Some(KNOWN_RELEASE_042_TAG)));
        assert!(Plan::parse(&p).is_ok());
        let next:BuildProfile=serde_json::from_slice(&release_profile(&"a".repeat(40),"v0.1.43").unwrap()).unwrap();
        let prior:BuildProfile=serde_json::from_slice(PROFILE_038).unwrap();
        let key=Plan::parse(&p).unwrap().inputs("worker","old tree",&p.steps,"old env",&[]).unwrap();
        assert_eq!(key,Plan::parse(&next).unwrap().inputs("worker","different desktop tree",&next.steps,"new env",&[]).unwrap());
        assert_eq!(key,Plan::parse(&prior).unwrap().inputs("worker","prior",&prior.steps,"other",&[]).unwrap());
        p.steps[0].args.push("--unexpected".into());
        assert!(Plan::parse(&p).is_err());
        assert!(release_profile(sha,"v0.1.42/../../").is_err());
    }
    #[test]
    fn changed_runtime_wrong_tag_and_unpublished_release_are_rejected(){
        let sha=KNOWN_RELEASE_042_SHA;
        let tag=KNOWN_RELEASE_042_TAG;
        let expected=release_fixture(tag);
        assert!(verify_release_metadata(tag,sha,|path|{
            if path.starts_with("git/ref/tags/"){Ok(serde_json::json!({"object":{"type":"commit","sha":sha}}))}
            else{Ok(expected.clone())}
        }).is_ok());
        assert!(verify_release_metadata(tag,sha,|_|Ok(serde_json::json!({"object":{"type":"commit","sha":"b".repeat(40)}}))).is_err());
        let mut draft=expected.clone();draft["draft"]=serde_json::json!(true);
        assert!(release_metadata_matches(&draft,tag).is_err());
        let mut modified=expected.clone();modified["assets"][0]["digest"]=serde_json::json!("sha256:changed");
        assert!(release_metadata_matches(&modified,tag).is_err());
        let mut missing=expected.clone();missing["assets"].as_array_mut().unwrap().pop();
        assert!(release_metadata_matches(&missing,tag).is_err());
    }
    #[test]
    fn accepts_only_reviewed_workflow_recipes(){
        assert!(accepted_workflow_contract(WORKFLOW_CONTRACT_SHA256));
        assert!(accepted_workflow_contract(RC_WORKFLOW_CONTRACT_SHA256));
        assert!(!accepted_workflow_contract(&"0".repeat(64)));
        assert!(!accepted_workflow_contract(&RC_WORKFLOW_CONTRACT_SHA256[..63]));
    }
    #[test]
    fn workflow_routing_is_not_local_build_recipe(){
        let recipe="name: Studio\non: push\njobs:\n  desktop:\n    if: github.ref == 'refs/heads/main'\n    runs-on: windows-latest\n    steps:\n      - if: success()\n        run: cargo build --locked\n";
        let routing=recipe.replace("github.ref == 'refs/heads/main'","github.head_ref != 'voice-probe'");
        assert_eq!(workflow_contract(recipe),workflow_contract(&routing));
        for changed in [
            recipe.replace("cargo build --locked","cargo build"),
            recipe.replace("windows-latest","ubuntu-latest"),
            recipe.replace("if: success()","if: always()"),
            recipe.replace("    steps:","    env:\n      RUSTFLAGS: unsafe\n    steps:"),
            recipe.replace("on: push","on: pull_request"),
        ]{assert_ne!(workflow_contract(recipe),workflow_contract(&changed));}
    }
    #[test]
    fn development_profiles_follow_commits_without_release_identity(){
        for c in ["a","b"]{
            let sha=c.repeat(40);
            let mut profile:BuildProfile=serde_json::from_slice(&dev_profile(&sha,"v0.1.47").unwrap()).unwrap();
            assert!(Plan::parse(&profile).is_ok());
            assert!(!is_release_profile(&profile));
            assert!(profile.release_tag.as_deref().unwrap().ends_with(&sha[..12]));
            profile.steps[0].args.push("unexpected".into());
            assert!(Plan::parse(&profile).is_err());
            profile.source_sha=Some("f".repeat(40));
            assert!(Plan::parse(&profile).is_err());
        }
    }
    #[test]
    fn local_desktop_is_pinned_independently_of_stable_runtime(){
        for (_,sha) in LOCAL_038{
            let mut profile:BuildProfile=serde_json::from_slice(&local_profile(sha).unwrap()).unwrap();
            assert!(Plan::parse(&profile).is_ok());
            assert_eq!(stable_release(&profile).unwrap().0,SHA_038);
            profile.source_sha=Some("f".repeat(40));
            assert!(Plan::parse(&profile).is_err());
            let mut stable:BuildProfile=serde_json::from_slice(PROFILE_038).unwrap();
            stable.source_sha=Some(sha.into());
            assert!(Plan::parse(&stable).is_err());
        }
    }
    #[test]
    fn stable_identity_and_dependency_order_are_mandatory(){
        let mut profile:BuildProfile=serde_json::from_slice(PROFILE).unwrap();
        let plan=Plan::parse(&profile).unwrap();
        assert_eq!(plan.dependencies("desktop"), &["frontend","stable-runtime"]);
        profile.release_tag=Some("v0.1.18".into());
        assert!(Plan::parse(&profile).is_err());
        profile.release_tag=Some(TAG.into());
        profile.steps.swap(0,3);
        assert!(Plan::parse(&profile).is_err());
    }
    #[test]
    fn third_project_uses_linear_engine_only(){
        let mut profile:BuildProfile=serde_json::from_slice(&std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/packaging/fixtures/third-project.json")).unwrap()).unwrap();
        assert!(profile.matches_repository("https://github.com/example/third-project.git"));
        assert!(!profile.matches_repository("https://github.com/dreamkinRU/drmLLMstudio"));
        assert!(crate::build_graph::Graph::new(Path::new("."),&profile,String::new(),false).unwrap().is_none());
        profile.steps[0].component="desktop".into();
        assert!(Plan::parse(&profile).is_err());
    }
}

#[test]
fn worker_key_ignores_job_limit_but_tracks_compiler_flags() {
    let inputs = |jobs: &str, flags: &str| {
        let step: BuildStep = serde_json::from_value(serde_json::json!({
            "component":"worker","operation":"process","cwd":".","executable":"cargo",
            "env":{"CMAKE_BUILD_PARALLEL_LEVEL":jobs,"CXXFLAGS":flags}
        })).unwrap();
        factors("worker", "tree", &[step], "tools", &[], false).unwrap()
    };
    assert_eq!(inputs("1", "/O2"), inputs("4", "/O2"));
    assert_ne!(inputs("1", "/O2"), inputs("1", "/Od"));
}

#[test]
fn existing_studio_kit_upgrade_restores_embedded_runtime(){
    let root=std::env::temp_dir().join(format!("dbm-existing-studio-kit-{}",std::process::id()));
    std::fs::create_dir(&root).unwrap();
    install(&root).unwrap();
    let dir=root.join(ID_038);
    let path=dir.join("stable_runtime_038_v2.py");
    // Fast CI имеет полную историю: используем реальный скрипт установленного Preview 0.1.41.
    let old=std::process::Command::new("git").current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["show","c44f54e852918aa2d525cb08bddd7b2274f6d90c:tools/modular/stable_runtime_038_v2.py"]).output().unwrap();
    let previous=if old.status.success(){old.stdout}else{
        assert_ne!(std::env::var("CI").as_deref(),Ok("true"),"Previous installed runtime not available");
        b"previous local runtime".to_vec()
    };
    assert_ne!(previous,SCRIPT_038_V2);
    std::fs::write(&path,&previous).unwrap();
    let custom=root.join("custom-profile");std::fs::create_dir(&custom).unwrap();
    std::fs::write(custom.join("profile.json"),b"custom").unwrap();
    install(&root).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(),SCRIPT_038_V2);
    let backups=std::fs::read_dir(&dir).unwrap().filter_map(Result::ok)
        .filter(|e|e.file_name().to_string_lossy().starts_with(".dbm-backup-")).collect::<Vec<_>>();
    assert_eq!(backups.len(),1);
    assert_eq!(std::fs::read(backups[0].path().join("stable_runtime_038_v2.py")).unwrap(),previous);
    assert_eq!(std::fs::read(custom.join("profile.json")).unwrap(),b"custom");
    std::fs::remove_dir_all(root).unwrap();
}
