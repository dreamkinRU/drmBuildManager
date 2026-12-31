//! Local component receipts. A cache hit requires both matching inputs and a
//! fresh digest of every declared output; Cargo's own target cache is retained.
use super::studio;
use super::{BuildProfile, BuildStep, file_sha256, git, safe_relative};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::{Path, PathBuf}};

pub(crate) fn digest(bytes: &[u8]) -> String { Sha256::digest(bytes).iter().map(|b|format!("{b:02x}")).collect::<Vec<_>>().join("") }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Receipt {
    key: String,
    #[serde(default)]
    factors: BTreeMap<String,String>,
    outputs: BTreeMap<String, String>,
}

fn cache_key(values:&BTreeMap<String,String>)->Result<String,String>{
    serde_json::to_vec(values).map(|v|digest(&v)).map_err(|e|e.to_string())
}

// Frontend consumers use the verified generated assets, not the history of
// the frontend recipe. Native contracts remain conservative: any change in
// provider inputs, toolchain, ABI or actual bytes invalidates its consumers.
fn dependency_key(name:&str,record:&Receipt)->Result<String,String>{
    if record.factors.is_empty() || cache_key(&record.factors)?!=record.key || record.outputs.is_empty(){
        return Err(format!("Invalid dependency receipt: {name}"));
    }
    let bytes=if name=="frontend"{
        serde_json::to_vec(&(name,&record.outputs))
    }else{
        serde_json::to_vec(&(name,record))
    }.map_err(|e|e.to_string())?;
    Ok(digest(&bytes))
}

fn changes(old:&BTreeMap<String,String>,new:&BTreeMap<String,String>)->String{
    if old.is_empty(){return "переход на новую схему кэша".into()}
    let changed:Vec<_>=new.keys().filter(|k|new.get(*k)!=old.get(*k)).cloned().collect();
    if changed.is_empty(){"изменился состав ключа".into()}else{changed.join(", ")}
}

#[path = "output_hash.rs"]
mod output_hash;
pub(crate) use output_hash::{hash_path,hash_exe_pair,hash_declared_paths};

pub(crate) fn quarantine(root: &Path, relative: &str, backup: &Path) -> Result<(),String> {
    let path = safe_relative(root, relative)?;
    if !path.exists() { return Ok(()); }
    // Never move a tracked source, even if a profile is malformed.
    if !git(root,&["ls-files","--",relative])?.is_empty() {
        return Err(format!("Refusing to move tracked output: {relative}"));
    }
    let target = backup.join(relative);
    std::fs::create_dir_all(target.parent().ok_or("Missing backup parent")?).map_err(|e|e.to_string())?;
    std::fs::rename(&path,&target).map_err(|e|format!("Cannot preserve old output {}: {e}",path.display()))
}

// Копии Runtime служат входами Tauri. Сохраняем их время изменения
// только после сверки с только что проверенным комплектом worker.
fn reusable_copy(root:&Path, destination:&str, steps:&[BuildStep], worker:&Receipt)->Result<bool,String>{
    if !destination.starts_with("apps/desktop/src-tauri/binaries/"){return Ok(false)}
    let Some(step)=steps.iter().find(|s|s.component=="desktop" && s.operation=="copy" && s.to==destination && !s.production_only)
        else{return Ok(false)};
    let Some(expected)=worker.outputs.get(&step.from) else{return Ok(false)};
    let path=safe_relative(root,destination)?;
    if !std::fs::symlink_metadata(&path).is_ok_and(|m|m.is_file() && m.len()>0){return Ok(false)}
    Ok(file_sha256(&path)?.as_str()==expected.as_str())
}

// Только на время текущей проверки Fast. Удерживаем файлы без
// FILE_SHARE_WRITE/DELETE до решения графа. При конфликте читаем штатно.
pub(crate) struct WarmOutputs {
    _guards: Vec<std::fs::File>,
    hashes: BTreeMap<String,String>,
}

