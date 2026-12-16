#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[tauri::command]
fn runtime_info() -> String { format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH) }
fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![runtime_info])
        .run(tauri::generate_context!())
        .expect("desktop runtime failed");
}
