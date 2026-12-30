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

fn changes(old:&BTreeMap<String,String>,new:&BTreeMap<String,String>)->String{
    if old.is_empty(){return "переход на новую схему кэша".into()}
    let changed:Vec<_>=new.keys().filter(|k|new.get(*k)!=old.get(*k)).cloned().collect();
    if changed.is_empty(){"изменился состав ключа".into()}else{changed.join(", ")}
}

pub(crate) fn hash_path(root: &Path, path: &Path, records: &mut BTreeMap<String,String>) -> Result<(),String> {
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
pub(crate) fn hash_exe_pair(root: &Path, first: &str, second: &str) -> Result<BTreeMap<String,String>,String> {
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

// Bounded parallel reads of independent declared outputs. No cached
// metadata replaces a digest, and we join every reader before reporting an
// error so a subsequent quarantine cannot race an unfinished verifier.
pub(crate) fn hash_declared_paths(root:&Path,paths:&[&str])->Result<BTreeMap<String,String>,String>{
    let read=|relative:&str|->Result<BTreeMap<String,String>,String>{
        let path=safe_relative(root,relative)?;
        let mut files=BTreeMap::new();
        hash_path(root,&path,&mut files)?;
        Ok(files)
    };
    let mut files=BTreeMap::new();
    for chunk in paths.chunks(4){
        let results=std::thread::scope(|scope|{
            let jobs:Vec<_>=chunk.iter().skip(1).map(|&path|
                (path,std::thread::Builder::new().spawn_scoped(scope,move||read(path)))).collect();
            let first=read(chunk[0]);
            let rest=jobs.into_iter().map(|(path,job)|match job{
                Ok(h)=>h.join().unwrap_or_else(|_|Err("Output verification thread panicked".into())),
                Err(_)=>read(path)
            }).collect::<Vec<_>>();
            std::iter::once(first).chain(rest).collect::<Vec<_>>()
        });
        for result in results {
            for (relative,hash) in result? {
                if files.insert(relative.clone(),hash).is_some(){
                    return Err(format!("Duplicate cache output: {relative}"))
                }
            }
        }
    }
    Ok(files)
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
    plan: studio::Plan,
}

impl Graph {
    pub(crate) fn new(root: &Path, profile: &BuildProfile, env: String, production: bool) -> Result<Option<Self>,String> {
        if profile.steps.iter().all(|s|s.component.is_empty()) { return Ok(None); }
        let plan=studio::Plan::parse(profile)?;
        let root=root.canonicalize().map_err(|e|e.to_string())?;
        let tree=git(&root,&["ls-tree","-r","--full-tree","HEAD"])?;
        let file=safe_relative(&root,plan.receipt())?;
        let records=std::fs::read(&file).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
        let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
        let backup=safe_relative(&root,&format!("{}/{unique}",studio::BACKUPS))?;
        Ok(Some(Self{pending:BTreeMap::new(),root,tree,env,records,file,backup,production,plan}))
    }
    fn outputs(&self,name:&str) -> Result<BTreeMap<String,String>,String> {
        self.plan.outputs(&self.root,name)
    }
    pub(crate) fn start(&mut self, name:&str, steps:&[BuildStep]) -> Result<(String,bool,String),String> {
        let deps=self.plan.dependencies(name).iter().map(|n|{
            let record=self.records.get(*n).ok_or_else(||format!("Missing dependency {n}"))?;
            serde_json::to_vec(record).map(|v|digest(&v)).map_err(|e|e.to_string())
        }).collect::<Result<Vec<_>,String>>()?;
        self.pending=self.plan.inputs(name,&self.tree,steps,&self.env,&deps)?;
        let key=cache_key(&self.pending)?;
        // Adopt an existing immutable runtime only after verifying all seven
        // bytes against the embedded pin. A changed recipe/SHA cannot force a
        // download of already valid artifacts. Production still executes its
        // declared steps; no release or test gate is relaxed.
        if self.plan.immutable_runtime(name){
            if let Ok(outputs)=self.outputs(name){
                self.records.insert(name.to_string(),Receipt{key:key.clone(),factors:self.pending.clone(),outputs});
                self.save()?;
                return Ok((key,!self.production,"Runtime 7/7 verified against immutable pin".into()));
            }
        }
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
            for p in self.plan.component_paths(name) { quarantine(&self.root,p,&self.backup)?; }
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
    fn bounded_parallel_hashes_are_exact_and_reject_missing_duplicate_outputs(){
        let root=std::env::temp_dir().join(format!("dbm-parallel-hash-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let root=root.canonicalize().unwrap();
        let paths=["a.dll","b.dll","c.dll","d.dll","e.dll"];
        for p in paths {std::fs::write(root.join(p),p.as_bytes()).unwrap();}
        let mut serial=BTreeMap::new();
        for p in paths {hash_path(&root,&root.join(p),&mut serial).unwrap();}
        assert_eq!(hash_declared_paths(&root,&paths).unwrap(),serial);
        std::fs::write(root.join("c.dll"),b"x.dll").unwrap(); // same length, changed bytes
        assert_ne!(hash_declared_paths(&root,&paths).unwrap(),serial);
        assert!(hash_declared_paths(&root,&["a.dll","a.dll"]).is_err());
        assert!(hash_declared_paths(&root,&["missing.dll","b.dll"]).is_err());
        std::fs::remove_dir_all(&root).unwrap();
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