#[cfg(windows)]
fn hold_outputs(root:&Path,paths:&[&str])->Option<WarmOutputs>{
    use std::os::windows::fs::OpenOptionsExt;
    let mut guards=Vec::new();
    for &relative in paths {
        let path=safe_relative(root,relative).ok()?;
        if !path.symlink_metadata().ok()?.is_file() || path.canonicalize().ok()?!=path{return None}
        guards.push(std::fs::File::options().read(true).share_mode(1).open(path).ok()?);
    }
    let hashes=hash_declared_paths(root,paths).ok()?;
    Some(WarmOutputs{_guards:guards,hashes})
}

pub(crate) fn warm_outputs(root:&Path,profile:&BuildProfile,production:bool)->Option<WarmOutputs>{
    if production{return None}
    #[cfg(windows)]
    {
        let plan=studio::Plan::parse(profile).ok()?;
        if !plan.immutable_runtime("worker"){return None}
        let root=root.canonicalize().ok()?;
        if !safe_relative(&root,plan.receipt()).ok()?.is_file(){return None}
        let paths=[plan.component_paths("worker"),plan.component_paths("desktop")].concat();
        return hold_outputs(&root,&paths);
    }
    #[cfg(not(windows))]
    {let _=(root,profile);None}
}

pub(crate) struct Graph {
    pub(super) warm: Option<WarmOutputs>,
    root: PathBuf,
    tree: String,
    env: String,
    pending: BTreeMap<String,String>,
    records: BTreeMap<String,Receipt>,
    file: PathBuf,
    backup: PathBuf,
    production: bool,
    plan: studio::Plan,
}

