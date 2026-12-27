fn main() {
    // Use the tracked product icon; builds must not rewrite source assets.
    assert!(std::path::Path::new("icons/icon.ico").is_file(), "Missing tracked Builder icon");
    tauri_build::build()
}
