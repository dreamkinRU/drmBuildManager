fn main() {
    // Use the tracked product icon; builds must not rewrite source assets.
    assert!(std::path::Path::new("icons/icon.ico").is_file(), "Missing tracked Builder icon");
    let timestamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("build clock").as_secs();
    println!("cargo:rustc-env=DBM_BUILD_TIMESTAMP={timestamp}");
    tauri_build::build()
}
