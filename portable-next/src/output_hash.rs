// Чтение выходов не определяет рецепт сборки. При каждом попадании
// в кэш граф повторно вызывает эти проверки для фактических файлов.
use super::{BTreeMap, Path, file_sha256, safe_relative};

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
    // Сначала проверяем крупные DLL и EXE. Размер влияет только на порядок,
    // hash_path всё равно читает каждый файл и проверяет его путь.
    let mut ordered=paths.to_vec();
    if ordered.len()>4 {
        ordered.sort_by_cached_key(|&relative|{
            let size=safe_relative(root,relative).ok()
                .and_then(|path|std::fs::symlink_metadata(path).ok())
                .map_or(0,|m|m.len());
            std::cmp::Reverse(size)
        });
    }
    for chunk in ordered.chunks(4){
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
