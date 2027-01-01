fn main() {
    // Use the tracked product icon; builds must not rewrite source assets.
    assert!(std::path::Path::new("icons/icon.ico").is_file(), "Missing tracked Builder icon");
    let timestamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("build clock").as_secs();
    println!("cargo:rustc-env=DBM_BUILD_TIMESTAMP={timestamp}");
    if std::env::var_os("DBM_DEV_BUILD").is_some() {
        // Предупреждать только о пустых или недоступных файлах. Не выводить значения переменных.
        let mut keys: Vec<_> = std::env::vars_os()
            .filter(|(key, _)| {
                let key = key.to_string_lossy();
                key.starts_with("DEP_") && key.contains("PERMISSION")
            })
            .collect();
        keys.sort_by(|a, b| a.0.cmp(&b.0));
        for (key, value) in keys {
            let path = std::path::PathBuf::from(value);
            let bytes = std::fs::metadata(&path).ok().map(|m| m.len());
            if matches!(bytes, None | Some(0)) {
                println!("cargo:warning=DEV ACL {} metadata bytes={bytes:?}", key.to_string_lossy());
            }
        }
    }
    tauri_build::build()
}
