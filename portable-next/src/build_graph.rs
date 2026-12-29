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

fn paths(name: &str) -> &'static [&'static str] {
    match name {
        "frontend" => &["apps/desktop/dist", "apps/desktop/src-tauri/icons/icon.ico"],
        "worker" => &[".dbm-vk/release/drm-stdio-local-worker.exe", "apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe"],
        "desktop" => &["apps/desktop/src-tauri/target/release/drmLLMstudio.exe", "apps/desktop/src-tauri/target/release/drm-stdio-local-worker.exe"],
        "stable-runtime" => studio::STABLE_FILES,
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
    let shader_only=matches!(path,"tools/engineering/shader_pack.py"|"tools/engineering/drm-shader-loader.h"|"tools/engineering/verify_shader_artifact.py");
    let frontend_only=path.starts_with("packages/visual/") || path.starts_with("apps/desktop/src/") || path.starts_with("apps/desktop/public/") ||
        matches!(path,"apps/desktop/index.html"|"apps/desktop/package.json"|"apps/desktop/package-lock.json"|"apps/desktop/build.mjs"|"apps/desktop/scripts/make_icon.py");
    let runtime_only=path.starts_with("tools/llama-native/");
    if shader_only && matches!(name,"frontend"|"runtime"){return false;}
    if frontend_only && matches!(name,"runtime"|"shader"){return false;}
    if runtime_only && name=="frontend"{return false;}
    input_for(name,path)
}
fn input_tree(name: &str, tree: &str, modular:bool) -> String {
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

fn factors(name: &str, tree: &str, steps: &[BuildStep], environment: &str, deps: &[String], modular:bool) -> Result<BTreeMap<String,String>, String> {
    let steps: Vec<_> = steps.iter().filter(|s| s.component == name).map(|s| {
        let env: BTreeMap<_,_> = s.env.iter().collect();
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
        values.insert("комплект Studio".into(),digest(studio::PIN));
        values.insert("материализация".into(),digest(studio::SCRIPT));
    }
    Ok(values)
}

fn cache_key(values:&BTreeMap<String,String>)->Result<String,String>{
    serde_json::to_vec(values).map(|v|digest(&v)).map_err(|e|e.to_string())
}

fn changes(old:&BTreeMap<String,String>,new:&BTreeMap<String,String>)->String{
    if old.is_empty(){return "переход на новую схему кэша".into()}
    let changed:Vec<_>=new.keys().filter(|k|new.get(*k)!=old.get(*k)).cloned().collect();
    if changed.is_empty(){"изменился состав ключа".into()}else{changed.join(", ")}
}

fn hash_path(root: &Path, path: &Path, records: &mut BTreeMap<String,String>) -> Result<(),String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !path.canonicalize().map_err(|e|e.to_string())?.starts_with(root) {
        return Err("Cache output contains a link outside the workspace".into());
    }
    let rel = path.strip_prefix(root).map_err(|e|e.to_string())?.to_string_lossy().replace('\\', "/");
    if meta.is_dir() {
        records.insert(rel, "directory".into());
        for entry in std::fs::read_dir(path).map_err(|e|e.to_string())? {
            hash_path(root, &entry.map_err(|e|e.to_string())?.path(), records)?;
        }
    } else if meta.is_file() && (meta.len() > 0 || !rel.ends_with(".exe") && !rel.ends_with("index.html")) {
        records.insert(rel, file_sha256(path)?);
    } else {
        return Err(format!("Missing or empty cache artifact: {}",path.display()));
    }
    Ok(())
}

// Only the two independent historical EXEs use this path. Join both reads
// before returning an error so quarantine cannot race a reader.
fn hash_exe_pair(root: &Path, first: &str, second: &str) -> Result<BTreeMap<String,String>,String> {
    let read = |relative: &str| -> Result<_,String> {
        let path = safe_relative(root, relative)?;
        let mut files = BTreeMap::new();
        hash_path(root, &path, &mut files)?;
        Ok(files)
    };
    std::thread::scope(|scope| {
        let background = std::thread::Builder::new().spawn_scoped(scope, || read(second));
        let left = read(first);
        let right = match background {
            Ok(handle) => handle.join().map_err(|_| "Output verification thread panicked")?,
            Err(_) => read(second),
        };
        let mut files = left?;
        files.extend(right?);
        Ok(files)
    })
}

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

pub(crate) struct Graph {
    root: PathBuf,
    tree: String,
    env: String,
    pending: BTreeMap<String,String>,
    records: BTreeMap<String,Receipt>,
    file: PathBuf,
    backup: PathBuf,
    production: bool,
    modular: bool,
    stable: bool,
}

impl Graph {
    pub(crate) fn new(root: &Path, profile: &BuildProfile, env: String, production: bool) -> Result<Option<Self>,String> {
        if profile.steps.iter().all(|s|s.component.is_empty()) { return Ok(None); }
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
        if stable {studio::check_stable_profile(profile)?;}
        let modular=names==vec!["frontend","runtime","shader","desktop"];
        if modular && profile.source_sha.as_deref()!=Some("ebb1389c9bae9424e8907a6a2926a53ac4cc0766"){return Err("Frozen modular runtime requires exact Studio source 745".into());}
        if !stable && !modular && names!=vec!["frontend","worker","desktop"] { return Err("Invalid component dependency order".into()); }
        let root=root.canonicalize().map_err(|e|e.to_string())?;
        let tree=git(&root,&["ls-tree","-r","--full-tree","HEAD"])?;
        let file=safe_relative(&root,if stable {"apps/desktop/src-tauri/target/dbm-graph-stable-037.json"}else if modular {"apps/desktop/src-tauri/target/dbm-graph-modular-local-v1.json"} else {"apps/desktop/src-tauri/target/dbm-graph-v1.json"})?;
        let records=std::fs::read(&file).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
        let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
        let backup=safe_relative(&root,&format!("apps/desktop/src-tauri/target/dbm-backups/{unique}"))?;
        Ok(Some(Self{pending:BTreeMap::new(),root,tree,env,records,file,backup,production,modular,stable}))
    }
    fn component_paths(&self,name:&str)->&'static [&'static str]{
        if self.stable && name=="desktop" { &[studio::DESKTOP] }else if self.modular && name=="desktop" { &["target/dbm-modular-local/candidate/drmLLMstudio.exe"] } else { paths(name) }
    }
    fn modular_budget(&self) -> Result<(),String> {
        let mut bytes=0u64;
        for p in paths("runtime").iter().chain(paths("shader")) {
            let path=safe_relative(&self.root,p)?;
            let m=std::fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
            if !m.is_file() || m.file_type().is_symlink() || m.len()==0 ||
                !path.canonicalize().map_err(|e|e.to_string())?.starts_with(&self.root) {
                return Err(format!("Invalid modular artifact: {p}"));
            }
            bytes=bytes.checked_add(m.len()).ok_or("Runtime size overflow")?;
        }
        if bytes>49_901_568 { return Err("Runtime exceeds legacy size budget".into()); }
        Ok(())
    }
    fn outputs(&self,name:&str) -> Result<BTreeMap<String,String>,String> {
        if self.modular && matches!(name,"shader"|"desktop") { self.modular_budget()?; }
        let mut result=BTreeMap::new();
        let mut pending = self.component_paths(name);
        if !self.stable && !self.modular && matches!(name, "worker" | "desktop") {
            if let [first, second] = pending {
                result = hash_exe_pair(&self.root, first, second)?;
                pending = &[];
            }
        }
        for p in pending {
            let path=safe_relative(&self.root,p)?;
            if matches!(name,"runtime"|"shader") && !std::fs::metadata(&path).is_ok_and(|m|m.is_file() && m.len()>0) { return Err(format!("Missing or empty modular artifact: {p}")); }
            hash_path(&self.root,&path,&mut result)?;
            if name=="stable-runtime" {studio::verify_asset(&path,result.get(*p))?;}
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
            let permissions=safe_relative(&self.root,"apps/desktop/src-tauri/permissions")?;
            if permissions.exists(){hash_path(&self.root,&permissions,&mut result)?;}
        }
        Ok(result)
    }
    pub(crate) fn start(&mut self, name:&str, steps:&[BuildStep]) -> Result<(String,bool,String),String> {
        let deps:Vec<String>=if name=="desktop" {
            (if self.stable { &["frontend","stable-runtime"][..] }else if self.modular { &["frontend","runtime","shader"][..] } else { &["frontend","worker"][..] }).iter().map(|n|self.records.get(*n).ok_or("Missing component dependency".to_string())
                .and_then(|r|serde_json::to_vec(r).map(|v|digest(&v)).map_err(|e|e.to_string()))).collect::<Result<_,_>>()?
        }else if name=="shader" && self.modular {
            vec![digest(&serde_json::to_vec(self.records.get("runtime").ok_or("Missing runtime dependency")?).map_err(|e|e.to_string())?)]
        }else{Vec::new()};
        self.pending=factors(name,&self.tree,steps,&self.env,&deps,self.modular)?;
        let key=cache_key(&self.pending)?;
        let (matched,reason)=match self.records.get(name) {
            None=>(false,"receipt missing".to_owned()),
            Some(r) if r.key!=key=>(false,format!("Изменились входы — {}",changes(&r.factors,&self.pending))),
            Some(r)=>match self.outputs(name) {
                Ok(v) if v==r.outputs=>(true,if self.production {"Production requires execution".into()}else{"verified inputs and outputs".into()}),
                Ok(v)=>{
                    let changed=r.outputs.keys().chain(v.keys()).filter(|p|r.outputs.get(*p)!=v.get(*p)).min();
                    (false,format!("output digest changed: {}",changed.map(String::as_str).unwrap_or("unknown")))
                }
                Err(e)=>(false,format!("output verification failed: {e}")),
            },
        };
        if !matched {
            self.records.remove(name);
            self.save()?; // invalidate before touching any output
            for p in self.component_paths(name) { quarantine(&self.root,p,&self.backup)?; }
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
    fn digest_known_vector() {
        assert_eq!(digest(b"abc"),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
