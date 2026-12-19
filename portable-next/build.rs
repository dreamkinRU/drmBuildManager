fn main() {
    // Generate a small deterministic Windows icon before Tauri embeds resources.
    let dir = std::path::Path::new("icons");
    std::fs::create_dir_all(dir).unwrap();
    let mut ico = vec![0,0,1,0,1,0,16,16,0,0,1,0,32,0];
    ico.extend_from_slice(&1128u32.to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    for v in [40u32,16,32] { ico.extend_from_slice(&v.to_le_bytes()); }
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    for v in [0u32,1024,0,0,0,0] { ico.extend_from_slice(&v.to_le_bytes()); }
    for y in 0..16 { for x in 0..16 {
        let pixel = if (3..13).contains(&x) && (3..13).contains(&y) { [235,160,65,255] } else { [38,29,24,255] };
        ico.extend_from_slice(&pixel);
    }}
    ico.extend_from_slice(&[0;64]);
    std::fs::write(dir.join("icon.ico"),ico).unwrap();
    tauri_build::build()
}
