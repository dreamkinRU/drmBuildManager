//! Opt-in local compiler cache for the pinned Legacy profile.
use std::{fs::{self, File, OpenOptions}, net::{TcpListener, TcpStream}, path::{Path, PathBuf},
    process::Command, os::windows::{fs::MetadataExt, process::CommandExt}, time::Duration};

pub(super) const NATIVE_TARGET: &str = ".dbm-vk/c1";
const VERSION: &str = "sccache 0.23.0";
pub(super) fn eligible(repository: Option<&str>, source: Option<&str>) -> bool {
    repository == Some("dreamkinRU/drmLLMstudio") &&
        source == Some("b9e752160bf4fb784482c0ff607b451ec7c1312b")
}
pub(super) fn release_compile(executable: &str, args: &[String], component: &str) -> bool {
    executable == "cargo" && matches!(component, "worker" | "desktop") &&
        args.iter().any(|a| a == "--release") &&
        args.iter().any(|a| a == "build" || a == "test")
}
fn no_reparse(path: &Path) -> Result<(), String> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if m.file_attributes() & 0x400 != 0 { return Err(format!("reparse point: {}", path.display())); }
    Ok(())
}
fn clean_sccache(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_ascii_uppercase().starts_with("SCCACHE_") { cmd.env_remove(key); }
    }
}
fn launcher(cmake: &Path, exe: &Path, root: &Path) -> Result<String, String> {
    let values = [cmake, exe, root].map(|p| p.to_string_lossy().replace('\\', "/"));
    if values.iter().any(|s| s.contains(';') || s.contains('\n') || s.contains('\r')) {
        return Err("unsupported CMake launcher path".into());
    }
    Ok(format!("{};-E;env;SCCACHE_BASEDIRS={};SCCACHE_DIRECT=false;{}",
        values[0], values[2], values[1]))
}
pub(super) struct Cache { exe: PathBuf, objects: PathBuf, config: PathBuf, _lock: File }
impl Cache {
    pub(super) fn open(exe: PathBuf, root: PathBuf) -> Result<Self, String> {
        if !exe.is_absolute() || !root.is_absolute() { return Err("absolute cache paths required".into()); }
        let mut probe = Command::new(&exe);
        clean_sccache(&mut probe);
        let output = probe.arg("--version").creation_flags(0x08000000).output().map_err(|e| e.to_string())?;
        if !output.status.success() || String::from_utf8_lossy(&output.stdout).trim() != VERSION {
            return Err("requires sccache 0.23.0".into());
        }
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        no_reparse(&root)?;
        let lock_path = root.join("writer.lock");
        if lock_path.exists() { no_reparse(&lock_path)?; }
        let lock = OpenOptions::new().create(true).truncate(false).read(true).write(true)
            .open(&lock_path).map_err(|e| e.to_string())?;
        no_reparse(&lock_path)?;
        lock.try_lock().map_err(|e| format!("compiler cache already in use: {e}"))?;
        let config = root.join("local-v1.toml");
        match OpenOptions::new().write(true).create_new(true).open(&config) {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.to_string()),
        }
        no_reparse(&config)?;
        if fs::metadata(&config).map_err(|e| e.to_string())?.len() != 0 {
            return Err("unexpected compiler cache config".into());
        }
        let objects = root.join("objects");
        fs::create_dir_all(&objects).map_err(|e| e.to_string())?;
        no_reparse(&objects)?;
        Ok(Self { exe, objects, config, _lock: lock })
    }
    fn env(&self, cmd: &mut Command, port: u16) {
        clean_sccache(cmd);
        cmd.env("SCCACHE_CONF", &self.config).env("SCCACHE_DIR", &self.objects)
            .env("SCCACHE_CACHE_SIZE", "8G").env("SCCACHE_SERVER_PORT", port.to_string())
            .env("SCCACHE_IDLE_TIMEOUT", "60").env("SCCACHE_DIRECT", "false")
            .env("SCCACHE_BASEDIRS", "").env("SCCACHE_BASEDIRS_GIT_ROOT", "false")
            .env("SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS", "CARGO_MANIFEST_DIR,CARGO_MANIFEST_PATH,OUT_DIR");
    }
    pub(super) fn apply(&self, cmd: &mut Command, native: Option<(&Path, &Path)>) -> Result<u16, String> {
        // Auto-start inside Cargo's Job Object, never touch the default server.
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        drop(listener);
        self.env(cmd, port);
        // Keep Rust path semantics verbatim until Studio proc macros/build scripts are audited.
        cmd.env("RUSTC_WRAPPER", &self.exe).env("CARGO_INCREMENTAL", "0");
        if let Some((cmake, root)) = native {
            cmd.env("CMAKE_CXX_COMPILER_LAUNCHER", launcher(cmake, &self.exe, root)?);
        }
        Ok(port)
    }
    pub(super) fn stats(&self, port: u16) -> Option<String> {
        // Do not start a server just to report stats if Cargo did no work.
        let address = std::net::SocketAddr::from(([127,0,0,1], port));
        TcpStream::connect_timeout(&address, Duration::from_millis(200)).ok()?;
        let mut cmd = Command::new(&self.exe);
        self.env(&mut cmd, port);
        let out = cmd.arg("--show-stats").creation_flags(0x08000000).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_pinned_legacy_and_release_compile() {
        assert!(eligible(Some("dreamkinRU/drmLLMstudio"), Some("b9e752160bf4fb784482c0ff607b451ec7c1312b")));
        assert!(!eligible(Some("dreamkinRU/drmLLMstudio"), Some("other")));
        assert!(release_compile("cargo", &["build".into(), "--release".into()], "worker"));
        assert!(!release_compile("cargo", &["fetch".into(), "--release".into()], "worker"));
        assert!(!release_compile("cargo", &["build".into()], "desktop"));
        assert!(!release_compile("cargo", &["build".into(), "--release".into()], "shader"));
    }
    #[test]
    fn launcher_normalizes_only_cpp_and_handles_drive_root() {
        let v = launcher(Path::new(r"C:\Program Files\CMake\bin\cmake.exe"),
            Path::new(r"C:\cache\sccache.exe"), Path::new(r"Z:\")).unwrap();
        assert_eq!(v, "C:/Program Files/CMake/bin/cmake.exe;-E;env;SCCACHE_BASEDIRS=Z:/;SCCACHE_DIRECT=false;C:/cache/sccache.exe");
        assert!(launcher(Path::new("C:/cmake;bad"), Path::new("C:/sccache"), Path::new("Z:/")).is_err());
    }
}