impl Graph {
    pub(crate) fn read_tree(root:&Path,profile:&BuildProfile)->Result<String,String>{
        if profile.steps.iter().all(|s|s.component.is_empty()){return Ok(String::new())}
        git(root,&["ls-tree","-r","--full-tree","HEAD"])
    }
    #[cfg(test)]
    pub(crate) fn new(root: &Path, profile: &BuildProfile, env: String, production: bool) -> Result<Option<Self>,String> {
        Self::from_tree(root,profile,env,production,Self::read_tree(root,profile)?)
    }
    pub(crate) fn from_tree(root:&Path,profile:&BuildProfile,env:String,production:bool,tree:String)->Result<Option<Self>,String>{
        if profile.steps.iter().all(|s|s.component.is_empty()) { return Ok(None); }
        let plan=studio::Plan::parse(profile)?;
        let root=root.canonicalize().map_err(|e|e.to_string())?;
        let file=safe_relative(&root,plan.receipt())?;
        let records=std::fs::read(&file).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
        let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
        let backup=safe_relative(&root,&format!("{}/{unique}",studio::BACKUPS))?;
        Ok(Some(Self{warm:None,pending:BTreeMap::new(),root,tree,env,records,file,backup,production,plan}))
    }
    fn outputs(&self,name:&str) -> Result<BTreeMap<String,String>,String> {
        self.plan.outputs(&self.root,name)
    }
    fn checked_outputs(&self,name:&str)->Result<BTreeMap<String,String>,String>{
        if let Some(scan)=&self.warm {
            if !self.production && self.plan.immutable_runtime("worker") && matches!(name,"worker"|"desktop"){
                let paths=self.plan.component_paths(name);
                let mut values=BTreeMap::new();
                for &relative in paths {
                    let path=safe_relative(&self.root,relative)?;
                    if path.canonicalize().ok().as_ref()!=Some(&path){return self.outputs(name)}
                    let Some(hash)=scan.hashes.get(relative) else{return self.outputs(name)};
                    values.insert(relative.to_owned(),hash.clone());
                }
                // Проверяем pin и динамическое дерево permissions в обычной точке.
                return self.plan.validate_outputs(&self.root,name,paths,values);
            }
        }
        self.outputs(name)
    }
    pub(crate) fn start(&mut self, name:&str, steps:&[BuildStep]) -> Result<(String,bool,String),String> {
        let deps=self.plan.dependencies(name).iter().map(|n|{
            let record=self.records.get(*n).ok_or_else(||format!("Missing dependency {n}"))?;
            dependency_key(n,record)
        }).collect::<Result<Vec<_>,String>>()?;
        self.pending=self.plan.inputs(name,&self.tree,steps,&self.env,&deps)?;
        let key=cache_key(&self.pending)?;
        // Adopt an existing immutable runtime only after verifying all seven
        // bytes against the embedded pin. A changed recipe/SHA cannot force a
        // download of already valid artifacts. Production still executes its
        // declared steps; no release or test gate is relaxed.
        if self.plan.immutable_runtime(name){
            if let Ok(outputs)=self.checked_outputs(name){
                let verified=Receipt{key:key.clone(),factors:self.pending.clone(),outputs};
                if self.production {
                    // A production step may fail after modifying generated files.
                    // Do not leave a success receipt for an unfinished execution.
                    self.warm=None;
                    if self.records.remove(name).is_some(){self.save()?;}
                }else if self.records.get(name)!=Some(&verified){
                    self.records.insert(name.to_string(),verified);
                    self.save()?;
                }
                return Ok((key,!self.production,"Runtime 7/7 verified against immutable pin".into()));
            }
        }
        let (matched,reason)=match self.records.get(name) {
            None=>(false,"receipt missing".to_owned()),
            Some(r) if r.key!=key || r.factors!=self.pending=>(false,format!("Изменились входы — {}",changes(&r.factors,&self.pending))),
            Some(r)=>match self.checked_outputs(name) {
                Ok(v) if v==r.outputs=>(true,if self.production {"Production requires execution".into()}else{"verified inputs and outputs".into()}),
                Ok(v)=>{
                    let changed=r.outputs.keys().chain(v.keys()).filter(|p|r.outputs.get(*p)!=v.get(*p)).min();
                    (false,format!("output digest changed: {}",changed.map(String::as_str).unwrap_or("unknown")))
                }
                Err(e)=>(false,format!("output verification failed: {e}")),
            },
        };
        // Перед любой командой или переносом в карантин освобождаем весь набор.
        if !matched || self.production || name=="desktop" { self.warm=None; }
        if matched && self.production {
            self.records.remove(name);
            self.save()?;
        }
        if !matched {
            self.records.remove(name);
            self.save()?; // invalidate before touching any output
            let paths=self.plan.component_paths(name);
            if name=="desktop" && self.plan.immutable_runtime("worker") && !self.production {
                let started=std::time::Instant::now();
                let worker=self.records.get("worker").ok_or("Missing verified worker")?;
                let mut args=vec!["ls-files","--"];
                args.extend_from_slice(paths);
                if !git(&self.root,&args)?.is_empty(){
                    return Err("Отказ от изменения отслеживаемых файлов Desktop".into());
                }
                let mut reused=0;
                for &p in paths {
                    if reusable_copy(&self.root,p,steps,worker)? {
                        reused+=1;
                    } else {
                        quarantine(&self.root,p,&self.backup)?;
                    }
                }
                let detail=format!("{reason} · сохранено копий Runtime: {reused}/7 · подготовка Desktop: {} мс",started.elapsed().as_millis());
                return Ok((key,false,detail));
            }
            for p in paths { quarantine(&self.root,p,&self.backup)?; }
        }
        Ok((key,matched && !self.production,reason))
    }
    pub(crate) fn finish(&mut self,name:&str,key:String) -> Result<(),String> {
        let outputs=self.outputs(name)?;
        self.records.insert(name.to_string(),Receipt{key,outputs,factors:std::mem::take(&mut self.pending)});
        self.save()
    }
    fn save(&self)->Result<(),String> {
        std::fs::create_dir_all(self.file.parent().ok_or("Missing receipt directory")?).map_err(|e|e.to_string())?;
        super::write_json(&self.file,&self.records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::studio::{paths,input_tree,factors};
    #[test]
    fn only_identical_pinned_sidecars_survive_desktop_miss(){
        let dir=std::env::temp_dir().join(format!("dbm-copy-{}",std::process::id()));
        let dest="apps/desktop/src-tauri/binaries/worker.exe";
        let path=dir.join(dest);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let steps:Vec<BuildStep>=serde_json::from_value(serde_json::json!([{
            "component":"desktop","operation":"copy","cwd":".","from":"candidate/worker.exe","to":dest
        }])).unwrap();
        let mut worker=Receipt{key:String::new(),factors:BTreeMap::new(),
            outputs:BTreeMap::from([("candidate/worker.exe".into(),digest(b"valid"))])};
        std::fs::write(&path,b"valid").unwrap();
        assert!(reusable_copy(&dir,dest,&steps,&worker).unwrap());
        assert!(!reusable_copy(&dir,"target/candidate/drmLLMstudio.exe",&steps,&worker).unwrap());
        std::fs::write(&path,b"other").unwrap();
        assert!(!reusable_copy(&dir,dest,&steps,&worker).unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(!reusable_copy(&dir,dest,&steps,&worker).unwrap());
        std::fs::write(&path,b"valid").unwrap();
        worker.outputs.clear();
        assert!(!reusable_copy(&dir,dest,&steps,&worker).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cache_tracks_recipe_not_application_version() {
        let initial=factors("worker","tree",&[],"tools",&[],false).unwrap();
        let same=factors("worker","tree",&[],"tools",&[],false).unwrap();
        assert_eq!(cache_key(&initial),cache_key(&same));
        let mut next=initial.clone();
        next.insert("правила".into(),"2/worker/2".into());
        assert_ne!(cache_key(&initial),cache_key(&next));
        assert_eq!(changes(&initial,&next),"правила");
        assert_ne!(cache_key(&initial),cache_key(&factors("worker","tree",&[],"tools2",&[],false).unwrap()));
    }
    #[test]
    fn frontend_edit_does_not_change_worker_inputs() {
        let old="100644 blob 111\tapps/desktop/src/App.tsx\n100644 blob 222\ttools/llama-native/src/lib.rs\n100644 blob 333\tcrates/drm-llm/src/lib.rs";
        let new=old.replace("blob 111","blob 999");
        assert_eq!(input_tree("worker",old,false),input_tree("worker",&new,false));
        for name in ["runtime","shader"] {
            assert_eq!(input_tree(name,old,true),input_tree(name,&new,true));
            assert_ne!(input_tree(name,old,true),input_tree(name,&old.replace("blob 222","blob 999"),true));
        }
        assert_ne!(input_tree("desktop",old,false),input_tree("desktop",&new,false));
        assert_ne!(input_tree("frontend",old,false),input_tree("frontend",&new,false));
        assert_ne!(input_tree("worker",old,false),input_tree("worker",&old.replace("blob 333","blob 444"),false));
        assert_eq!(input_tree("desktop",old,false),input_tree("desktop",&format!("{old}\n100644 blob 555\tdocs/readme.md"),false));
    }
    #[test]
    #[cfg(windows)]
    fn warm_hashes_require_exclusive_protection_and_reread_equal_size_edits() {
        let dir=std::env::temp_dir().join(format!("dbm-warm-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root=dir.canonicalize().unwrap();
        let path=root.join("test.dll");
        std::fs::write(&path,b"first").unwrap();
        let writer=std::fs::File::options().write(true).open(&path).unwrap();
        assert!(hold_outputs(&root,&["test.dll"]).is_none());
        drop(writer);
        let scan=hold_outputs(&root,&["test.dll"]).unwrap();
        assert_eq!(scan.hashes["test.dll"],digest(b"first"));
        assert!(std::fs::write(&path,b"other").is_err());
        assert!(std::fs::remove_file(&path).is_err());
        drop(scan);
        std::fs::write(&path,b"other").unwrap();
        assert_eq!(hold_outputs(&root,&["test.dll"]).unwrap().hashes["test.dll"],digest(b"other"));
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    #[cfg(windows)]
    fn component_receipt_hashes_real_files_and_invalidates_tamper() {
        use std::fs;
        let temp=std::env::temp_dir().join(format!("dbm-graph-test-{}",std::process::id()));
        let _=fs::remove_dir_all(&temp);fs::create_dir_all(&temp).unwrap();
        git(&temp,&["init","-b","main","."]).unwrap();
        git(&temp,&["config","user.name","Fixture"]).unwrap();
        git(&temp,&["config","user.email","fixture@example.invalid"]).unwrap();
        fs::write(temp.join("source.txt"),"fixture").unwrap();
        git(&temp,&["add","source.txt"]).unwrap();git(&temp,&["commit","-m","fixture"]).unwrap();
        let profile:BuildProfile=serde_json::from_value(serde_json::json!({
            "repository":"dreamkinRU/drmLLMstudio","steps":[
                {"component":"frontend","operation":"mkdir","cwd":".","to":"apps/desktop/dist"},
                {"component":"worker","operation":"mkdir","cwd":".","to":".dbm-vk"},
                {"component":"desktop","operation":"mkdir","cwd":".","to":"apps/desktop/src-tauri/target"}
            ],"outputs":[]
        })).unwrap();
        let mut graph=Graph::new(&temp,&profile,"tools".into(),false).unwrap().unwrap();
        let (key,hit,reason)=graph.start("frontend",&profile.steps).unwrap();assert!(!hit);assert_eq!(reason,"receipt missing");
        for file in ["apps/desktop/dist/index.html","apps/desktop/src-tauri/icons/icon.ico"] {
            let path=temp.join(file);fs::create_dir_all(path.parent().unwrap()).unwrap();fs::write(path,b"fresh").unwrap();
        }
        graph.finish("frontend",key).unwrap();
        let (_,hit,reason)=graph.start("frontend",&profile.steps).unwrap();assert!(hit);assert_eq!(reason,"verified inputs and outputs");
        for component in ["worker", "desktop"] {
            let (key,hit,_) = graph.start(component,&profile.steps).unwrap();
            assert!(!hit);
            let mut serial = BTreeMap::new();
            for file in paths(component) {
                let path = graph.root.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path,b"fresh").unwrap();
                hash_path(&graph.root,&path,&mut serial).unwrap();
            }
            graph.finish(component,key).unwrap();
            assert_eq!(graph.outputs(component).unwrap(),serial);
            assert!(graph.start(component,&profile.steps).unwrap().1);
        }
        // Production must never leave the old receipt valid if execution stops.
        graph.production=true;
        let (key,hit,_) = graph.start("frontend",&profile.steps).unwrap();
        assert!(!hit);
        assert!(!graph.records.contains_key("frontend"));
        assert!(temp.join("apps/desktop/dist/index.html").is_file());
        graph.finish("frontend",key).unwrap();
        graph.production=false;
        assert!(graph.start("frontend",&profile.steps).unwrap().1);
        for (component,index) in [("desktop",0),("worker",1)] {
            let changed = paths(component)[index];
            fs::write(temp.join(changed),b"stale").unwrap();
            let (_,hit,reason) = graph.start(component,&profile.steps).unwrap();
            assert!(!hit);
            assert_eq!(reason,format!("output digest changed: {changed}"));
            for file in paths(component) {
                assert!(!temp.join(file).exists());
                assert!(graph.backup.join(file).is_file());
            }
        }
        fs::write(temp.join("apps/desktop/dist/index.html"),b"tamper").unwrap();
        let (_,hit,reason)=graph.start("frontend",&profile.steps).unwrap();assert!(!hit);assert!(reason.contains("output digest changed"));
        assert!(!temp.join("apps/desktop/dist/index.html").exists());
        assert!(graph.backup.join("apps/desktop/dist/index.html").exists());
        fs::remove_dir_all(&temp).unwrap();
    }
    #[test]
    fn paired_output_hashes_match_serial_reads() {
        use std::{fs, time::Instant};
        let temp = std::env::temp_dir().join(format!("dbm-pair-{}",std::process::id()));
        fs::create_dir_all(&temp).unwrap();
        let root = temp.canonicalize().unwrap();
        let names = ["left.exe","right.exe"];
        // Synthetic files sized like the historical worker pair. Timings are
        // informational because runner CPU and storage contention vary.
        for (index,name) in names.iter().enumerate() {
            let path = root.join(name);
            fs::write(&path,[index as u8 + 1]).unwrap();
            fs::OpenOptions::new().write(true).open(path).unwrap().set_len(49_892_352).unwrap();
        }
        let serial = || {
            let mut hashes = BTreeMap::new();
            for name in names { hash_path(&root,&root.join(name),&mut hashes).unwrap(); }
            hashes
        };
        let expected = serial();
        assert_ne!(expected[names[0]], expected[names[1]]);
        for paired in [true,false,false,true] {
            let start = Instant::now();
            let hashes = if paired { hash_exe_pair(&root,names[0],names[1]).unwrap() } else { serial() };
            println!("Worker SHA-256 pair parallel={paired} elapsed={} ms",start.elapsed().as_millis());
            assert_eq!(hashes,expected);
        }
        for name in names {
            fs::remove_file(root.join(name)).unwrap();
            assert!(hash_exe_pair(&root,names[0],names[1]).is_err());
            fs::write(root.join(name),b"restored").unwrap();
        }
        fs::remove_dir_all(temp).unwrap();
    }
    #[test]
    fn modular_input_isolation() {
        let old="100644 blob a\tpackages/visual/src/main.ts\n100644 blob b\ttools/engineering/shader_pack.py\n100644 blob c\ttools/llama-native/src/lib.rs";
        let front=old.replace("blob a","blob d");
        let shader=old.replace("blob b","blob d");
        let runtime=old.replace("blob c","blob d");
        for name in ["runtime","shader"] {assert_eq!(input_tree(name,old,true),input_tree(name,&front,true));}
        for name in ["frontend","runtime"] {assert_eq!(input_tree(name,old,true),input_tree(name,&shader,true));}
        assert_ne!(input_tree("shader",old,true),input_tree("shader",&shader,true));
        assert_eq!(input_tree("frontend",old,true),input_tree("frontend",&runtime,true));
        assert_ne!(input_tree("runtime",old,true),input_tree("runtime",&runtime,true));
    }
    #[test]
    fn modular_inventory_is_disjoint_and_complete() {
        assert_eq!(paths("runtime").len(),7);
        assert_eq!(paths("shader"), &["target/dbm-modular-local/candidate/drm-shaders.pack"]);
        assert!(paths("runtime").iter().all(|p| !paths("shader").contains(p)));
        assert_eq!(paths("worker").len(),2);
    }
    #[test]
    fn dependency_contract_tracks_native_abi_and_frontend_bytes(){
        let make=|input:&str,output:&str|{
            let factors=BTreeMap::from([("input".into(),input.into())]);
            Receipt{key:cache_key(&factors).unwrap(),factors,
                outputs:BTreeMap::from([("output".into(),digest(output.as_bytes()))])}
        };
        let old=make("abi-v1","same");
        let new=make("abi-v2","same");
        let changed=make("abi-v1","different");
        assert_eq!(dependency_key("frontend",&old).unwrap(),dependency_key("frontend",&new).unwrap());
        assert_ne!(dependency_key("frontend",&old).unwrap(),dependency_key("frontend",&changed).unwrap());
        for name in ["worker","runtime","shader","stable-runtime"]{
            assert_ne!(dependency_key(name,&old).unwrap(),dependency_key(name,&new).unwrap());
            assert_ne!(dependency_key(name,&old).unwrap(),dependency_key(name,&changed).unwrap());
        }
        let mut tampered=old.clone();
        tampered.factors.insert("input".into(),"spoof".into());
        assert!(dependency_key("worker",&tampered).is_err());
    }
    #[test]
    fn shared_shader_loader_and_unknown_inputs_invalidate_native_consumers(){
        for path in ["tools/engineering/drm-shader-loader.h","Cargo.lock","unknown/build-input.bin"]{
            let old=format!("100644 blob a\t{path}");
            let new=old.replace("blob a","blob b");
            for component in ["runtime","shader","desktop"]{
                assert_ne!(input_tree(component,&old,true),input_tree(component,&new,true));
            }
        }
        let old=factors("worker","tree",&[],"sdk-v1",&[],false).unwrap();
        let new=factors("worker","tree",&[],"sdk-v2",&[],false).unwrap();
        assert_ne!(cache_key(&old).unwrap(),cache_key(&new).unwrap());
    }
    #[test]
    fn digest_known_vector() {
        assert_eq!(digest(b"abc"),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
