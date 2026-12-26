//! Local component receipts. A cache hit requires both matching inputs and a
//! fresh digest of every declared output; Cargo's own target cache is retained.
use super::{BuildProfile, BuildStep, file_sha256, git, safe_relative};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::{Path, PathBuf}};

pub(crate) fn digest(bytes: &[u8]) -> String { Sha256::digest(bytes).iter().map(|b|format!("{b:02x}")).collect::<Vec<_>>().join("") }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Receipt {
    key: String,
    outputs: BTreeMap<String, String>,
}

fn paths(name: &str) -> &'static [&'static str] {
    match name {
        "frontend" => &["apps/desktop/dist", "apps/desktop/src-tauri/icons/icon.ico"],
        "worker" => &[".dbm-vk/release/drm-stdio-local-worker.exe", "apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe"],
        "desktop" => &["apps/desktop/src-tauri/target/release/drmLLMstudio.exe", "apps/desktop/src-tauri/target/release/drm-stdio-local-worker.exe"],
        "runtime" => &["target/dbm-modular-745/runtime-candidate/drm-stdio-local-worker.exe", "target/dbm-modular-745/runtime-candidate/ggml-base.dll", "target/dbm-modular-745/runtime-candidate/ggml-cpu.dll", "target/dbm-modular-745/runtime-candidate/ggml-vulkan.dll", "target/dbm-modular-745/runtime-candidate/ggml.dll", "target/dbm-modular-745/runtime-candidate/llama-common.dll", "target/dbm-modular-745/runtime-candidate/llama.dll"],
        "shader" => &["target/dbm-modular-745/runtime-candidate/drm-shaders.pack"],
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

fn input_tree(name: &str, tree: &str) -> String {
    tree.lines().filter(|line| {
        let path = line.split_once('\t').map(|(_, p)| p).unwrap_or(line);
        // Quoted/unknown names included, not guessed.
        input_for(name, path)
    }).collect::<Vec<_>>().join("\n")
}

fn key(name: &str, tree: &str, steps: &[BuildStep], environment: &str, deps: &[String]) -> Result<String, String> {
    let steps: Vec<_> = steps.iter().filter(|s| s.component == name).map(|s| {
        let env: BTreeMap<_,_> = s.env.iter().collect();
        serde_json::json!({"operation":s.operation,"cwd":s.cwd,"executable":s.executable,"args":s.args,
            "env":env,"to":s.to,"from":s.from,"productionOnly":s.production_only})
    }).collect();
    let data = serde_json::to_vec(&serde_json::json!({
        "schema": 1, "engine": env!("CARGO_PKG_VERSION"), "component": name, "inputs": input_tree(name, tree),
        "steps": steps, "tools": environment, "dependencies": deps
    })).map_err(|e|e.to_string())?;
    Ok(digest(&data))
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
    records: BTreeMap<String,Receipt>,
    file: PathBuf,
    backup: PathBuf,
    production: bool,
    modular: bool,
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
        let modular=names==vec!["frontend","runtime","shader","desktop"];
        if !modular && names!=vec!["frontend","worker","desktop"] { return Err("Invalid component dependency order".into()); }
        let root=root.canonicalize().map_err(|e|e.to_string())?;
        let tree=git(&root,&["ls-tree","-r","--full-tree","HEAD"])?;
        let file=safe_relative(&root,if modular {"apps/desktop/src-tauri/target/dbm-graph-modular-v1.json"} else {"apps/desktop/src-tauri/target/dbm-graph-v1.json"})?;
        let records=std::fs::read(&file).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
        let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
        let backup=safe_relative(&root,&format!("apps/desktop/src-tauri/target/dbm-backups/{unique}"))?;
        Ok(Some(Self{root,tree,env,records,file,backup,production,modular}))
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
        for p in paths(name) {
            let path=safe_relative(&self.root,p)?;
            if matches!(name,"runtime"|"shader") && !std::fs::metadata(&path).is_ok_and(|m|m.is_file() && m.len()>0) { return Err(format!("Missing or empty modular artifact: {p}")); }
            hash_path(&self.root,&path,&mut result)?;
        }
        // A directory containing only empty subdirs is not a frontend hit.
        if name=="frontend" && !result.contains_key("apps/desktop/dist/index.html") { return Err("Frontend index missing".into()); }
        if name=="desktop" {
            let permissions=safe_relative(&self.root,"apps/desktop/src-tauri/permissions")?;
            if permissions.exists(){hash_path(&self.root,&permissions,&mut result)?;}
        }
        Ok(result)
    }
    pub(crate) fn start(&mut self, name:&str, steps:&[BuildStep]) -> Result<(String,bool),String> {
        let deps:Vec<String>=if name=="desktop" {
            (if self.modular { &["frontend","runtime","shader"][..] } else { &["frontend","worker"][..] }).iter().map(|n|self.records.get(*n).ok_or("Missing component dependency".to_string())
                .and_then(|r|serde_json::to_vec(r).map(|v|digest(&v)).map_err(|e|e.to_string()))).collect::<Result<_,_>>()?
        }else if name=="shader" && self.modular {
            vec![digest(&serde_json::to_vec(self.records.get("runtime").ok_or("Missing runtime dependency")?).map_err(|e|e.to_string())?)]
        }else{Vec::new()};
        let key=key(name,&self.tree,steps,&self.env,&deps)?;
        let matched=self.records.get(name).is_some_and(|r|r.key==key && self.outputs(name).is_ok_and(|v|v==r.outputs));
        if !matched {
            self.records.remove(name);
            self.save()?; // invalidate before touching any output
            for p in paths(name) { quarantine(&self.root,p,&self.backup)?; }
        }
        Ok((key,matched && !self.production))
    }
    pub(crate) fn finish(&mut self,name:&str,key:String) -> Result<(),String> {
        let outputs=self.outputs(name)?;
        self.records.insert(name.to_string(),Receipt{key,outputs});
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
    fn frontend_edit_does_not_change_worker_inputs() {
        let old="100644 blob 111\tapps/desktop/src/App.tsx\n100644 blob 222\ttools/llama-native/src/lib.rs\n100644 blob 333\tcrates/drm-llm/src/lib.rs";
        let new=old.replace("blob 111","blob 999");
        assert_eq!(input_tree("worker",old),input_tree("worker",&new));
        for name in ["runtime","shader"] {
            assert_eq!(input_tree(name,old),input_tree(name,&new));
            assert_ne!(input_tree(name,old),input_tree(name,&old.replace("blob 222","blob 999")));
        }
        assert_ne!(input_tree("desktop",old),input_tree("desktop",&new));
        assert_ne!(input_tree("frontend",old),input_tree("frontend",&new));
        assert_ne!(input_tree("worker",old),input_tree("worker",&old.replace("blob 333","blob 444")));
        assert_eq!(input_tree("desktop",old),input_tree("desktop",&format!("{old}\n100644 blob 555\tdocs/readme.md")));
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
        let (key,hit)=graph.start("frontend",&profile.steps).unwrap();assert!(!hit);
        for file in ["apps/desktop/dist/index.html","apps/desktop/src-tauri/icons/icon.ico"] {
            let path=temp.join(file);fs::create_dir_all(path.parent().unwrap()).unwrap();fs::write(path,b"fresh").unwrap();
        }
        graph.finish("frontend",key).unwrap();
        let (_,hit)=graph.start("frontend",&profile.steps).unwrap();assert!(hit);
        fs::write(temp.join("apps/desktop/dist/index.html"),b"tamper").unwrap();
        let (_,hit)=graph.start("frontend",&profile.steps).unwrap();assert!(!hit);
        assert!(!temp.join("apps/desktop/dist/index.html").exists());
        assert!(graph.backup.join("apps/desktop/dist/index.html").exists());
        fs::remove_dir_all(&temp).unwrap();
    }
    #[test]
    fn modular_inventory_is_disjoint_and_complete() {
        assert_eq!(paths("runtime").len(),7);
        assert_eq!(paths("shader"), &["target/dbm-modular-745/runtime-candidate/drm-shaders.pack"]);
        assert!(paths("runtime").iter().all(|p| !paths("shader").contains(p)));
        assert_eq!(paths("worker").len(),2);
    }
    #[test]
    fn digest_known_vector() {
        assert_eq!(digest(b"abc"),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
