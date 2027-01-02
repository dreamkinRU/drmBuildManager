use super::*;
use crate::dev_performance::{evaluate_restart, FailureGuard, QueueOffer, RestartGate, RevisionQueue, StageMetric, StageRecorder};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::collections::BTreeMap;

const POLL_INTERVAL: Duration = Duration::from_secs(8);
const BUILD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(30);
const LOCK_WAIT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevQueueSnapshot {
    pending_sha: Option<String>,
    building_sha: Option<String>,
    coalesced_count: u64,
    latest_wins: bool,
    failed_sha: Option<String>,
    failure_count: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevCacheSnapshot {
    hit: bool,
    key: Option<String>,
    native_key: Option<String>,
    target_reused: Option<bool>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevOperationSnapshot {
    phase: String,
    sha: Option<String>,
    message: String,
    elapsed_ms: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevEvent {
    timestamp: u64,
    kind: String,
    message: String,
    sha: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevSnapshot {
    active: bool,
    mode: String,
    phase: String,
    project: String,
    origin: String,
    branch: String,
    session_root: String,
    workspace: String,
    sha: String,
    running_sha: String,
    last_good_sha: String,
    published_sha: String,
    remote_sha: String,
    commit_date: String,
    version: Option<String>,
    classification: String,
    actions: Vec<String>,
    changed_paths: Vec<String>,
    cache_hit: bool,
    compile_count: u64,
    publication_count: u64,
    last_duration_ms: Option<u64>,
    operation: String,
    active_operation: Option<DevOperationSnapshot>,
    recovery: Option<String>,
    restart_deferred_reason: Option<String>,
    candidate_sha: Option<String>,
    candidate_ready: bool,
    queue: DevQueueSnapshot,
    cache: DevCacheSnapshot,
    stage_metrics: Vec<StageMetric>,
    can_return_stable: bool,
    endpoint_url: Option<String>,
    events: Vec<DevEvent>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DevFrontendBundle {
    schema_version: u32,
    project: String,
    sha: String,
    html: String,
    css: String,
    javascript: String,
}

impl Default for DevSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            mode: "stable".into(),
            phase: "stable".into(),
            project: "drmBuildManager".into(),
            origin: String::new(),
            branch: "develop".into(),
            session_root: String::new(),
            workspace: String::new(),
            sha: String::new(),
            running_sha: String::new(),
            last_good_sha: String::new(),
            published_sha: String::new(),
            remote_sha: String::new(),
            commit_date: String::new(),
            version: None,
            classification: "none".into(),
            actions: vec![],
            changed_paths: vec![],
            cache_hit: false,
            compile_count: 0,
            publication_count: 0,
            last_duration_ms: None,
            operation: "Stable".into(),
            active_operation: None,
            recovery: None,
            restart_deferred_reason: None,
            candidate_sha: None,
            candidate_ready: false,
            queue: DevQueueSnapshot {
                pending_sha: None,
                building_sha: None,
                coalesced_count: 0,
                latest_wins: true,
                failed_sha: None,
                failure_count: 0,
            },
            cache: DevCacheSnapshot { hit: false, key: None, native_key: None, target_reused: None },
            stage_metrics: vec![],
            can_return_stable: false,
            endpoint_url: None,
            events: vec![],
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StudioStatus {
    schema: String,
    contract: String,
    project: String,
    state: String,
    kind: String,
    source_sha: String,
    ready_sha: String,
    generation: u64,
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    artifact_path: Option<String>,
    #[serde(default)]
    artifact_sha256: Option<String>,
    #[serde(default)]
    bundle_sha256: Option<String>,
    #[serde(default)]
    css_sha256: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreparedCore {
    source_sha: String,
    target_sha: String,
    key: String,
    native_key: String,
    cache_key: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    schema_version: u32,
    id: String,
    project: String,
    origin: String,
    branch: String,
    root: PathBuf,
    stable_exe: PathBuf,
    stable_config: PathBuf,
    tracked_sha: Option<String>,
    current_sha: Option<String>,
    last_good_sha: Option<String>,
    running_sha: Option<String>,
    last_good_key: Option<String>,
    #[serde(default)]
    last_good_native_key: Option<String>,
    phase: String,
    commit_date: String,
    version: Option<String>,
    classification: String,
    actions: Vec<String>,
    changed_paths: Vec<String>,
    cache_hit: bool,
    last_duration_ms: Option<u64>,
    operation: String,
    recovery: Option<String>,
    #[serde(default)]
    queue: RevisionQueue,
    #[serde(default)]
    failure: FailureGuard,
    #[serde(default)]
    building_sha: Option<String>,
    #[serde(default)]
    cache_key: Option<String>,
    #[serde(default)]
    cache_native_key: Option<String>,
    #[serde(default)]
    target_reused: Option<bool>,
    #[serde(default)]
    restart_deferred_reason: Option<String>,
    #[serde(default)]
    prepared_core: Option<PreparedCore>,
    #[serde(default)]
    studio_root: Option<PathBuf>,
    #[serde(default)]
    studio_executable: Option<PathBuf>,
    #[serde(default)]
    studio_runtime_sha256: Option<String>,
    #[serde(default)]
    studio_executable_sha256: Option<String>,
    #[serde(default)]
    published_sha: Option<String>,
    #[serde(default)]
    compile_count: u64,
    #[serde(default)]
    publication_count: u64,
    #[serde(default)]
    studio_contract_v2: bool,
    #[serde(default)]
    studio_status: Option<StudioStatus>,
    #[serde(skip)]
    native_dev: bool,
    #[serde(skip)]
    events: Vec<DevEvent>,
}

impl Session {
    fn repo(&self) -> PathBuf { self.root.join("repo") }
    fn data(&self) -> PathBuf { self.root.join("data") }
    fn logs(&self) -> PathBuf { self.root.join("logs") }
    fn cache(&self) -> PathBuf { self.root.join("cache") }
    fn worktrees(&self) -> PathBuf { self.root.join("worktrees") }
    fn marker(&self) -> PathBuf { self.root.join("session.json") }

    fn workspace(&self, sha: &str) -> PathBuf { self.worktrees().join(sha) }
    fn build_workspace(&self) -> PathBuf { self.root.join("build").join("source") }

    fn snapshot(&self) -> DevSnapshot {
        DevSnapshot {
            active: self.phase != "stopped",
            mode: if self.native_dev { "dev".into() } else { "stable".into() },
            phase: self.phase.clone(),
            project: self.project.clone(),
            origin: self.origin.clone(),
            branch: self.branch.clone(),
            session_root: self.root.to_string_lossy().into_owned(),
            workspace: if self.project == "drmLLMstudio" && !self.studio_contract_v2 { self.root.join("source").to_string_lossy().into_owned() } else { self.current_sha.as_ref().map(|sha| self.workspace(sha).to_string_lossy().into_owned()).unwrap_or_default() },
            sha: self.current_sha.clone().unwrap_or_default(),
            running_sha: self.running_sha.clone().unwrap_or_default(),
            last_good_sha: self.last_good_sha.clone().unwrap_or_default(),
            published_sha: self.published_sha.clone().unwrap_or_default(),
            remote_sha: self.tracked_sha.clone().unwrap_or_default(),
            commit_date: self.commit_date.clone(),
            version: self.version.clone(),
            classification: self.classification.clone(),
            actions: self.actions.clone(),
            changed_paths: self.changed_paths.clone(),
            cache_hit: self.cache_hit,
            compile_count: self.compile_count,
            publication_count: self.publication_count,
            last_duration_ms: self.last_duration_ms,
            operation: self.operation.clone(),
            active_operation: None,
            recovery: self.recovery.clone(),
            restart_deferred_reason: self.restart_deferred_reason.clone(),
            candidate_sha: self.prepared_core.as_ref().map(|candidate| candidate.target_sha.clone()),
            candidate_ready: self.prepared_core.is_some(),
            queue: DevQueueSnapshot {
                pending_sha: self.queue.pending_sha().map(str::to_string),
                building_sha: self.building_sha.clone(),
                coalesced_count: self.queue.coalesced_count(),
                latest_wins: true,
                failed_sha: self.failure.failed_sha().map(str::to_string),
                failure_count: self.failure.failure_count(),
            },
            cache: DevCacheSnapshot {
                hit: self.cache_hit,
                key: self.cache_key.clone(),
                native_key: self.cache_native_key.clone(),
                target_reused: self.target_reused,
            },
            stage_metrics: vec![],
            can_return_stable: self.native_dev,
            endpoint_url: None,
            events: self.events.clone(),
        }
    }

    fn save(&self) -> Result<(), String> { write_json(&self.marker(), self) }
}

#[derive(Clone, Debug)]
struct CoreRestart {
    sha: String,
    source_sha: String,
    key: String,
    native_key: String,
    cache_key: String,
    executable: PathBuf,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum CoreReuse {
    Built,
    Prepared,
    NativeCache,
    ExactCache,
    Running,
}

#[derive(Clone)]
struct CoreCacheHit {
    source_sha: String,
    key: String,
    native_key: String,
    cache_key: String,
    executable: PathBuf,
    duration_ms: u64,
    reuse: CoreReuse,
}

impl CoreRestart {
    fn prepared(&self) -> PreparedCore {
        PreparedCore { source_sha: self.source_sha.clone(), target_sha: self.sha.clone(), key: self.key.clone(), native_key: self.native_key.clone(), cache_key: self.cache_key.clone() }
    }
}

#[derive(Clone)]
struct RunningCore {
    running_sha: Option<String>,
    last_good_sha: Option<String>,
    current_sha: Option<String>,
    last_good_key: Option<String>,
    last_good_native_key: Option<String>,
    prepared_core: Option<PreparedCore>,
}

impl RunningCore {
    fn capture(session: &Session) -> Self {
        Self { running_sha: session.running_sha.clone(), last_good_sha: session.last_good_sha.clone(), current_sha: session.current_sha.clone(), last_good_key: session.last_good_key.clone(), last_good_native_key: session.last_good_native_key.clone(), prepared_core: session.prepared_core.clone() }
    }

    fn restore(self, session: &mut Session) {
        session.running_sha = self.running_sha;
        session.last_good_sha = self.last_good_sha;
        session.current_sha = self.current_sha;
        session.last_good_key = self.last_good_key;
        session.last_good_native_key = self.last_good_native_key;
        session.prepared_core = self.prepared_core;
    }
}

fn activate_core(session: &mut Session, candidate: &CoreRestart) {
    session.running_sha = Some(candidate.sha.clone());
    session.last_good_sha = Some(candidate.sha.clone());
    session.current_sha = Some(candidate.sha.clone());
    session.last_good_key = Some(candidate.key.clone());
    session.last_good_native_key = Some(candidate.native_key.clone());
    session.prepared_core = None;
    session.restart_deferred_reason = None;
}

struct DevInner {
    snapshot: DevSnapshot,
    studio_endpoint: Option<String>,
    session: Option<Session>,
    cancel: Option<Arc<AtomicBool>>,
    worker: Option<JoinHandle<()>>,
    generation: u64,
    stages: StageRecorder,
    operation_started: Option<std::time::Instant>,
}

impl Default for DevInner {
    fn default() -> Self {
        Self { snapshot: DevSnapshot::default(), studio_endpoint: None, session: None, cancel: None, worker: None, generation: 0, stages: StageRecorder::default(), operation_started: None }
    }
}

#[derive(Default)]
pub(crate) struct DevState {
    inner: Arc<Mutex<DevInner>>,
}

impl DevState {
    pub(crate) fn active(&self) -> bool {
        self.inner.lock().map(|state| state.snapshot.active).unwrap_or(true)
    }

    pub(crate) fn busy(&self) -> bool {
        self.inner.lock().map(|state| {
            state.snapshot.active && matches!(state.snapshot.phase.as_str(), "starting" | "updating" | "building" | "restarting")
        }).unwrap_or(true)
    }
}

#[derive(Clone)]
struct Revision {
    sha: String,
    previous: Option<String>,
    workspace: PathBuf,
    commit_date: String,
    version: Option<String>,
    changed_paths: Vec<String>,
    tree_sha: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CoreReceipt {
    schema_version: u32,
    key: String,
    native_key: String,
    source_sha: String,
    tree_sha: String,
    target: String,
    toolchain_sha256: String,
    executable_sha256: String,
    executable: String,
    created_at: u64,
    duration_ms: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CoreLinkerPreference {
    Auto,
    Default,
    RustLld,
}

#[derive(Clone, Debug)]
enum CoreLinker {
    Default,
    RustLld { executable: PathBuf, version: String },
}

impl CoreLinker {
    fn is_rust_lld(&self) -> bool {
        matches!(self, Self::RustLld { .. })
    }

    fn name(&self) -> &str {
        match self {
            Self::Default => "cargo-default",
            Self::RustLld { .. } => "rust-lld",
        }
    }
}

#[derive(Clone)]
struct CoreIdentity {
    key: String,
    native_key: String,
    tree: String,
    target: String,
    toolchain_sha256: String,
    frontend_inputs: BTreeMap<String, String>,
    linker: CoreLinker,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn nonce() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()
}

struct UpdateLock {
    path: PathBuf,
    owner: String,
}

impl UpdateLock {
    fn acquire(session: &Session) -> Result<Self, String> {
        std::fs::create_dir_all(session.logs()).map_err(|e| e.to_string())?;
        let path = session.root.join("update.lock");
        let owner = format!("{}:{}", std::process::id(), nonce());
        for attempt in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    file.write_all(owner.as_bytes()).map_err(|e| e.to_string())?;
                    return Ok(Self { path, owner });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                    let pid = std::fs::read_to_string(&path).ok().and_then(|value| value.split(':').next()?.parse::<u32>().ok());
                    if pid.is_some_and(pid_running) {
                        return Err("Другое обновление DEV уже выполняется".into());
                    }
                    let stale = session.logs().join(format!("stale-update-{}.lock", nonce()));
                    std::fs::rename(&path, &stale).map_err(|e| format!("Сохранение stale lock: {e}"))?;
                }
                Err(error) => return Err(format!("Блокировка DEV: {error}")),
            }
        }
        Err("Не удалось получить блокировку DEV".into())
    }
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        if std::fs::read_to_string(&self.path).ok().as_deref() == Some(self.owner.as_str()) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
fn pid_running(pid: u32) -> bool {
    hidden_command("tasklist").args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]).output().ok().is_some_and(|output| {
        String::from_utf8_lossy(&output.stdout).lines().any(|line| line.split(',').nth(1).and_then(|value| value.trim_matches('"').parse::<u32>().ok()) == Some(pid))
    })
}

#[cfg(target_os = "linux")]
fn pid_running(pid: u32) -> bool { Path::new(&format!("/proc/{pid}")).exists() }

#[cfg(not(any(windows, target_os = "linux")))]
fn pid_running(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).status().ok().is_some_and(|status| status.success())
}

fn valid_branch(branch: &str) -> bool {
    if branch != "develop" && !branch.starts_with("feature/") { return false; }
    if branch.contains("..") || branch.ends_with('.') || branch.ends_with("/") { return false; }
    branch.split('/').all(|part| {
        !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock") &&
            part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '-'))
    })
}

fn project_origin(origin: &str) -> Option<(&'static str, String)> {
    let normalized = origin.trim().trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/').to_ascii_lowercase();
    let repository = normalized
        .strip_prefix("https://github.com/")
        .or_else(|| normalized.strip_prefix("http://github.com/"))
        .or_else(|| normalized.strip_prefix("ssh://git@github.com/"))
        .or_else(|| normalized.strip_prefix("git@github.com:"))
        .unwrap_or(&normalized);
    match repository {
        "dreamkinru/drmbuildmanager" => Some(("drmBuildManager", "https://github.com/dreamkinRU/drmBuildManager.git".into())),
        "dreamkinru/drmllmstudio" => Some(("drmLLMstudio", "https://github.com/dreamkinRU/drmLLMstudio.git".into())),
        _ => None,
    }
}

fn studio_runtime_identity(root: &Path) -> Result<String, String> {
    let mut inputs = BTreeMap::new();
    for name in [
        "apps/desktop/dev/live.mjs",
        "apps/desktop/dev/native.mjs",
        "apps/desktop/dev/client.js",
        "apps/desktop/dev/client-core.mjs",
        "apps/desktop/node_modules/esbuild/package.json",
    ] {
        add_input(&mut inputs, root, &root.join(name))?;
    }
    let lock = root.join("apps/desktop/package-lock.json");
    if lock.exists() { add_input(&mut inputs, root, &lock)?; }
    Ok(build_graph::digest(&serde_json::to_vec(&inputs).map_err(|e| e.to_string())?))
}

#[derive(Clone, Debug)]
struct StudioLaunch {
    root: PathBuf,
    executable: Option<PathBuf>,
    runtime_sha256: String,
    executable_sha256: Option<String>,
}

fn studio_launch(workspace: &str, native_exe: Option<&str>) -> Result<StudioLaunch, String> {
    let root = PathBuf::from(workspace).canonicalize().map_err(|e| format!("Studio root: {e}"))?;
    let expected_script = root.join("apps/desktop/dev/live.mjs");
    let script = expected_script.canonicalize().map_err(|e| format!(
        "Studio A1 runtime недоступен: {} ({e}). Укажите отдельную доверенную DEV-копию Studio в поле Studio A1 runtime; main переключать не нужно.",
        expected_script.display()
    ))?;
    if !script.starts_with(&root) || !script.is_file() { return Err("Studio A1 runtime находится вне trusted root".into()); }
    let runtime = std::fs::read_to_string(&script).map_err(|e| e.to_string())?;
    if !["export function ready", "export function follow", "export function serve"].iter().all(|marker| runtime.contains(marker)) {
        return Err("Trusted Studio runtime не поддерживает A1 session contract v1".into());
    }
    let dependency = root.join("apps/desktop/node_modules/esbuild/package.json");
    if !dependency.is_file() { return Err("В trusted Studio copy отсутствует pinned esbuild; выполните npm ci по docs/DEV_LIVE.md".into()); }
    let runtime_sha256 = studio_runtime_identity(&root)?;
    let (executable, executable_sha256) = match native_exe {
        Some(value) if !value.trim().is_empty() => {
            if !runtime.contains("dbm-dev-contract-v2") {
                return Err("Native Studio A1 заблокирован: trusted runtime не объявил dbm-dev-contract-v2 и running-status handoff; ready.json подтверждает публикацию source, но не запущенный EXE".into());
            }
            let executable = PathBuf::from(value).canonicalize().map_err(|e| format!("Studio DEV EXE: {e}"))?;
            if !executable.is_file() { return Err("Studio DEV EXE не является файлом".into()); }
            let hash = file_sha256(&executable)?;
            (Some(executable), Some(hash))
        }
        _ => (None, None),
    };
    Ok(StudioLaunch { root, executable, runtime_sha256, executable_sha256 })
}

fn classify(paths: &[String], initial: bool) -> &'static str {
    if paths.is_empty() { return "none"; }
    if initial { return "full"; }
    let metadata = |path: &str| {
        path.starts_with("docs/") || path.starts_with("tools/dev/") || path.starts_with("tests/dev/") ||
            matches!(path, "AGENTS.md" | "ROADMAP.md" | "README.md")
    };
    let css = |path: &str| path == "portable-next/ui/style.css";
    let frontend = |path: &str| path.starts_with("portable-next/ui/");
    let ci = |path: &str| path.starts_with(".github/");
    let core = |path: &str| {
        path.starts_with("portable-next/src/") || path.starts_with("profiles/drmbuildmanager/") ||
            matches!(path, "portable-next/Cargo.toml" | "portable-next/Cargo.lock" | "portable-next/build.rs" | "portable-next/tauri.conf.json")
    };
    if paths.iter().all(|path| css(path) || metadata(path)) && paths.iter().any(|path| css(path)) { return "frontend-css"; }
    if paths.iter().all(|path| frontend(path) || metadata(path)) && paths.iter().any(|path| frontend(path)) {
        if paths.iter().any(|path| path == "portable-next/ui/index.html") { return "frontend-html"; }
        if paths.iter().any(|path| path == "portable-next/ui/app.js") { return "frontend-js"; }
        return "frontend-core";
    }
    if paths.iter().all(|path| metadata(path)) { return "metadata"; }
    if paths.iter().all(|path| ci(path)) { return "ci"; }
    if paths.iter().all(|path| core(path) || frontend(path) || metadata(path)) && paths.iter().any(|path| core(path)) { return "core"; }
    "full"
}

fn frontend_classification(paths: &[String]) -> Option<&'static str> {
    let mut classification = None;
    for path in paths {
        let next = match path.as_str() {
            "portable-next/ui/style.css" => "frontend-css",
            "portable-next/ui/app.js" => "frontend-js",
            "portable-next/ui/index.html" => "frontend-html",
            value if value.starts_with("portable-next/ui/") => return None,
            _ => continue,
        };
        classification = Some(match (classification, next) {
            (Some("frontend-html"), _) | (_, "frontend-html") => "frontend-html",
            (Some("frontend-js"), _) | (_, "frontend-js") => "frontend-js",
            _ => "frontend-css",
        });
    }
    classification
}

fn actions_for(classification: &str, core_required: bool) -> Vec<String> {
    let mut actions = Vec::new();
    match classification {
        "none" => actions.push("Изменений нет; сборка не требуется".into()),
        "frontend-css" => actions.push("Применить CSS без Core-сборки и перезапуска".into()),
        "frontend-js" => actions.push("JS/CSS: проверенный bundle и автоматическая frontend-перезагрузка без Rust".into()),
        "frontend-html" => actions.push("HTML/JS/CSS: проверенный bundle и автоматическая frontend-перезагрузка без Rust".into()),
        "frontend-core" => actions.push("Изменён runtime-загрузчик или другой embedded UI: точечная Builder Core-сборка и restart".into()),
        "metadata" => actions.push("Обновить метаданные без компиляции".into()),
        "ci" => actions.push("Workflow изменён; локальный и тяжёлый CI не запускаются".into()),
        "external" => actions.push("Реальные входы компиляции не изменились; сборка не требуется".into()),
        "core" => actions.push("Собрать только изменённый Builder Core".into()),
        "full" => actions.push("Неизвестные входы: консервативная сборка Builder Core".into()),
        _ => actions.push("Классификация недоступна".into()),
    }
    if core_required && !matches!(classification, "frontend-core" | "core" | "full") {
        actions.push("Первый запуск DEV: проверить кэш и подготовить Builder Core".into());
    }
    actions
}

fn dev_root() -> Result<PathBuf, String> {
    match std::env::var_os("DBM_DEV_ROOT") {
        Some(root) => PathBuf::from(root).canonicalize().map_err(|e| format!("DEV root: {e}")),
        None => config_file("dev-sessions"),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedDevSession {
    id: String,
    project: String,
    branch: String,
    running_sha: Option<String>,
    last_good_sha: Option<String>,
    phase: String,
}

#[tauri::command]
pub(crate) fn dev_saved_sessions() -> Result<Vec<SavedDevSession>, String> {
    let root = dev_root()?;
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Чтение каталога DEV: {e}")),
    };
    let (stable_exe, stable_config) = stable_identity()?;
    let mut result = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() { continue; }
        let Ok(session) = Session::load_read_only(&entry.path()) else { continue; };
        if session.stable_exe != stable_exe || session.stable_config != stable_config
            || entry.file_name().to_str() != Some(session.id.as_str()) { continue; }
        result.push(SavedDevSession {
            id: session.id, project: session.project, branch: session.branch,
            running_sha: session.running_sha, last_good_sha: session.last_good_sha,
            phase: session.phase,
        });
    }
    result.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(result)
}

fn stable_identity() -> Result<(PathBuf, PathBuf), String> {
    match (std::env::var_os("DBM_DEV_STABLE_EXE"), std::env::var_os("DBM_DEV_STABLE_CONFIG")) {
        (Some(exe), Some(config)) => {
            let exe = PathBuf::from(exe).canonicalize().map_err(|e| format!("Stable EXE: {e}"))?;
            let config = PathBuf::from(config).canonicalize().map_err(|e| format!("Stable config: {e}"))?;
            if !exe.is_file() || !config.is_dir() { return Err("Исходная установка Stable недоступна".into()); }
            Ok((exe, config))
        }
        (None, None) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?.canonicalize().map_err(|e| e.to_string())?;
            let config = config_file("settings.json")?.parent().ok_or("Нет каталога настроек")?.canonicalize().map_err(|e| e.to_string())?;
            Ok((exe, config))
        }
        _ => Err("Неполная идентичность Stable для DEV".into()),
    }
}

// The monitored project selects the canonical origin, not executable runtime
// code. A separately selected trusted checkout can stay on a reviewed SHA.
fn studio_trusted_root(workspace: &str, explicit: Option<&str>, dev_root: &Path) -> Result<PathBuf, String> {
    let candidate = PathBuf::from(explicit.filter(|v| !v.trim().is_empty()).unwrap_or(workspace))
        .canonicalize().map_err(|e| format!("Доверенная копия Studio A1: {e}"))?;
    let isolated = dev_root.canonicalize().map_err(|e| format!("DEV root: {e}"))?;
    if candidate.starts_with(&isolated) || isolated.starts_with(&candidate) {
        return Err("Доверенная копия Studio A1 и каталог DEV-сессий должны быть раздельными".into());
    }
    Ok(candidate)
}

impl Session {
    fn create(workspace: &str, branch: &str, dev_root: PathBuf, native_exe: Option<String>, trusted_studio_root: Option<String>) -> Result<Self, String> {
        if !valid_branch(branch) { return Err("Допустимы только develop и feature/<имя>".into()); }
        let inspected = inspect(workspace.to_string())?;
        let (project, origin) = project_origin(&inspected.origin).ok_or("DEV принимает только канонические dreamkinRU/drmBuildManager и dreamkinRU/drmLLMstudio")?;
        let studio = if project == "drmLLMstudio" {
            let trusted = studio_trusted_root(&inspected.workspace, trusted_studio_root.as_deref(), &dev_root)?;
            if trusted_studio_root.as_deref().is_some_and(|v| !v.trim().is_empty()) {
                let trusted_info = inspect(trusted.to_string_lossy().into_owned())?;
                if project_origin(&trusted_info.origin).map(|(name, _)| name) != Some("drmLLMstudio") {
                    return Err("Доверенная копия A1 должна иметь канонический origin drmLLMstudio".into());
                }
                if trusted_info.dirty {
                    return Err("В доверенной копии Studio A1 есть изменения; выберите отдельную чистую копию".into());
                }
            }
            Some(studio_launch(&trusted.to_string_lossy(), native_exe.as_deref())?)
        } else {
            if native_exe.as_deref().is_some_and(|value| !value.trim().is_empty()) ||
                trusted_studio_root.as_deref().is_some_and(|value| !value.trim().is_empty()) {
                return Err("trustedStudioRoot и nativeExe предназначены только для Studio A1".into());
            }
            None
        };
        let (stable_exe, stable_config) = stable_identity()?;
        Self::create_at(project.into(), origin, branch, dev_root, stable_exe, stable_config, studio)
    }

    fn create_at(project: String, origin: String, branch: &str, dev_root: PathBuf, stable_exe: PathBuf, stable_config: PathBuf, studio: Option<StudioLaunch>) -> Result<Self, String> {
        if !valid_branch(branch) { return Err("Недопустимая ветка DEV".into()); }
        if project_origin(&origin).as_ref().map(|(name, canonical)| (*name, canonical.as_str())) != Some((project.as_str(), origin.as_str())) {
            return Err("Недопустимый origin DEV".into());
        }
        let native_dev = std::env::var_os("DBM_DEV_SESSION").is_some();
        let mut identity = format!("{origin}\0{branch}");
        if let Some(studio) = &studio {
            identity.push_str(&format!("\0{}\0{}\0{}", studio.root.display(), studio.runtime_sha256, studio.executable.as_ref().map(|path| path.display().to_string()).unwrap_or_default()));
        }
        let id = build_graph::digest(identity.as_bytes())[..16].to_string();
        let root = dev_root.canonicalize().map_err(|e| format!("DEV root: {e}"))?.join(&id);
        if let Some(studio) = &studio {
            if studio.root.starts_with(&root) || root.starts_with(&studio.root) { return Err("Trusted Studio copy и DEV session должны быть в разных папках".into()); }
        }
        if root.join("session.json").is_file() {
            let mut session = Self::load(&root)?;
            if session.origin != origin || session.branch != branch || session.stable_exe != stable_exe || session.stable_config != stable_config ||
                session.studio_root != studio.as_ref().map(|value| value.root.clone()) || session.studio_executable != studio.as_ref().and_then(|value| value.executable.clone()) ||
                session.studio_runtime_sha256 != studio.as_ref().map(|value| value.runtime_sha256.clone()) || session.studio_executable_sha256 != studio.as_ref().and_then(|value| value.executable_sha256.clone()) {
                return Err("Сессия DEV привязана к другому источнику, A1 runtime или Stable".into());
            }
            session.native_dev = native_dev;
            session.phase = if session.phase == "stopped" { "starting".into() } else { session.phase.clone() };
            return Ok(session);
        }
        if root.exists() { return Err("Каталог сессии существует без проверенного session.json".into()); }
        for path in [root.clone(), root.join("repo"), root.join("data"), root.join("logs"), root.join("cache"), root.join("worktrees"), root.join("empty-hooks")] {
            std::fs::create_dir_all(&path).map_err(|e| format!("Создание DEV-каталога {}: {e}", path.display()))?;
        }
        let session = Self {
            schema_version: 1,
            id,
            project,
            origin: origin.clone(),
            branch: branch.into(),
            root: root.clone(),
            stable_exe,
            stable_config,
            tracked_sha: None,
            current_sha: None,
            last_good_sha: None,
            running_sha: None,
            last_good_key: None,
            last_good_native_key: None,
            phase: "starting".into(),
            commit_date: String::new(),
            version: None,
            classification: "none".into(),
            actions: vec![],
            changed_paths: vec![],
            cache_hit: false,
            last_duration_ms: None,
            operation: "Инициализация изолированной сессии".into(),
            recovery: None,
            queue: RevisionQueue::default(),
            failure: FailureGuard::default(),
            building_sha: None,
            cache_key: None,
            cache_native_key: None,
            target_reused: None,
            restart_deferred_reason: None,
            prepared_core: None,
            studio_root: studio.as_ref().map(|value| value.root.clone()),
            studio_executable: studio.as_ref().and_then(|value| value.executable.clone()),
            studio_runtime_sha256: studio.as_ref().map(|value| value.runtime_sha256.clone()),
            studio_executable_sha256: studio.as_ref().and_then(|value| value.executable_sha256.clone()),
            published_sha: None,
            compile_count: 0,
            publication_count: 0,
            studio_contract_v2: studio.as_ref().is_some_and(|value| std::fs::read_to_string(value.root.join("apps/desktop/dev/live.mjs")).is_ok_and(|source| source.contains("dbm-dev-contract-v2"))),
            studio_status: None,
            native_dev,
            events: vec![],
        };
        git(&root, &["init", "--bare", "--template=", &git_path_argument(&session.repo())?])?;
        let repo = session.repo();
        git(&repo, &["remote", "add", "origin", &origin])?;
        git(&repo, &["config", "core.hooksPath", &git_path_argument(&session.root.join("empty-hooks"))?])?;
        git(&repo, &["config", "core.fsmonitor", "false"])?;
        git(&repo, &["config", "submodule.recurse", "false"])?;
        session.save()?;
        Ok(session)
    }

    // Проверка сохранённой сессии без восстановления транзакций.
    fn load_read_only(root: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(root.join("session.json")).map_err(|e| format!("Чтение сессии DEV: {e}"))?;
        let session: Self = serde_json::from_slice(&bytes).map_err(|e| format!("Разбор сессии DEV: {e}"))?;
        if session.schema_version != 1 || session.id.len() != 16 || !valid_branch(&session.branch) || project_origin(&session.origin).as_ref().map(|(name, canonical)| (*name, canonical.as_str())) != Some((session.project.as_str(), session.origin.as_str())) {
            return Err("Некорректный контракт сессии DEV".into());
        }
        let expected = root.canonicalize().map_err(|e| e.to_string())?;
        let stored = session.root.canonicalize().map_err(|e| e.to_string())?;
        if expected != stored || session.root.join("repo").canonicalize().map_err(|e| e.to_string())?.parent() != Some(expected.as_path()) {
            return Err("Путь сессии DEV изменён".into());
        }
        let stable_exe = session.stable_exe.canonicalize().map_err(|e| format!("Stable EXE: {e}"))?;
        let stable_config = session.stable_config.canonicalize().map_err(|e| format!("Stable config: {e}"))?;
        if !stable_exe.is_file() || !stable_config.is_dir() || stable_exe.starts_with(&expected) || stable_config.starts_with(&expected) || session.stable_exe != stable_exe || session.stable_config != stable_config {
            return Err("Идентичность Stable для DEV изменена".into());
        }
        if session.project == "drmLLMstudio" {
            let studio_root = session.studio_root.as_ref().ok_or("Studio DEV session не содержит trusted root")?;
            let native = session.studio_executable.as_ref().map(|path| path.to_string_lossy().into_owned());
            let launch = studio_launch(&studio_root.to_string_lossy(), native.as_deref())?;
            if launch.root.starts_with(&expected) || expected.starts_with(&launch.root) || session.studio_runtime_sha256.as_deref() != Some(launch.runtime_sha256.as_str()) || session.studio_executable_sha256 != launch.executable_sha256 {
                return Err("Trusted Studio A1 runtime или DEV EXE изменён".into());
            }
        } else if session.studio_root.is_some() || session.studio_executable.is_some() {
            return Err("Builder DEV session содержит Studio launch identity".into());
        }
        Ok(session)
    }

    fn load(root: &Path) -> Result<Self, String> {
        let mut session = Self::load_read_only(root)?;
        let expected = root.canonicalize().map_err(|e| e.to_string())?;
        if session.project == "drmLLMstudio" {
            let recovery = recover_studio_transaction(&mut session)?;
            if recovery.is_some() { session.recovery = recovery; }
            recover_studio_v2(&mut session)?;
            sync_studio_running(&mut session)?;
        }
        session.native_dev = std::env::var_os("DBM_DEV_SESSION").is_some_and(|value| PathBuf::from(value).canonicalize().ok().as_ref() == Some(&expected));
        session.events = read_journal(&session.logs());
        Ok(session)
    }

    fn recover(&mut self) -> Result<Option<String>, String> {
        if self.project == "drmLLMstudio" {
            let recovered = recover_studio_transaction(self)?;
            if recovered.is_some() { return Ok(recovered); }
            if self.studio_contract_v2 {
                recover_studio_v2(self)?;
                sync_studio_running(self)?;
                if !matches!(self.phase.as_str(), "updating" | "building" | "restarting") { return Ok(self.recovery.clone()); }
                self.phase = if self.running_sha.is_some() { "ready".into() } else { "pending".into() };
                self.operation = "Восстановлена последняя подтверждённая Studio A1 generation".into();
                self.save()?;
                return Ok(self.recovery.clone());
            }
        }
        if !matches!(self.phase.as_str(), "updating" | "building" | "restarting") { return Ok(None); }
        let _lock = UpdateLock::acquire(self)?;
        let pending = self.tracked_sha.clone();
        self.tracked_sha = self.last_good_sha.clone();
        self.current_sha = self.last_good_sha.clone();
        self.building_sha = None;
        self.restart_deferred_reason = None;
        let _ = self.queue.take();
        self.phase = if self.last_good_sha.is_some() { "ready".into() } else { "starting".into() };
        self.operation = "Восстановлена последняя подтверждённая ревизия".into();
        self.recovery = Some(format!("Прерванная операция сохранена для диагности; pending SHA {}", pending.as_deref().unwrap_or("—")));
        self.save()?;
        Ok(self.recovery.clone())
    }
}

fn read_journal(logs: &Path) -> Vec<DevEvent> {
    let Ok(content) = std::fs::read_to_string(logs.join("dev.jsonl")) else { return vec![] };
    content.lines().filter_map(|line| serde_json::from_str(line).ok()).collect::<Vec<DevEvent>>().into_iter().rev().take(80).collect::<Vec<_>>().into_iter().rev().collect()
}

fn refresh_active_operation(state: &mut DevInner) {
    let active = state.snapshot.active && matches!(state.snapshot.phase.as_str(), "starting" | "updating" | "building" | "restarting");
    if !active {
        state.snapshot.active_operation = None;
        state.operation_started = None;
        return;
    }
    let sha = state.snapshot.queue.building_sha.clone().or_else(|| state.snapshot.candidate_sha.clone()).or_else(|| Some(state.snapshot.sha.clone()).filter(|sha| !sha.is_empty()));
    let changed = state.snapshot.active_operation.as_ref().is_none_or(|operation| {
        operation.phase != state.snapshot.phase || operation.message != state.snapshot.operation || operation.sha != sha
    });
    if changed {
        state.operation_started = Some(std::time::Instant::now());
    }
    let elapsed_ms = state.operation_started.map(|started| started.elapsed().as_millis() as u64).unwrap_or(0);
    state.snapshot.active_operation = Some(DevOperationSnapshot {
        phase: state.snapshot.phase.clone(),
        sha,
        message: state.snapshot.operation.clone(),
        elapsed_ms,
    });
}

fn publish(inner: &Arc<Mutex<DevInner>>, session: &Session, generation: u64) {
    if let Ok(mut state) = inner.lock() {
        if state.generation != generation { return; }
        let endpoint = state.studio_endpoint.clone();
        let active_operation = state.snapshot.active_operation.clone();
        let stages = state.stages.metrics();
        state.snapshot = session.snapshot();
        state.snapshot.active_operation = active_operation;
        state.snapshot.stage_metrics = stages;
        state.snapshot.endpoint_url = endpoint;
        refresh_active_operation(&mut state);
        state.session = Some(session.clone());
    }
}

fn archive_metric(session:&Session, metric:StageMetric, counts:Option<dev_archive::CargoCounts>) {
    if session.project!="drmBuildManager" || metric.sha.is_empty() {return;}
    if let Err(error)=dev_archive::directory(&session.root).and_then(|dir|dev_archive::append_sample(&dir,now(),metric,counts)) {
        eprintln!("Не удалось сохранить метрику DEV: {error}");
    }
}

fn record_stage(inner: &Arc<Mutex<DevInner>>, generation: u64, stage: &str, sha: &str, status: &str, started: std::time::Instant, cache_hit: Option<bool>) {
    record_stage_breakdown(inner, generation, stage, sha, status, started.elapsed().as_millis() as u64, cache_hit, None, None);
}

fn record_stage_breakdown(inner: &Arc<Mutex<DevInner>>, generation: u64, stage: &str, sha: &str, status: &str, duration_ms: u64, cache_hit: Option<bool>, network_ms: Option<u64>, local_ms: Option<u64>) {
    if let Ok(mut state) = inner.lock() {
        if state.generation != generation { return; }
        state.stages.record_breakdown(stage, sha, status, duration_ms, cache_hit, network_ms, local_ms);
        state.snapshot.stage_metrics = state.stages.metrics();
        let metric=state.snapshot.stage_metrics.last().cloned();
        let session=state.session.clone();
        drop(state);
        if let (Some(session),Some(metric))=(session,metric) {
            archive_metric(&session,metric,None);
        }
    }
}

trait DevApp {
    fn emit_dev(&self, event: DevEvent);
    fn exit_app(&self, code: i32);
}

impl DevApp for tauri::AppHandle {
    fn emit_dev(&self, event: DevEvent) { let _ = self.emit("dev-event", event); }
    fn exit_app(&self, code: i32) { self.exit(code); }
}

fn record<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, kind: &str, message: String, duration_ms: Option<u64>) {
    if kind == "error" && session.events.last().is_some_and(|event| event.kind == kind && event.message == message) { publish(inner, session, generation); return; }
    let event = DevEvent { timestamp: now(), kind: kind.into(), message: message.clone(), sha: session.current_sha.clone().or_else(|| session.tracked_sha.clone()).unwrap_or_default(), duration_ms };
    session.events.push(event.clone());
    if session.events.len() > 80 { session.events.drain(..session.events.len() - 80); }
    let journal = (|| -> Result<(), String> {
        std::fs::create_dir_all(session.logs()).map_err(|e| e.to_string())?;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(session.logs().join("dev.jsonl")).map_err(|e| e.to_string())?;
        let mut bytes = serde_json::to_vec(&event).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())
    })();
    if let Err(error) = journal {
        session.operation = format!("Ошибка журнала DEV: {error}");
        session.recovery = Some(session.operation.clone());
    }
    publish(inner, session, generation);
    app.emit_dev(event);
}

// Keep canonical paths for containment checks; Git for Windows needs DOS/UNC arguments.
fn git_path_argument(path: &Path) -> Result<String, String> {
    let value = path.to_str().ok_or("Некорректный путь Git")?;
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        return Ok(format!(r"\\{unc}"));
    }
    if let Some(dos) = value.strip_prefix(r"\\?\") {
        let bytes = dos.as_bytes();
        if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
            return Ok(dos.to_owned());
        }
        return Err("Неподдерживаемый Windows namespace для Git".into());
    }
    Ok(value.to_owned())
}

// Only exact untracked Tauri outputs are allowed; tracked changes remain fatal.
fn generated_tauri_schema(root: &Path, entry: &str) -> bool {
    let Some(relative) = entry.strip_prefix("? ") else { return false; };
    if !matches!(relative, "portable-next/gen/schemas/acl-manifests.json" |
        "portable-next/gen/schemas/capabilities.json" |
        "portable-next/gen/schemas/desktop-schema.json" | "portable-next/gen/schemas/windows-schema.json") {
        return false;
    }
    let file = root.join(relative);
    std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink()) &&
        file.canonicalize().is_ok_and(|p| p == file)
}

fn inspect_worktree_in(session: &Session, path: &Path, expected_sha: Option<&str>, parent: &Path) -> Result<String, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| format!("Worktree DEV: {e}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() { return Err("Worktree DEV подменён ссылкой".into()); }
    let parent = parent.canonicalize().map_err(|e| e.to_string())?;
    let canonical = path.canonicalize().map_err(|e| e.to_string())?;
    if canonical.parent() != Some(parent.as_path()) || canonical.as_path() != path { return Err("Каталог worktree DEV подменён".into()); }
    let status = git(path, &["status", "--porcelain=v2", "--branch", "-z", "--ignored", "-uall"])?;
    let mut records = status.split('\0').filter(|entry| !entry.is_empty());
    let head = records.find_map(|entry| entry.strip_prefix("# branch.oid ")).ok_or("Git status не вернул SHA worktree")?;
    let branch = records.find_map(|entry| entry.strip_prefix("# branch.head ")).ok_or("Git status не вернул ветку worktree")?;
    if !valid_sha(head) { return Err("Git status вернул некорректный SHA worktree".into()); }
    if expected_sha.is_some_and(|sha| sha != head) { return Err("SHA изолированного worktree изменён".into()); }
    if branch != "(detached)" { return Err("Изолированный worktree не отсоединён".into()); }
    let unexpected = records.any(|entry| !entry.starts_with("# branch.") &&
        !(session.project == "drmBuildManager" && generated_tauri_schema(path, entry)));
    if unexpected { return Err(format!("Dirty worktree DEV сохранён без изменений: {}", status.replace('\0', "; "))); }
    Ok(head.to_string())
}

fn clean_worktree_in(session: &Session, path: &Path, sha: &str, parent: &Path) -> Result<(), String> {
    inspect_worktree_in(session, path, Some(sha), parent).map(|_| ())
}

fn clean_worktree(session: &Session, path: &Path, sha: &str) -> Result<(), String> {
    clean_worktree_in(session, path, sha, &session.worktrees())
}

fn prepare_build_workspace(session: &Session, revision: &Revision) -> Result<(PathBuf, bool), String> {
    let workspace = session.build_workspace();
    let parent = workspace.parent().ok_or("Нет каталога build worktree")?;
    if workspace.exists() {
        let current = inspect_worktree_in(session, &workspace, None, parent)?;
        if current != revision.sha {
            git(&session.repo(), &["merge-base", "--is-ancestor", &current, &revision.sha])
                .map_err(|_| "Build worktree не является предком новой ревизии; требуется новая сессия без force".to_string())?;
            git(&workspace, &["checkout", "--detach", &revision.sha])?;
        }
        clean_worktree_in(session, &workspace, &revision.sha, parent)?;
        return Ok((workspace, true));
    }
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    git(&session.repo(), &["-c", "submodule.recurse=false", "worktree", "add", "--detach", "--", &git_path_argument(&workspace)?, &revision.sha])?;
    clean_worktree_in(session, &workspace, &revision.sha, parent)?;
    Ok((workspace, false))
}

struct FetchedTarget {
    sha: String,
    commit_date: String,
    tree_sha: String,
}

fn fetch_remote(session: &Session, cancel: &AtomicBool) -> Result<(), String> {
    let repo = session.repo();
    let mut args = vec!["fetch".to_string()];
    if session.tracked_sha.is_none() { args.push("--depth=1".into()); }
    args.extend(["--no-tags".into(), "--no-recurse-submodules".into(), "--refmap=".into(), "origin".into(), format!("refs/heads/{}", session.branch)]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    network_git(&repo, &refs, || cancel.load(Ordering::Relaxed), |_| {})?;
    Ok(())
}

fn resolve_target(repo: &Path) -> Result<FetchedTarget, String> {
    let details = git(repo, &["show", "-s", "--format=%H%x09%cI%x09%T", "FETCH_HEAD^{commit}"])?;
    let mut columns = details.split('\t');
    let sha = columns.next().ok_or("Некорректные данные коммита")?;
    let commit_date = columns.next().ok_or("Некорректные данные коммита")?;
    let tree_sha = columns.next().ok_or("Некорректные данные коммита")?;
    if columns.next().is_some() || !valid_sha(sha) || !valid_sha(tree_sha) {
        return Err("GitHub вернул некорректные метаданные коммита".into());
    }
    Ok(FetchedTarget { sha: sha.to_string(), commit_date: commit_date.to_string(), tree_sha: tree_sha.to_string() })
}

fn checked_tree_paths(entries: &str) -> Result<Vec<String>, String> {
    entries.split('\0').filter(|entry| !entry.is_empty()).map(|entry| {
        let (metadata, path) = entry.split_once('\t').ok_or("Некорректная запись Git tree")?;
        if !metadata.starts_with("100644 blob ") && !metadata.starts_with("100755 blob ") {
            return Err("В DEV запрещены символические ссылки и подмодули".into());
        }
        if path.is_empty() { return Err("Git tree содержит пустой путь".into()); }
        Ok(path.to_string())
    }).collect()
}

#[cfg(test)]
fn fetch_target(session: &Session, cancel: &AtomicBool) -> Result<FetchedTarget, String> {
    fetch_remote(session, cancel)?;
    resolve_target(&session.repo())
}

#[cfg(test)]
fn fetch_revision(session: &mut Session, initial: bool, cancel: &AtomicBool) -> Result<Option<Revision>, String> {
    let target = fetch_target(session, cancel)?;
    fetch_revision_at(session, initial, target)
}

fn fetch_revision_at(session: &mut Session, initial: bool, target: FetchedTarget) -> Result<Option<Revision>, String> {
    if session.project == "drmLLMstudio" && session.studio_contract_v2 {
        recover_studio_v2(session)?;
        sync_studio_running(session)?;
    }
    let repo = session.repo();
    let previous = session.tracked_sha.clone();
    let FetchedTarget { sha: target, commit_date, tree_sha } = target;
    let mut verified_worktrees = std::collections::BTreeSet::new();
    if let Some(current) = session.current_sha.clone() {
        // A failed candidate is preserved, but must not block a newer revision.
        if session.phase != "failed" || session.running_sha.as_deref() == Some(current.as_str()) || current == target {
            let workspace = session.workspace(&current);
            clean_worktree(session, &workspace, &current)?;
            verified_worktrees.insert(workspace);
        }
    }
    if session.project == "drmLLMstudio" {
        if let Some(published) = session.published_sha.clone() {
            let workspace = session.workspace(&published);
            if !verified_worktrees.contains(&workspace) {
                clean_worktree(session, &workspace, &published)?;
                verified_worktrees.insert(workspace.clone());
            }
            let marker = read_studio_marker(session)?;
            if session.studio_contract_v2 {
                if marker.as_ref().and_then(|value| value.get("contract")).and_then(|value| value.as_str()) != Some("dbm-dev-contract-v2") ||
                    marker.as_ref().and_then(|value| value.get("sourcePath")).and_then(|value| value.as_str()) != Some(format!("worktrees/{published}").as_str()) {
                    return Err("Studio ready v2 не совпадает с published worktree".into());
                }
            } else {
                let source = session.root.join("source");
                if !source.is_dir() || source_digest(&source)? != source_digest(&workspace)? {
                    return Err("Published Studio source изменён или отсутствует; watch остановлен без замены".into());
                }
                if marker.as_ref().and_then(|value| value.get("state")).and_then(|value| value.as_str()) != Some("ready") || marker.as_ref().and_then(|value| value.get("sha")).and_then(|value| value.as_str()) != Some(published.as_str()) {
                    return Err("Studio ready.json не совпадает с последней good generation".into());
                }
            }
            if marker.as_ref().and_then(|value| value.get("state")).and_then(|value| value.as_str()) != Some("ready") || marker.as_ref().and_then(|value| value.get("sha")).and_then(|value| value.as_str()) != Some(published.as_str()) {
                return Err("Studio ready.json не совпадает с published generation".into());
            }
        }
    }
    if let Some(pending) = session.queue.pending_sha() {
        if pending != target {
            git(&repo, &["merge-base", "--is-ancestor", pending, &target])
                .map_err(|_| "Очередь DEV переписана; требуется новая сессия без force".to_string())?;
        }
    }
    if session.failure.blocks(&target) {
        session.phase = "failed".into();
        session.operation = format!("Ревизия {target} ранее завершилась ошибкой; повторная сборка заблокирована до нового SHA");
        session.save()?;
        return Ok(None);
    }
    session.failure.allow(&target);
    if previous.as_deref() == Some(target.as_str()) && !initial { return Ok(None); }
    if let Some(old) = &previous {
        if old != &target { git(&repo, &["merge-base", "--is-ancestor", old, &target]).map_err(|_| "Ветка DEV переписана; требуется новая сессия без force".to_string())?; }
    }
    let entries = git(&repo, &["ls-tree", "-r", "-z", &target])?;
    let tree_paths = checked_tree_paths(&entries)?;
    let workspace = session.workspace(&target);
    if workspace.exists() {
        clean_worktree(session, &workspace, &target)?;
    } else {
        std::fs::create_dir_all(session.worktrees()).map_err(|e| e.to_string())?;
        git(&repo, &["-c", "submodule.recurse=false", "worktree", "add", "--detach", "--", &git_path_argument(&workspace)?, &target])?;
        clean_worktree(session, &workspace, &target)?;
    }
    let classification_base = if session.project == "drmBuildManager" {
        previous.clone().or_else(|| session.last_good_sha.clone())
    } else {
        session.last_good_sha.clone().or_else(|| previous.clone())
    };
    let changed_paths = if let Some(old) = &classification_base {
        let changed = git(&repo, &["diff", "--name-only", "-z", "--no-renames", old, &target])?;
        changed.split('\0').filter(|path| !path.is_empty()).map(str::to_string).collect()
    } else {
        tree_paths
    };
    let version = commit_version(&workspace, &target);
    session.tracked_sha = Some(target.clone());
    session.current_sha = Some(target.clone());
    let _ = session.queue.take();
    session.building_sha = None;
    session.restart_deferred_reason = None;
    session.phase = "updating".into();
    session.save()?;
    Ok(Some(Revision { sha: target, previous: classification_base, workspace, commit_date, version, changed_paths, tree_sha: Some(tree_sha) }))
}

fn queue_remote_revision<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, active_sha: &str, cancel: &AtomicBool, probe_started: std::time::Instant) -> Result<bool, String> {
    let network_started = std::time::Instant::now();
    let network = fetch_remote(session, cancel);
    let network_ms = network_started.elapsed().as_millis() as u64;
    let local_started = std::time::Instant::now();
    let result = (|| -> Result<bool, String> {
        network?;
        let target = resolve_target(&session.repo())?.sha;
        if target == active_sha {
            if let Some(pending) = session.queue.pending_sha() {
                git(&session.repo(), &["merge-base", "--is-ancestor", pending, &target])
                    .map_err(|_| "Очередь DEV переписана во время сборки; требуется новая сессия без force".to_string())?;
            }
            return Ok(false);
        }
        if session.failure.blocks(&target) {
            return Ok(false);
        }
        git(&session.repo(), &["merge-base", "--is-ancestor", active_sha, &target])
            .map_err(|_| "Ветка DEV переписана во время сборки; требуется новая сессия без force".to_string())?;
        if let Some(pending) = session.queue.pending_sha() {
            if pending != target {
                git(&session.repo(), &["merge-base", "--is-ancestor", pending, &target])
                    .map_err(|_| "Очередь DEV переписана; кандидаты сохранены без переключения".to_string())?;
            }
        }
        let offer = session.queue.offer(active_sha, &target);
        if matches!(offer, QueueOffer::Duplicate | QueueOffer::Rejected) {
            return Ok(false);
        }
        session.operation = format!("Core build продолжается · latest-wins очередь: {target}");
        session.save()?;
        publish(inner, session, generation);
        record(app, inner, session, generation, "queue", format!("Latest-wins · активная сборка {active_sha} · очередь {target} · coalesced {}", session.queue.coalesced_count()), None);
        Ok(true)
    })();
    let local_ms = local_started.elapsed().as_millis() as u64;
    record_stage_breakdown(inner, generation, "git.queue", active_sha, if result.is_ok() { "ok" } else { "error" }, probe_started.elapsed().as_millis() as u64, None, Some(network_ms), Some(local_ms));
    result
}

fn verify_frontend_files(session: &Session, revision: &Revision, files: &BTreeMap<String, String>) -> Result<bool, String> {
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    let content_key = build_graph::digest(&serde_json::to_vec(files).map_err(|e| e.to_string())?);
    let directory = session.cache().join("frontend");
    let receipt = directory.join(format!("{content_key}.json"));
    let legacy = directory.join(format!("{}.json", revision.sha));
    if receipt.is_file() {
        let old: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(&receipt).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if &old == files { return Ok(true); }
        return Err("Frontend cache receipt не совпадает с проверенными файлами".into());
    }
    if legacy.is_file() {
        let old: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(&legacy).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if &old != files { return Err("Frontend cache receipt не совпадает с проверенными файлами".into()); }
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        write_json(&receipt, files)?;
        return Ok(true);
    }
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    write_json(&receipt, files)?;
    Ok(false)
}

fn verify_frontend(session: &Session, revision: &Revision) -> Result<bool, String> {
    let mut files = BTreeMap::new();
    for name in ["index.html", "style.css", "app.js", "dev-runtime.js"] {
        let path = revision.workspace.join("portable-next/ui").join(name);
        let bytes = std::fs::read(&path).map_err(|e| format!("Frontend {name}: {e}"))?;
        files.insert(name.to_string(), build_graph::digest(&bytes));
    }
    verify_frontend_files(session, revision, &files)
}

fn hidden_command(executable: &str) -> Command {
    let mut command = Command::new(executable);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

fn tool_output(executable: &str, args: &[&str]) -> Result<String, String> {
    let output = hidden_command(executable).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{executable}: {e}"))?;
    if !output.status.success() { return Err(format!("{executable}: {}", String::from_utf8_lossy(&output.stderr).trim())); }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

fn add_input_bytes(inputs: &mut BTreeMap<String, String>, root: &Path, path: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    let canonical = path.canonicalize().map_err(|e| format!("Compile input {}: {e}", path.display()))?;
    if !canonical.starts_with(root) { return Err(format!("Compile input вне workspace: {}", path.display())); }
    let metadata = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() { return Err(format!("Compile input не является обычным файлом: {}", path.display())); }
    let relative = canonical.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
    let bytes = std::fs::read(&canonical).map_err(|e| format!("Compile input {}: {e}", canonical.display()))?;
    inputs.insert(relative, build_graph::digest(&bytes));
    Ok((canonical, bytes))
}

fn add_input(inputs: &mut BTreeMap<String, String>, root: &Path, path: &Path) -> Result<PathBuf, String> {
    add_input_bytes(inputs, root, path).map(|(canonical, _)| canonical)
}

fn add_input_tree(inputs: &mut BTreeMap<String, String>, root: &Path, path: &Path) -> Result<(), String> {
    let canonical = path.canonicalize().map_err(|e| format!("Compile input directory {}: {e}", path.display()))?;
    if !canonical.starts_with(root) || !canonical.is_dir() { return Err(format!("Некорректный compile input directory: {}", path.display())); }
    let mut entries = std::fs::read_dir(&canonical).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        if file_type.is_symlink() { return Err(format!("Symlink в compile inputs: {}", entry.path().display())); }
        if file_type.is_dir() { add_input_tree(inputs, root, &entry.path())?; }
        else if file_type.is_file() { add_input(inputs, root, &entry.path())?; }
        else { return Err(format!("Неподдерживаемый compile input: {}", entry.path().display())); }
    }
    Ok(())
}

fn macro_literals(source: &str, name: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut offset = 0;
    while let Some(found) = source[offset..].find(name) {
        let start = offset + found + name.len();
        offset = start;
        let Some(after) = source[start..].trim_start().strip_prefix('(') else { continue };
        let Some(after) = after.trim_start().strip_prefix('"') else { continue };
        if let Some(end) = after.find('"') {
            values.push(after[..end].replace("\\\\", "\\"));
            offset = source.len() - after.len() + end + 1;
        }
    }
    values
}

fn module_declarations(source: &str) -> Vec<(String, Option<String>)> {
    let lines: Vec<&str> = source.lines().collect();
    let mut modules = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let rest = trimmed.strip_prefix("mod ").or_else(|| trimmed.strip_prefix("pub mod ")).or_else(|| trimmed.strip_prefix("pub(crate) mod "));
        let Some(rest) = rest else { continue };
        let Some(identifier) = rest.strip_suffix(';').map(str::trim) else { continue };
        if identifier.is_empty() || !identifier.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { continue; }
        let explicit = lines[..index].iter().rev().find(|line| !line.trim().is_empty()).and_then(|line| {
            let value = line.trim().strip_prefix("#[path = \"")?.strip_suffix("\"]")?;
            Some(value.to_string())
        });
        modules.push((identifier.to_string(), explicit));
    }
    modules
}

fn collect_rust(inputs: &mut BTreeMap<String, String>, seen: &mut std::collections::BTreeSet<PathBuf>, root: &Path, path: &Path) -> Result<(), String> {
    let (canonical, bytes) = add_input_bytes(inputs, root, path)?;
    if !seen.insert(canonical.clone()) { return Ok(()); }
    let source = std::str::from_utf8(&bytes).map_err(|e| format!("Rust input {}: {e}", canonical.display()))?;
    for name in ["include_bytes!", "include_str!"] {
        for include in macro_literals(&source, name) {
            add_input(inputs, root, &canonical.parent().ok_or("Нет каталога Rust input")?.join(include))?;
        }
    }
    let parent = canonical.parent().ok_or("Нет каталога Rust module")?;
    let stem = canonical.file_stem().and_then(|value| value.to_str()).unwrap_or_default();
    let crate_root = matches!(canonical.file_name().and_then(|value| value.to_str()), Some("main.rs" | "build.rs" | "mod.rs"));
    for (identifier, explicit) in module_declarations(&source) {
        let candidates = if let Some(explicit) = explicit {
            vec![parent.join(explicit)]
        } else if crate_root {
            vec![parent.join(format!("{identifier}.rs")), parent.join(&identifier).join("mod.rs")]
        } else {
            vec![parent.join(stem).join(format!("{identifier}.rs")), parent.join(stem).join(&identifier).join("mod.rs")]
        };
        let Some(module) = candidates.iter().find(|candidate| candidate.is_file()) else {
            return Err(format!("Rust module {identifier} не найден рядом с {}", canonical.display()));
        };
        collect_rust(inputs, seen, root, module)?;
    }
    Ok(())
}

fn core_inputs(revision: &Revision) -> Result<BTreeMap<String, String>, String> {
    let root = revision.workspace.canonicalize().map_err(|e| e.to_string())?;
    let portable = root.join("portable-next");
    let mut inputs = BTreeMap::new();
    for name in ["Cargo.toml", "Cargo.lock", "build.rs"] {
        add_input(&mut inputs, &root, &portable.join(name))?;
    }
    if portable.join("capabilities").is_dir() { add_input_tree(&mut inputs, &root, &portable.join("capabilities"))?; }
    let mut seen = std::collections::BTreeSet::new();
    collect_rust(&mut inputs, &mut seen, &root, &portable.join("src/main.rs"))?;
    collect_rust(&mut inputs, &mut seen, &root, &portable.join("build.rs"))?;
    let (_, config_bytes) = add_input_bytes(&mut inputs, &root, &portable.join("tauri.conf.json"))?;
    let config: serde_json::Value = serde_json::from_slice(&config_bytes).map_err(|e| e.to_string())?;
    let frontend = config.get("build").and_then(|value| value.get("frontendDist")).and_then(|value| value.as_str()).ok_or("frontendDist отсутствует")?;
    add_input_tree(&mut inputs, &root, &portable.join(frontend))?;
    let icons = config.get("bundle").and_then(|value| value.get("icon")).and_then(|value| value.as_array()).ok_or("bundle.icon отсутствует")?;
    for icon in icons {
        let icon = icon.as_str().ok_or("Некорректный bundle.icon")?;
        add_input(&mut inputs, &root, &portable.join(icon))?;
    }
    for config in [root.join(".cargo/config.toml"), portable.join(".cargo/config.toml")] {
        if config.exists() { add_input(&mut inputs, &root, &config)?; }
    }
    Ok(inputs)
}

fn identity_digest(inputs: &BTreeMap<String, String>, target: &str, toolchain_sha256: &str, native_only: bool) -> Result<String, String> {
    let filtered: BTreeMap<&String, &String> = inputs.iter().filter(|(path, _)| {
        !native_only || !matches!(path.as_str(), "portable-next/ui/index.html" | "portable-next/ui/app.js" | "portable-next/ui/style.css")
    }).collect();
    let bytes = serde_json::to_vec(&("dbm-core-inputs-v3-live-dev", target, toolchain_sha256, filtered)).map_err(|e| e.to_string())?;
    Ok(build_graph::digest(&bytes))
}

fn toolchain_environment(vars: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>) -> Vec<(String, String)> {
    let mut values: Vec<(String, String)> = vars.into_iter().filter(|(key, _)| {
        let key = key.to_string_lossy();
        matches!(key.as_ref(), "RUSTFLAGS" | "CARGO_ENCODED_RUSTFLAGS" | "CARGO_BUILD_RUSTFLAGS" | "CARGO_BUILD_RUSTC" | "CARGO_BUILD_RUSTC_WRAPPER" | "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER" | "RUSTC_WRAPPER" | "RUSTC_WORKSPACE_WRAPPER" | "CC" | "CXX" | "CFLAGS" | "CXXFLAGS" | "CPPFLAGS" | "LDFLAGS" | "RC" | "RC_x86_64_pc_windows_msvc") ||
            key.starts_with("CARGO_PROFILE_LIVE_DEV_") ||
            (key.starts_with("CARGO_TARGET_") && (key.ends_with("_RUSTFLAGS") || key.ends_with("_LINKER")))
    }).map(|(key, value)| (key.to_string_lossy().into_owned(), value.to_string_lossy().into_owned())).collect();
    values.sort_by(|left, right| left.0.cmp(&right.0));
    values
}

fn core_linker_preference() -> Result<CoreLinkerPreference, String> {
    let Some(value) = std::env::var_os("DBM_DEV_LINKER") else { return Ok(CoreLinkerPreference::Default) };
    match value.to_str() {
        Some("auto") => Ok(CoreLinkerPreference::Default),
        Some("default") => Ok(CoreLinkerPreference::Default),
        Some("rust-lld") => Ok(CoreLinkerPreference::RustLld),
        _ => Err("DBM_DEV_LINKER должен быть auto, default или rust-lld".into()),
    }
}

fn target_env_key(target: &str, suffix: &str) -> String {
    format!("CARGO_TARGET_{}_{}", target.to_ascii_uppercase().replace('-', "_"), suffix)
}

fn has_explicit_linker(revision: &Revision, target: &str) -> Result<bool, String> {
    for name in [target_env_key(target, "LINKER"), target_env_key(target, "RUSTFLAGS")] {
        if std::env::var_os(&name).is_some() { return Ok(true); }
    }
    for name in ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS"] {
        if std::env::var_os(name).is_some() { return Ok(true); }
    }
    for config in [revision.workspace.join(".cargo/config.toml"), revision.workspace.join("portable-next/.cargo/config.toml")] {
        if config.exists() {
            let source = std::fs::read_to_string(config).map_err(|e| e.to_string())?.to_ascii_lowercase();
            if source.contains("linker") || source.contains("rustflags") { return Ok(true); }
        }
    }
    let cargo_home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
        std::env::var_os("USERPROFILE").map(|value| PathBuf::from(value).join(".cargo"))
    }).or_else(|| {
        std::env::var_os("HOME").map(|value| PathBuf::from(value).join(".cargo"))
    });
    if let Some(cargo_home) = cargo_home {
        for config in [cargo_home.join("config.toml"), cargo_home.join("config")] {
            if config.exists() {
                let source = std::fs::read_to_string(config).map_err(|e| e.to_string())?.to_ascii_lowercase();
                if source.contains("linker") || source.contains("rustflags") { return Ok(true); }
            }
        }
    }
    Ok(false)
}

#[cfg(windows)]
fn probe_rust_lld(target: &str) -> Result<(PathBuf, String), String> {
    let sysroot = PathBuf::from(tool_output("rustc", &["+1.100.1", "--print", "sysroot"])?);
    let executable = sysroot.join("lib").join("rustlib").join(target).join("bin").join("rust-lld.exe");
    if !executable.is_file() { return Err("rust-lld.exe отсутствует в pinned toolchain".into()); }
    let sysroot = sysroot.canonicalize().map_err(|e| e.to_string())?;
    let executable = executable.canonicalize().map_err(|e| e.to_string())?;
    if !executable.starts_with(&sysroot) { return Err("rust-lld.exe находится вне pinned toolchain".into()); }
    let program = executable.to_str().ok_or("Некорректный путь rust-lld.exe")?;
    let version = tool_output(program, &["-flavor", "link", "--version"])?;
    if !version.to_ascii_uppercase().contains("LLD") { return Err("rust-lld.exe вернул некорректную версию".into()); }
    Ok((executable, version))
}

fn select_core_linker(revision: &Revision, target: &str, preference: CoreLinkerPreference) -> Result<CoreLinker, String> {
    if preference == CoreLinkerPreference::Default { return Ok(CoreLinker::Default); }
    if has_explicit_linker(revision, target)? {
        if preference == CoreLinkerPreference::RustLld {
            return Err("Явный rust-lld конфликтует с существующей конфигурацией linker/RUSTFLAGS".into());
        }
        return Ok(CoreLinker::Default);
    }
    #[cfg(not(windows))]
    {
        if preference == CoreLinkerPreference::RustLld { return Err("rust-lld доступен только для Windows MSVC DEV".into()); }
        return Ok(CoreLinker::Default);
    }
    #[cfg(windows)]
    {
        if target != "x86_64-pc-windows-msvc" {
            if preference == CoreLinkerPreference::RustLld { return Err("rust-lld поддержан только для x86_64-pc-windows-msvc".into()); }
            return Ok(CoreLinker::Default);
        }
        match probe_rust_lld(target) {
            Ok((executable, version)) => Ok(CoreLinker::RustLld { executable, version }),
            Err(error) if preference == CoreLinkerPreference::RustLld => Err(error),
            Err(_) => Ok(CoreLinker::Default),
        }
    }
}

fn core_key(_session: &Session, revision: &Revision) -> Result<CoreIdentity, String> {
    let tree = match &revision.tree_sha {
        Some(tree) => tree.clone(),
        None => git(&revision.workspace, &["rev-parse", "HEAD^{tree}"])?,
    };
    let rustc = tool_output("rustc", &["+1.100.1", "-vV"])?;
    let cargo = tool_output("cargo", &["+1.100.1", "--version"])?;
    let host = rustc.lines().find_map(|line| line.strip_prefix("host: ")).ok_or("rustc host отсутствует")?.to_string();
    let target = std::env::var("CARGO_BUILD_TARGET").unwrap_or(host);
    let linker = select_core_linker(revision, &target, core_linker_preference()?)?;
    let mut toolchain = format!("{rustc}\n{cargo}\ntarget={target}\nos={}\narch={}", std::env::consts::OS, std::env::consts::ARCH);
    for (name, value) in toolchain_environment(std::env::vars_os()) {
        toolchain.push_str(&format!("\n{name}={value}"));
    }
    if let CoreLinker::RustLld { executable, version } = &linker {
        toolchain.push_str(&format!("\nDBM_DEV_LINKER=rust-lld\nlinker={}\nversion={version}\nflavor=lld-link", executable.display()));
    }
    let toolchain_sha256 = build_graph::digest(toolchain.as_bytes());
    let inputs = core_inputs(revision)?;
    let key = identity_digest(&inputs, &target, &toolchain_sha256, false)?;
    let native_key = identity_digest(&inputs, &target, &toolchain_sha256, true)?;
    let frontend_inputs = ["index.html", "style.css", "app.js", "dev-runtime.js"].into_iter().map(|name| {
        let path = format!("portable-next/ui/{name}");
        let digest = inputs.get(&path).cloned().ok_or_else(|| format!("Frontend input отсутствует: {path}"))?;
        Ok((name.to_string(), digest))
    }).collect::<Result<BTreeMap<_, _>, String>>()?;
    Ok(CoreIdentity { key, native_key, tree, target, toolchain_sha256, frontend_inputs, linker })
}

fn verified_paths(session: &Session, key: &str) -> Result<(PathBuf, PathBuf), String> {
    if !valid_digest(key) { return Err("Некорректный ключ Core cache".into()); }
    let directory = session.cache().join("verified").join(key);
    let executable = directory.join(format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX));
    Ok((directory.join("receipt.json"), executable))
}

fn read_core_cache(session: &Session, revision: &Revision, identity: &CoreIdentity, cache_key: &str, expected_key: Option<&str>, expected_source: Option<&str>, reuse: CoreReuse) -> Result<CoreCacheHit, String> {
    let started = std::time::Instant::now();
    let (receipt_path, executable) = verified_paths(session, cache_key)?;
    let receipt: CoreReceipt = serde_json::from_slice(&std::fs::read(&receipt_path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let expected_name = format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX);
    if receipt.schema_version != 2 || !valid_digest(&receipt.key) || !valid_sha(&receipt.source_sha) || !valid_sha(&receipt.tree_sha) || receipt.native_key != identity.native_key || receipt.target != identity.target || receipt.toolchain_sha256 != identity.toolchain_sha256 || receipt.executable != expected_name {
        return Err("Core cache receipt относится к другому входу или имеет некорректную provenance".into());
    }
    if expected_key.is_some_and(|key| receipt.key != key) || expected_source.is_some_and(|sha| receipt.source_sha != sha) {
        return Err("Core cache receipt не совпадает с prepared Core identity".into());
    }
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    if receipt.source_sha != revision.sha {
        let source = session.workspace(&receipt.source_sha);
        clean_worktree(session, &source, &receipt.source_sha)?;
    }
    let actual = file_sha256(&executable)?;
    if actual != receipt.executable_sha256 { return Err("SHA-256 кэшированного Core EXE не совпадает; кэш не принят".into()); }
    Ok(CoreCacheHit { source_sha: receipt.source_sha, key: receipt.key, native_key: receipt.native_key, cache_key: cache_key.to_string(), executable, duration_ms: started.elapsed().as_millis() as u64, reuse })
}

fn cached_core(session: &Session, revision: &Revision, identity: &CoreIdentity) -> Result<Option<CoreCacheHit>, String> {
    if let Some(prepared) = session.prepared_core.as_ref().filter(|candidate| candidate.native_key == identity.native_key) {
        return read_core_cache(session, revision, identity, &prepared.cache_key, Some(&prepared.key), Some(&prepared.source_sha), CoreReuse::Prepared).map(Some);
    }
    let (native_receipt, _) = verified_paths(session, &identity.native_key)?;
    if native_receipt.is_file() {
        return read_core_cache(session, revision, identity, &identity.native_key, None, None, CoreReuse::NativeCache).map(Some);
    }
    let (exact_receipt, _) = verified_paths(session, &identity.key)?;
    if exact_receipt != native_receipt && exact_receipt.is_file() {
        return read_core_cache(session, revision, identity, &identity.key, Some(&identity.key), None, CoreReuse::ExactCache).map(Some);
    }
    Ok(None)
}

fn existing_core(session: &Session, revision: &Revision, identity: &CoreIdentity) -> Result<CoreCacheHit, String> {
    let running_sha = session.running_sha.as_ref().ok_or("Нет running SHA для DEV")?;
    let key = session.last_good_key.as_ref().ok_or("Нет ключа verified Core")?;
    let native_key = session.last_good_native_key.as_deref().unwrap_or(&identity.native_key);
    if native_key != identity.native_key { return Err("Verified Core относится к другим native inputs".into()); }
    let running_workspace = session.workspace(running_sha);
    clean_worktree(session, &running_workspace, running_sha)?;
    for cache_key in [native_key, key.as_str()] {
        let (receipt_path, _) = verified_paths(session, cache_key)?;
        if receipt_path.is_file() {
            return read_core_cache(session, revision, identity, cache_key, Some(key), None, CoreReuse::Running);
        }
    }
    Err("Verified Core для running SHA не найден".into())
}

fn run_core_build<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, revision: &Revision, identity: &CoreIdentity, cancel: &AtomicBool) -> Result<CoreCacheHit, String> {
    let started = std::time::Instant::now();
    let (receipt_path, verified_exe) = verified_paths(session, &identity.native_key)?;
    let target = match &identity.linker { CoreLinker::Default => session.root.join("t"), CoreLinker::RustLld { .. } => session.root.join("t-rust-lld") };
    let target_reused = target.is_dir() && std::fs::read_dir(&target).is_ok_and(|mut entries| entries.next().is_some());
    let (build_workspace, _) = prepare_build_workspace(session, revision)?;
    session.target_reused = Some(target_reused);
    let build_revision = Revision { workspace: build_workspace.clone(), ..revision.clone() };
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(session.logs()).map_err(|e| e.to_string())?;
    let log_path = session.logs().join(format!("core-{}-{}.log", &revision.sha[..12], nonce()));
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let manifest = build_workspace.join("portable-next/Cargo.toml");
    let mut command = hidden_command("cargo");
    command.args(["+1.100.1", "build", "--profile", "live-dev", "--locked", "--manifest-path"]).arg(git_path_argument(&manifest)?)
        .current_dir(git_path_argument(&build_workspace)?)
        .env("CARGO_TARGET_DIR", git_path_argument(&target)?)
        .env("CARGO_INCREMENTAL", "1")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .env("CARGO_TERM_COLOR", "never")
        .env("DBM_CONFIG_DIR", session.data())
        .env("DBM_DEV_BUILD", "1")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let CoreLinker::RustLld { executable, .. } = &identity.linker {
        command.env(target_env_key(&identity.target, "LINKER"), git_path_argument(executable)?)
            .env("CARGO_ENCODED_RUSTFLAGS", "-Clinker-flavor=lld-link");
    }
    session.phase = "building".into();
    session.building_sha = Some(revision.sha.clone());
    session.prepared_core = None;
    session.restart_deferred_reason = None;
    session.operation = format!("Core: cargo build --profile live-dev --locked · incremental=1 · linker={} · stable worktree", identity.linker.name());
    session.compile_count = session.compile_count.saturating_add(1);
    session.save()?;
    publish(inner, session, generation);
    record(app, inner, session, generation, "build", format!("Core build started · {}", revision.sha), None);
    let cargo_start = std::time::Instant::now();
    #[cfg(windows)]
    let (mut child, _owned_job) = process_tree::Job::spawn(&mut command).map_err(|e| format!("Запуск Core build: {e}"))?;
    #[cfg(not(windows))]
    let mut child = command.spawn().map_err(|e| format!("Запуск Core build: {e}"))?;
    let stdout = child.stdout.take().ok_or("Core stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("Core stderr unavailable")?;
    let out_log = log.try_clone().map_err(|e| e.to_string())?;
    let err_log = log.try_clone().map_err(|e| e.to_string())?;
    let out = std::thread::spawn(move || -> std::io::Result<()> { let mut reader = BufReader::new(stdout); let mut log = out_log; let mut bytes = Vec::new(); loop { bytes.clear(); let read = reader.read_until(b'\n', &mut bytes)?; if read == 0 { break; } log.write_all(&bytes)?; } log.flush() });
    let (progress_tx, progress_rx) = std::sync::mpsc::sync_channel::<String>(128);
    let err = std::thread::spawn(move || -> std::io::Result<_> {
        let mut reader=BufReader::new(stderr);
        let mut log=err_log;
        let mut bytes=Vec::new();
        let mut counts=dev_archive::CargoCounts::default();
        loop {
            bytes.clear();
            if reader.read_until(b'\n', &mut bytes)?==0 {break;}
            log.write_all(&bytes)?;
            let line=String::from_utf8_lossy(&bytes);
            let line=line.trim();
            counts.observe(line);
            if line.starts_with("Compiling ") || line.starts_with("Finished ") || line.starts_with("error:") || line.contains("DEV ACL ") {
                let _=progress_tx.try_send(line.chars().take(500).collect());
            }
        }
        let finished=std::time::Instant::now();
        log.flush()?;
        Ok((finished,counts))
    });
    let mut next_probe = started + POLL_INTERVAL;
    let (mut queue_polls,mut queued_revisions)=(0u32,0u32);
    let status = loop {
        for line in progress_rx.try_iter().take(128) { record(app, inner, session, generation, "build", line, None); }
        if std::time::Instant::now() >= next_probe {
            let probe_started = std::time::Instant::now();
            let queued = queue_remote_revision(app, inner, session, generation, &revision.sha, cancel, probe_started);
            queue_polls+=1;
            if matches!(&queued,Ok(true)) { queued_revisions+=1; }
            next_probe = std::time::Instant::now() + POLL_INTERVAL;
            if let Err(error) = queued {
                record(app, inner, session, generation, "queue", format!("Опрос очереди отложен; Core build продолжается: {error}"), None);
            }
        }
        if cancel.load(Ordering::Relaxed) { let _ = child.kill(); let _ = child.wait(); break Err("Core build остановлен пользователем".to_string()); }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(error) => { let _ = child.kill(); let _ = child.wait(); break Err(format!("Core build: {error}")); }
        }
        if started.elapsed() >= BUILD_TIMEOUT { let _ = child.kill(); let _ = child.wait(); break Err("Core build: превышен лимит 15 минут".into()); }
        wait_process_slice(&child, 100);
    };
    #[cfg(windows)]
    drop(_owned_job);
    let out_result = out.join().map_err(|_| "Core stdout reader panicked".to_string())?;
    let mut err_result = err.join().map_err(|_| "Core stderr reader panicked".to_string())?;
    if let Ok((_,counts))=&mut err_result {counts.set_queue(queue_polls,queued_revisions);}
    for line in progress_rx.try_iter() { record(app, inner, session, generation, "build", line, None); }
    // stderr closes with Cargo even while the worker is waiting on a Git poll.
    let cargo_ms=err_result.as_ref().map(|(end,_)|end.duration_since(cargo_start)).unwrap_or_else(|_|cargo_start.elapsed()).as_millis() as u64;
    let cargo_ok=status.as_ref().is_ok_and(|s|s.success()) && err_result.is_ok();
    archive_metric(session, StageMetric {
        sha:revision.sha.clone(), stage:if target_reused {"cargo.warm"}else{"cargo.cold"}.into(),
        duration_ms:cargo_ms,status:if cargo_ok {"ok"}else{"error"}.into(),cache_hit:None,network_ms:None,local_ms:None
    },err_result.as_ref().ok().map(|(_,counts)|counts.clone()));
    let status = status?;
    out_result.map_err(|e| format!("Журнал Core stdout: {e}"))?;
    err_result.map_err(|e| format!("Журнал Core stderr: {e}"))?;
    if !status.success() {
        #[cfg(test)]
        eprintln!("Core fixture failure: {status}\n{}", std::fs::read_to_string(&log_path).unwrap_or_default());
        return Err(format!("Core build завершился с ошибкой. Журнал: {}", log_path.display()));
    }
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    clean_worktree_in(session, &build_workspace, &revision.sha, &build_workspace.parent().ok_or("Нет каталога build worktree")?)?;
    let verified_identity = core_key(session, &build_revision)?;
    if verified_identity.key != identity.key || verified_identity.native_key != identity.native_key || verified_identity.toolchain_sha256 != identity.toolchain_sha256 || verified_identity.target != identity.target || verified_identity.tree != identity.tree {
        return Err("Реальные входы изменились во время Core build".into());
    }
    let built = target.join("live-dev").join(format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX));
    let hash = file_sha256(&built)?;
    let directory = receipt_path.parent().ok_or("Нет каталога verified Core")?;
    if verified_exe.parent() != Some(directory) { return Err("Некорректный каталог verified Core".into()); }
    let publish_started = std::time::Instant::now();
    let published = (|| -> Result<u64, String> {
        let staging = session.cache().join("staging").join(format!("{}-{}", identity.native_key, nonce()));
        std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        let staged_exe = staging.join(verified_exe.file_name().ok_or("Некорректное имя Core EXE")?);
        std::fs::copy(&built, &staged_exe).map_err(|e| e.to_string())?;
        if file_sha256(&staged_exe)? != hash { return Err("Изолированная копия Core EXE не прошла SHA-256".into()); }
        let duration_ms = started.elapsed().as_millis() as u64;
        let receipt = CoreReceipt { schema_version: 2, key: identity.key.clone(), native_key: identity.native_key.clone(), source_sha: revision.sha.clone(), tree_sha: identity.tree.clone(), target: identity.target.clone(), toolchain_sha256: identity.toolchain_sha256.clone(), executable_sha256: hash, executable: format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX), created_at: now(), duration_ms };
        write_json(&staging.join("receipt.json"), &receipt)?;
        if directory.exists() {
            if receipt_path.exists() { return Err("Принятый verified Core появился параллельно; новый кандидат не перезаписан".into()); }
            let quarantine = session.cache().join("quarantine").join(format!("{}-{}", identity.native_key, nonce()));
            std::fs::create_dir_all(quarantine.parent().ok_or("Нет каталога quarantine")?).map_err(|e| e.to_string())?;
            std::fs::rename(directory, &quarantine).map_err(|e| format!("Сохранение неполного verified Core: {e}"))?;
        }
        std::fs::create_dir_all(directory.parent().ok_or("Нет родительского каталога verified Core")?).map_err(|e| e.to_string())?;
        std::fs::rename(&staging, directory).map_err(|e| format!("Атомарная публикация verified Core: {e}"))?;
        Ok(duration_ms)
    })();
    record_stage(inner, generation, "candidate.publish", &revision.sha, if published.is_ok() { "ok" } else { "error" }, publish_started, None);
    let duration_ms = published?;
    session.building_sha = None;
    record(app, inner, session, generation, "cache", format!("Core EXE сохранён с проверенным SHA-256 · {}", verified_exe.display()), Some(duration_ms));
    Ok(CoreCacheHit { source_sha: revision.sha.clone(), key: identity.key.clone(), native_key: identity.native_key.clone(), cache_key: identity.native_key.clone(), executable: verified_exe, duration_ms, reuse: CoreReuse::Built })
}

fn health_file(session: &Session) -> Result<PathBuf, String> {
    Ok(session.logs().join(format!("dev-health-{}-{}.ready", std::process::id(), nonce())))
}

fn write_health_marker(path: &Path, root: &Path, pid: u32, dev: bool) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid DEV health marker")?;
    let name = path.file_name().and_then(|value| value.to_str()).ok_or("Invalid DEV health marker")?;
    if parent != root || !name.starts_with("dev-health-") || !name.ends_with(".ready") {
        return Err("Invalid DEV health marker".into());
    }
    let body = serde_json::to_vec(&serde_json::json!({"pid":pid,"mode":if dev{"dev"}else{"stable"}})).map_err(|e| e.to_string())?;
    let temporary = path.with_extension(format!("part-{}", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        std::fs::write(&temporary, body)?;
        std::fs::rename(&temporary, path)
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temporary); }
    result.map_err(|e| e.to_string())
}

pub(crate) fn publish_dev_health(path: &Path, root: &Path, dev: bool) -> Result<(), String> {
    write_health_marker(path, root, std::process::id(), dev)
}

fn wait_for_health(child: &mut std::process::Child, path: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let started = std::time::Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) { return Err("Перезапуск DEV остановлен".into()); }
        if path.is_file() {
            let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            if value.get("pid").and_then(|v| v.as_u64()) == Some(child.id() as u64) { return Ok(()); }
            return Err("Health-ответ принадлежит другому процессу".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? { return Err(format!("Новый процесс завершился до health ack: {status}")); }
        if started.elapsed() >= HEALTH_TIMEOUT { return Err("Ожидание health ack превысило 30 с".into()); }
        wait_process_slice(child, 100);
    }
}

fn health_command(session: &Session, executable: &Path, dev: bool, health: &Path) -> Result<Command, String> {
    if !executable.is_file() { return Err("EXE для перезапуска не найден".into()); }
    let mut command = Command::new(executable);
    command.current_dir(executable.parent().ok_or("Нет каталога EXE")?)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .env("DBM_DEV_HEALTH_ROOT", session.logs())
        .env("DBM_DEV_HEALTH_FILE", health)
        .env_remove("DBM_UPDATE_HEALTH_FILE")
        .env_remove("DBM_UPDATE_MODE");
    if dev {
        command.env("DBM_CONFIG_DIR", session.data())
            .env("DBM_DEV_SESSION", &session.root)
            .env("DBM_DEV_ROOT", session.root.parent().ok_or("Нет родительского каталога DEV")?)
            .env("DBM_DEV_STABLE_EXE", &session.stable_exe)
            .env("DBM_DEV_STABLE_CONFIG", &session.stable_config);
    } else {
        command.env("DBM_CONFIG_DIR", &session.stable_config)
            .env_remove("DBM_DEV_SESSION")
            .env_remove("DBM_DEV_ROOT")
            .env_remove("DBM_DEV_STABLE_EXE")
            .env_remove("DBM_DEV_STABLE_CONFIG");
    }
    Ok(command)
}

fn spawn_with_health(session: &Session, executable: &Path, dev: bool) -> Result<(std::process::Child, PathBuf), String> {
    let health = health_file(session)?;
    let mut command = health_command(session, executable, dev, &health)?;
    let child = command.spawn().map_err(|e| format!("Запуск перезапуска: {e}"))?;
    Ok((child, health))
}

fn rollback_child(child: &mut std::process::Child, health: &Path) {
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(health);
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum RestartOutcome {
    Restarted,
    AlreadyRunning,
    Deferred(String),
    Superseded(String),
}

fn verify_core_candidate(session: &Session, candidate: &CoreRestart) -> Result<(), String> {
    if !valid_sha(&candidate.sha) || !valid_sha(&candidate.source_sha) || !valid_digest(&candidate.key) || !valid_digest(&candidate.native_key) {
        return Err("Candidate identity имеет некорректный SHA или digest".into());
    }
    let target_workspace = session.workspace(&candidate.sha);
    clean_worktree(session, &target_workspace, &candidate.sha)?;
    let target_revision = Revision { sha: candidate.sha.clone(), previous: None, workspace: target_workspace, commit_date: String::new(), version: None, changed_paths: vec![], tree_sha: None };
    let target_identity = core_key(session, &target_revision)?;
    if target_identity.native_key != candidate.native_key {
        return Err("Candidate native identity не совпадает с target revision".into());
    }
    let source_identity = if candidate.source_sha == candidate.sha {
        target_identity.clone()
    } else {
        let source_workspace = session.workspace(&candidate.source_sha);
        clean_worktree(session, &source_workspace, &candidate.source_sha)?;
        let source_revision = Revision { sha: candidate.source_sha.clone(), previous: None, workspace: source_workspace, commit_date: String::new(), version: None, changed_paths: vec![], tree_sha: None };
        core_key(session, &source_revision)?
    };
    let (receipt_path, expected_executable) = verified_paths(session, &candidate.cache_key)?;
    let verified_root = session.cache().join("verified").canonicalize().map_err(|e| format!("Verified cache: {e}"))?;
    let expected = expected_executable.canonicalize().map_err(|e| format!("Candidate EXE: {e}"))?;
    let actual = candidate.executable.canonicalize().map_err(|e| format!("Candidate EXE: {e}"))?;
    if actual != expected || !actual.starts_with(&verified_root) || expected.parent().and_then(Path::parent) != Some(verified_root.as_path()) {
        return Err("Candidate EXE находится вне content-addressed verified cache".into());
    }
    let receipt_metadata = std::fs::symlink_metadata(&receipt_path).map_err(|e| e.to_string())?;
    let canonical_receipt = receipt_path.canonicalize().map_err(|e| e.to_string())?;
    if !receipt_metadata.is_file() || receipt_metadata.file_type().is_symlink() || canonical_receipt.parent() != expected.parent() {
        return Err("Candidate receipt подменён или находится вне verified cache".into());
    }
    let receipt: CoreReceipt = serde_json::from_slice(&std::fs::read(&canonical_receipt).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let expected_name = format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX);
    if receipt.schema_version != 2 || receipt.key != candidate.key || receipt.native_key != candidate.native_key || receipt.source_sha != candidate.source_sha || receipt.tree_sha != source_identity.tree || receipt.target != source_identity.target || receipt.toolchain_sha256 != source_identity.toolchain_sha256 || receipt.executable != expected_name || source_identity.key != candidate.key || source_identity.native_key != candidate.native_key || target_identity.target != source_identity.target || target_identity.toolchain_sha256 != source_identity.toolchain_sha256 {
        return Err("Candidate receipt не совпадает с source/target identity".into());
    }
    if file_sha256(&actual)? != receipt.executable_sha256 {
        return Err("Candidate EXE не прошёл повторную проверку SHA-256".into());
    }
    Ok(())
}

type FlushRequest = (String, std::sync::mpsc::Sender<Result<(), String>>);
static FLUSH: Mutex<Option<FlushRequest>> = Mutex::new(None);

fn flush_before_spawn(app: &tauri::AppHandle, session: &Session) -> Result<(), String> {
    if !session.native_dev { return Ok(()); }
    let id = nonce().to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let mut slot = FLUSH.lock().map_err(|e|e.to_string())?;
        if slot.is_some() { return Err("Сохранение DEV уже выполняется".into()); }
        *slot = Some((id.clone(),tx));
    }
    let result = app.emit("dev-checkpoint", &id).map_err(|e|e.to_string()).and_then(|_| {
        rx.recv_timeout(Duration::from_secs(8)).map_err(|_|"Интерфейс не подтвердил сохранение DEV".to_string())?
    });
    let mut slot = FLUSH.lock().map_err(|e|e.to_string())?;
    if slot.as_ref().is_some_and(|(key,_)|key==&id) { *slot=None; }
    result
}

fn native_archive() -> Result<(PathBuf,String),String> {
    let root = std::env::var_os("DBM_DEV_SESSION").map(PathBuf::from).ok_or("Нет процесса DEV")?;
    // Не загружаем весь журнал сборки при каждом автосохранении.
    let marker=std::fs::read(root.join("session.json")).map_err(|e|e.to_string())?;
    let session:Session=serde_json::from_slice(&marker).map_err(|e|e.to_string())?;
    let canonical=root.canonicalize().map_err(|e|e.to_string())?;
    if session.schema_version!=1 || session.project!="drmBuildManager" ||
        session.root!=root || !valid_branch(&session.branch) ||
        canonical.parent()!=Some(dev_root()?.as_path()) ||
        canonical.file_name().and_then(|v|v.to_str())!=Some(session.id.as_str()) ||
        session.id!=build_graph::digest(format!("{}\0{}",session.origin,session.branch).as_bytes())[..16] ||
        std::env::var_os("DBM_CONFIG_DIR").map(PathBuf::from).as_ref()!=Some(&session.data()) {
        return Err("Состояние доступно только внутри Builder DEV".into());
    }
    Ok((dev_archive::directory(&root)?,session.id))
}

#[tauri::command]
pub(crate) fn dev_checkpoint(window: tauri::Window, ui: serde_json::Value, request: Option<String>) -> Result<(),String> {
    let result = (|| -> Result<(),String> {
        let (dir,owner)=native_archive()?;
        let pos=window.outer_position().map_err(|e|e.to_string())?;
        let size=window.inner_size().map_err(|e|e.to_string())?;
        let maximized=window.is_maximized().map_err(|e|e.to_string())?;
        dev_archive::checkpoint(&dir,&owner,&serde_json::json!({"ui":ui,"geometry":{
            "x":pos.x,"y":pos.y,"width":size.width,"height":size.height,"maximized":maximized
        }}))
    })();
    if let Some(id)=request {
        let mut slot=FLUSH.lock().map_err(|e|e.to_string())?;
        if slot.as_ref().is_some_and(|(key,_)|key==&id) {
            if let Some((_,tx))=slot.take(){let _=tx.send(result.clone());}
        }
    }
    result
}

#[derive(Deserialize)]
struct DevGeometry { x:i32,y:i32,width:u32,height:u32,maximized:bool }

#[tauri::command]
pub(crate) fn dev_restore(window:tauri::Window, hot:bool) -> Result<serde_json::Value,String> {
    if std::env::var_os("DBM_DEV_SESSION").is_none(){return Ok(serde_json::Value::Null);}
    let (dir,owner)=native_archive()?;
    if hot {return Ok(serde_json::json!({"status":"hot"}));}
    let item=dev_archive::restore(&dir,&owner)?;
    if let Ok(g)=serde_json::from_value::<DevGeometry>(item["geometry"].clone()){
        if let Ok(monitors)=window.available_monitors(){
            for monitor in monitors {
                let origin=monitor.position();
                let size=monitor.size();
                if (0..i64::from(size.width)).contains(&(i64::from(g.x)-i64::from(origin.x)))
                    && (0..i64::from(size.height)).contains(&(i64::from(g.y)-i64::from(origin.y))) {
                    let w=g.width.max(640).min(size.width);
                    let h=g.height.max(400).min(size.height);
                    let x=g.x.min(origin.x.saturating_add((size.width-w) as i32));
                    let y=g.y.min(origin.y.saturating_add((size.height-h) as i32));
                    let _=window.unmaximize();
                    let _=window.set_size(tauri::PhysicalSize::new(w,h));
                    let _=window.set_position(tauri::PhysicalPosition::new(x,y));
                    break;
                }
            }
        }
        if g.maximized {let _=window.maximize();}
    }
    Ok(item)
}

fn metrics_dir(state:&DevState)->Result<PathBuf,String>{
    let inner=state.inner.lock().map_err(|e|e.to_string())?;
    let session=inner.session.as_ref().filter(|s|s.project=="drmBuildManager" && inner.snapshot.active).ok_or("Запустите Builder DEV")?;
    dev_archive::directory(&session.root)
}

#[tauri::command]
pub(crate) fn dev_history(state:tauri::State<'_,DevState>)->Result<Vec<dev_archive::Update>,String>{
    dev_archive::read(&metrics_dir(&state)?)
}

#[tauri::command]
pub(crate) fn dev_ui_metric(state:tauri::State<'_,DevState>,sha:String,stage:String,duration_ms:u64)->Result<(),String>{
    if !matches!(stage.as_str(),"ui.restore"|"ui.backup"|"ui.empty"|"ui.invalid"|"ui.css"|"ui.bundle") || duration_ms>3_600_000 {
        return Err("Некорректный этап интерфейса".into());
    }
    let dir=metrics_dir(&state)?;
    let snapshot=state.inner.lock().map_err(|e|e.to_string())?.snapshot.clone();
    if !snapshot.can_return_stable || (snapshot.sha!=sha && snapshot.running_sha!=sha) {return Err("Ревизия уже сменилась".into());}
    let status=if stage=="ui.invalid" {"error"} else {"ok"};
    dev_archive::append(&dir,now(),StageMetric{stage,sha,status:status.into(),duration_ms,cache_hit:None,network_ms:None,local_ms:None})
}

#[tauri::command]
pub(crate) async fn dev_export(state:tauri::State<'_,DevState>)->Result<String,String>{
    let dir=metrics_dir(&state)?;
    tauri::async_runtime::spawn_blocking(move || -> Result<String,String>{
        let version=|name:&str| -> Option<String>{
            let ProbeResult::Version(raw)=probe_version_with_timeout(name,&["+1.100.1","--version"],Duration::from_secs(4)) else{return None};
            let v=raw.split_whitespace().nth(1)?;
            (v.len()<=24 && v.split('.').count()==3 && v.split('.').all(|s|s.parse::<u32>().is_ok())).then(||v.to_string())
        };
        #[cfg(windows)]
        let ram=process_tree::physical_mib();
        #[cfg(not(windows))]
        let ram:Option<u64>=None;
        let report=serde_json::json!({
            "schema":1,"exportedAt":now(),"builder":env!("CARGO_PKG_VERSION"),"profile":"live-dev",
            "system":{"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "ramMiB":ram,"parallelism":std::thread::available_parallelism().ok().map(|n|n.get())},
            "rustc":version("rustc"),"cargo":version("cargo"),"incremental":true,
            "updates":dev_archive::read(&dir)?
        });
        let path=dir.join(format!("Builder-DEV-{}.json",nonce()));
        write_json(&path,&report)?;
        Ok(external_path(&path).to_string_lossy().into_owned())
    }).await.map_err(|e|e.to_string())?
}

fn restart_dev(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, candidate: &CoreRestart, cancel: &AtomicBool, jobs: &Arc<Mutex<JobState>>) -> Result<RestartOutcome, String> {
    let verify_started = std::time::Instant::now();
    let verified = verify_core_candidate(session, candidate);
    record_stage(inner, generation, "restart.verify.initial", &candidate.sha, if verified.is_ok() { "ok" } else { "error" }, verify_started, None);
    verified?;
    let result = restart_dev_gated_with_spawn(app, inner, session, generation, candidate, cancel, |session| {
        let started = std::time::Instant::now();
        let flushed = flush_before_spawn(app, session);
        record_stage(inner, generation, "restart.checkpoint", &candidate.sha, if flushed.is_ok() { "ok" } else { "error" }, started, None);
        flushed?;
        spawn_with_health(session, &candidate.executable, true)
    }, |session, candidate| {
        let final_gate = session.phase == "restarting";
        if final_gate {
            let started = std::time::Instant::now();
            let verified = verify_core_candidate(session, candidate);
            record_stage(inner, generation, "restart.verify.final", &candidate.sha, if verified.is_ok() { "ok" } else { "error" }, started, None);
            verified?;
        }
        if !final_gate && dev_activation_pending() {
            return Ok(RestartGate::Deferred("Другое переключение DEV уже выполняется".into()));
        }
        if final_gate && DEV_ACTIVATION_GUARD.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return Ok(RestartGate::Deferred("Другое переключение DEV уже выполняется".into()));
        }
        let evaluation = (|| {
            let (running, updating) = {
                let job = jobs.lock().map_err(|e| e.to_string())?;
                (job.running, job.updating)
            };
            Ok(evaluate_restart(running, updating, launched_app_running()?, &candidate.sha, session.queue.pending_sha()))
        })();
        if final_gate && !matches!(&evaluation, Ok(RestartGate::Ready)) {
            DEV_ACTIVATION_GUARD.store(false, Ordering::SeqCst);
        }
        evaluation
    });
    if !matches!(&result, Ok(RestartOutcome::Restarted)) {
        DEV_ACTIVATION_GUARD.store(false, Ordering::SeqCst);
    }
    result
}

fn restart_dev_with_spawn<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, candidate: &CoreRestart, cancel: &AtomicBool, spawn: impl FnOnce(&Session) -> Result<(std::process::Child, PathBuf), String>) -> Result<(), String> {
    restart_dev_gated_with_spawn(app, inner, session, generation, candidate, cancel, spawn, |_, _| Ok(RestartGate::Ready)).map(|_| ())
}

fn restart_dev_gated_with_spawn<A: DevApp + ?Sized>(
    app: &A,
    inner: &Arc<Mutex<DevInner>>,
    session: &mut Session,
    generation: u64,
    candidate: &CoreRestart,
    cancel: &AtomicBool,
    spawn: impl FnOnce(&Session) -> Result<(std::process::Child, PathBuf), String>,
    gate: impl Fn(&Session, &CoreRestart) -> Result<RestartGate, String>,
) -> Result<RestartOutcome, String> {
    let started = std::time::Instant::now();
    let previous = RunningCore::capture(session);
    let result = (|| -> Result<RestartOutcome, String> {
        clean_worktree(session, &session.workspace(&candidate.sha), &candidate.sha)?;
        match gate(session, candidate)? {
            RestartGate::Ready => {}
            RestartGate::Deferred(reason) => {
                previous.clone().restore(session);
                session.phase = if session.running_sha.is_some() { "ready".into() } else { "pending".into() };
                session.operation = reason.clone();
                session.restart_deferred_reason = Some(reason.clone());
                session.save()?;
                record(app, inner, session, generation, "restart", reason.clone(), None);
                return Ok(RestartOutcome::Deferred(reason));
            }
            RestartGate::Superseded(reason) => {
                previous.clone().restore(session);
                session.phase = "updating".into();
                session.operation = reason.clone();
                session.save()?;
                record(app, inner, session, generation, "queue", reason.clone(), None);
                return Ok(RestartOutcome::Superseded(reason));
            }
        }
        session.phase = "restarting".into();
        session.operation = "Безопасный restart: кандидат проверен, ожидание health ack".into();
        session.restart_deferred_reason = None;
        session.save()?;
        publish(inner, session, generation);
        let health_started = std::time::Instant::now();
        let spawned = spawn(session);
        if spawned.is_err() {
            record_stage(inner, generation, "restart.health", &candidate.sha, "error", health_started, None);
        }
        let (mut child, health) = spawned?;
        let health_result = wait_for_health(&mut child, &health, cancel);
        record_stage(inner, generation, "restart.health", &candidate.sha, if health_result.is_ok() { "ok" } else { "error" }, health_started, None);
        match health_result {
            Ok(()) => match gate(session, candidate) {
                Ok(RestartGate::Ready) => {
                    activate_core(session, candidate);
                    session.phase = "ready".into();
                    session.operation = "DEV health ack получен; отслеживание GitHub продолжено".into();
                    if let Err(error) = session.save() {
                        rollback_child(&mut child, &health);
                        return Err(format!("Сохранение состояния после health ack: {error}"));
                    }
                    record(app, inner, session, generation, "restart", format!("DEV health ack получен · PID {}", child.id()), None);
                    Ok(RestartOutcome::Restarted)
                }
                Ok(RestartGate::Deferred(reason)) => {
                    rollback_child(&mut child, &health);
                    previous.clone().restore(session);
                    session.phase = if session.running_sha.is_some() { "ready".into() } else { "pending".into() };
                    session.operation = reason.clone();
                    session.restart_deferred_reason = Some(reason.clone());
                    session.save()?;
                    record(app, inner, session, generation, "restart", reason.clone(), None);
                    Ok(RestartOutcome::Deferred(reason))
                }
                Ok(RestartGate::Superseded(reason)) => {
                    rollback_child(&mut child, &health);
                    previous.clone().restore(session);
                    session.phase = "updating".into();
                    session.operation = reason.clone();
                    session.save()?;
                    record(app, inner, session, generation, "queue", reason.clone(), None);
                    Ok(RestartOutcome::Superseded(reason))
                }
                Err(error) => {
                    rollback_child(&mut child, &health);
                    Err(error)
                }
            },
            Err(error) => {
                rollback_child(&mut child, &health);
                Err(error)
            }
        }
    })();
    match result {
        Ok(outcome) => {
            let status = match &outcome { RestartOutcome::Restarted | RestartOutcome::AlreadyRunning => "ok", RestartOutcome::Deferred(_) => "deferred", RestartOutcome::Superseded(_) => "superseded" };
            record_stage(inner, generation, "restart.gate", &candidate.sha, status, started, None);
            if matches!(outcome,RestartOutcome::Restarted) { app.exit_app(0); }
            Ok(outcome)
        }
        Err(error) => {
            record_stage(inner, generation, "restart.gate", &candidate.sha, "error", started, None);
            previous.restore(session);
            session.building_sha = None;
            session.phase = if session.running_sha.is_some() { "ready".into() } else { "failed".into() };
            session.operation = if session.running_sha.is_some() { "Предыдущий DEV сохранён; restart не выполнен".into() } else { "DEV не запущен; restart не выполнен".into() };
            session.recovery = Some(error.clone());
            session.save()?;
            record(app, inner, session, generation, "recovery", format!("Restart отклонён; предыдущая версия сохранена: {error}"), None);
            Err(error)
        }
    }
}

fn return_stable(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, cancel: &AtomicBool) -> Result<(), String> {
    let executable = session.stable_exe.clone();
    return_stable_with_spawn(app, inner, session, generation, cancel, move |session| spawn_with_health(session, &executable, false))
}

fn return_stable_with_spawn<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, cancel: &AtomicBool, spawn: impl FnOnce(&Session) -> Result<(std::process::Child, PathBuf), String>) -> Result<(), String> {
    let (mut child, health) = spawn(session)?;
    match wait_for_health(&mut child, &health, cancel) {
        Ok(()) => {
            session.phase = "stopped".into();
            session.operation = "DEV остановлен; Stable запущен".into();
            if let Err(error) = session.save() {
                rollback_child(&mut child, &health);
                return Err(format!("Сохранение состояния Stable: {error}"));
            }
            record(app, inner, session, generation, "stable", format!("Stable health ack получен · PID {}", child.id()), None);
            app.exit_app(0);
            Ok(())
        }
        Err(error) => {
            rollback_child(&mut child, &health);
            session.phase = "ready".into();
            session.operation = "DEV остановлен; возврат к Stable не выполнен".into();
            session.recovery = Some(error.clone());
            session.save()?;
            record(app, inner, session, generation, "recovery", format!("Возврат к Stable отклонён; DEV сохранён: {error}"), None);
            Err(error)
        }
    }
}

fn studio_path_kind(path: &str) -> &'static str {
    if path.starts_with("tools/llama-native/") || path.starts_with("crates/drm-llm/") { return "runtime"; }
    if path == "TEAM_PROTOCOL.md" { return "metadata"; }
    if path.starts_with("docs/") || path.starts_with("tests/") || path.starts_with("tools/") || path.starts_with(".github/") || path.starts_with("release/") || matches!(path, "AGENTS.md" | "README.md" | "ROADMAP.md") { return "metadata"; }
    if path.starts_with("apps/desktop/src/") || path.starts_with("packages/visual/") || matches!(path, "apps/desktop/dev/main.tsx" | "apps/desktop/dev/fixture.ts" | "apps/desktop/dev/native-services.ts" | "apps/desktop/dev/tsconfig.json" | "apps/desktop/package.json" | "apps/desktop/package-lock.json" | "apps/desktop/tsconfig.json") { return "frontend"; }
    if path.starts_with("apps/desktop/dev/") { return "runtime"; }
    "native"
}

#[cfg(test)]
fn studio_classification(paths: &[String], initial: bool) -> &'static str {
    if paths.is_empty() { return "none"; }
    if initial { return "frontend"; }
    let kinds: Vec<&str> = paths.iter().map(|path| studio_path_kind(path)).collect();
    if kinds.contains(&"runtime") { return "studio-runtime-pending"; }
    if kinds.contains(&"native") { return "studio-native-pending"; }
    if kinds.contains(&"frontend") { return "frontend"; }
    if kinds.iter().all(|kind| *kind == "metadata") { return "metadata"; }
    "studio-native-pending"
}

fn studio_inputs_key(files: &BTreeMap<String, String>, kinds: &[&str]) -> Result<String, String> {
    let filtered: BTreeMap<&String, &String> = files.iter().filter(|(path, _)| kinds.contains(&studio_path_kind(path))).collect();
    Ok(build_graph::digest(&serde_json::to_vec(&filtered).map_err(|e| e.to_string())?))
}

fn source_digest(root: &Path) -> Result<BTreeMap<String, String>, String> {
    fn walk(root: &Path, directory: &Path, files: &mut BTreeMap<String, String>) -> Result<(), String> {
        let mut entries = std::fs::read_dir(directory).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let relative = entry.path().strip_prefix(root).map_err(|e| e.to_string())?.to_path_buf();
            if relative == Path::new(".git") { continue; }
            let file_type = entry.file_type().map_err(|e| e.to_string())?;
            if file_type.is_symlink() { return Err(format!("Symlink в Studio source: {}", entry.path().display())); }
            if file_type.is_dir() { walk(root, &entry.path(), files)?; }
            else if file_type.is_file() {
                let canonical = entry.path().canonicalize().map_err(|e| e.to_string())?;
                let name = relative.to_string_lossy().replace('\\', "/");
                files.insert(name, file_sha256(&canonical)?);
            } else { return Err(format!("Неподдерживаемый Studio source entry: {}", entry.path().display())); }
        }
        Ok(())
    }
    let canonical = root.canonicalize().map_err(|e| format!("Studio source {}: {e}", root.display()))?;
    if !canonical.is_dir() { return Err(format!("Studio source не является каталогом: {}", root.display())); }
    let mut files = BTreeMap::new();
    walk(&canonical, &canonical, &mut files)?;
    Ok(files)
}

fn copy_source(source: &Path, destination: &Path) -> Result<(), String> {
    fn copy(root: &Path, source: &Path, destination: &Path) -> Result<(), String> {
        for entry in std::fs::read_dir(source).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let relative = entry.path().strip_prefix(root).map_err(|e| e.to_string())?.to_path_buf();
            if relative == Path::new(".git") { continue; }
            let file_type = entry.file_type().map_err(|e| e.to_string())?;
            if file_type.is_symlink() { return Err(format!("Symlink в Studio source: {}", entry.path().display())); }
            let target = destination.join(&relative);
            if file_type.is_dir() {
                std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                copy(root, &entry.path(), destination)?;
            } else if file_type.is_file() {
                if let Some(parent) = target.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
                std::fs::copy(entry.path(), target).map_err(|e| e.to_string())?;
            } else { return Err(format!("Неподдерживаемый Studio source entry: {}", entry.path().display())); }
        }
        Ok(())
    }
    if destination.exists() { return Err(format!("Studio staging уже существует: {}", destination.display())); }
    std::fs::create_dir(destination).map_err(|e| e.to_string())?;
    copy(source, source, destination)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StudioTransaction {
    previous_sha: Option<String>,
    target_sha: String,
    previous_marker: Option<serde_json::Value>,
    previous_publication_count: u64,
    backup: String,
    staging: String,
}

fn studio_transaction_path(session: &Session) -> PathBuf { session.root.join("studio-transaction.json") }

fn studio_marker(session: &Session, sha: &str, state: &str) -> Result<serde_json::Value, String> {
    let config = std::fs::read(session.repo().join("config")).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({"project":"drmLLMstudio","branch":session.branch,"sha":sha,"state":state,"origin":session.origin,"configSha256":build_graph::digest(&config)}))
}

fn read_studio_marker(session: &Session) -> Result<Option<serde_json::Value>, String> {
    let path = session.root.join("ready.json");
    if !path.exists() { return Ok(None); }
    let metadata = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 16384 {
        return Err("Studio ready.json должен быть обычным файлом до 16 KiB".into());
    }
    Ok(Some(serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?))
}

fn valid_sha(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn studio_marker_v2(session: &Session, revision: &Revision, state: &str, kind: &str) -> Result<serde_json::Value, String> {
    if !["frontend", "native", "runtime", "metadata"].contains(&kind) { return Err("Недопустимый Studio DEV kind".into()); }
    let changed_paths: Vec<String> = revision.changed_paths.iter().take(50).cloned().collect();
    for path in &changed_paths {
        let relative = Path::new(path);
        if path.is_empty() || path.len() > 240 || path.contains('\\') || relative.is_absolute() || relative.components().any(|part| !matches!(part, std::path::Component::Normal(_))) {
            return Err("Некорректный changedPaths в Studio DEV contract v2".into());
        }
    }
    let mut marker = studio_marker(session, &revision.sha, state)?;
    marker["contract"] = serde_json::Value::String("dbm-dev-contract-v2".into());
    marker["sourcePath"] = serde_json::Value::String(format!("worktrees/{}", revision.sha));
    marker["kind"] = serde_json::Value::String(kind.into());
    marker["changedPaths"] = serde_json::to_value(changed_paths).map_err(|e| e.to_string())?;
    Ok(marker)
}

fn read_studio_status(session: &Session) -> Result<Option<StudioStatus>, String> {
    let path = session.root.join("running.json");
    if !path.exists() { return Ok(None); }
    let metadata = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 16384 {
        return Err("Studio running.json должен быть обычным файлом до 16 KiB".into());
    }
    Ok(Some(serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?))
}

fn studio_inputs_equal(session: &Session, left: &str, right: &str, kinds: &[&str]) -> Result<bool, String> {
    if left == right { return Ok(true); }
    let left_workspace = session.workspace(left);
    let right_workspace = session.workspace(right);
    clean_worktree(session, &left_workspace, left)?;
    clean_worktree(session, &right_workspace, right)?;
    Ok(studio_inputs_key(&source_digest(&left_workspace)?, kinds)? == studio_inputs_key(&source_digest(&right_workspace)?, kinds)?)
}

fn verify_studio_artifact(session: &Session, status: &StudioStatus) -> Result<(), String> {
    let relative = status.artifact_path.as_deref().ok_or("Native running status не содержит artifactPath")?;
    let path = Path::new(relative);
    if path.is_absolute() || path.components().any(|part| !matches!(part, std::path::Component::Normal(_))) {
        return Err("Некорректный artifactPath в Studio running status".into());
    }
    let artifact = session.root.join(path);
    let canonical = artifact.canonicalize().map_err(|e| format!("Studio artifact: {e}"))?;
    let metadata = std::fs::symlink_metadata(&artifact).map_err(|e| e.to_string())?;
    if canonical != artifact || !canonical.starts_with(&session.root) || !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("Studio artifact escapes session или подменён ссылкой".into());
    }
    let expected = status.artifact_sha256.as_deref().filter(|value| valid_digest(value)).ok_or("Некорректный artifactSha256")?;
    if file_sha256(&artifact)? != expected { return Err("Studio artifact SHA-256 не совпадает с running status".into()); }
    Ok(())
}

fn studio_current_running(session: &Session) -> bool {
    session.running_sha.is_some() && session.running_sha == session.published_sha && session.studio_status.as_ref().is_some_and(|status| {
        status.state == "running" && status.source_sha == session.published_sha.clone().unwrap_or_default()
    })
}

fn sync_studio_running(session: &mut Session) -> Result<bool, String> {
    if !session.studio_contract_v2 { return Ok(false); }
    let Some(status) = read_studio_status(session)? else { return Ok(false); };
    if status.schema != "dbm-dev-running-v1" || status.contract != "dbm-dev-contract-v2" || status.project != "drmLLMstudio" ||
        !["running", "pending"].contains(&status.state.as_str()) || !["frontend", "native"].contains(&status.kind.as_str()) ||
        !valid_sha(&status.source_sha) || !valid_sha(&status.ready_sha) || status.generation == 0 {
        return Err("Некорректный Studio running status; last-good сохранён".into());
    }
    if let Some(previous) = &session.studio_status {
        if status.generation < previous.generation { return Err("Studio running generation регрессировал".into()); }
        if status.generation == previous.generation { return Ok(false); }
    }
    let published = session.published_sha.clone().ok_or("Studio running status получен без published SHA")?;
    if status.state == "pending" {
        if status.ready_sha != published || status.source_sha != published {
            return Err("Stale pending status отклонён".into());
        }
        session.studio_status = Some(status);
        session.phase = "pending".into();
        session.operation = "Studio A1 сообщил pending; последняя подтверждённая generation сохранена".into();
        session.recovery = Some("Pending A1 не меняет running_sha/last_good_sha; повторная публикация выполнится после нового ready".into());
        session.save()?;
        return Ok(true);
    }
    if status.kind == "frontend" {
        if status.source_sha != published || status.ready_sha != published { return Err("Stale frontend running status отклонён".into()); }
        let bundle = status.bundle_sha256.as_deref().filter(|value| valid_digest(value)).ok_or("Frontend running status без bundleSha256")?;
        let css = status.css_sha256.as_deref().filter(|value| valid_digest(value)).ok_or("Frontend running status без cssSha256")?;
        let _ = (bundle, css);
        let native_ready = match &session.running_sha {
            Some(running) => studio_inputs_equal(session, running, &published, &["native"])?,
            None => studio_inputs_key(&source_digest(&session.workspace(&published))?, &["native"])? == studio_inputs_key(&BTreeMap::new(), &["native"])?,
        };
        session.studio_status = Some(status);
        if native_ready {
            session.running_sha = Some(published.clone());
            session.last_good_sha = Some(published);
            session.phase = "ready".into();
            session.operation = "Studio A1 frontend running подтверждён; HMR без Rust compilation".into();
            session.recovery = None;
        } else {
            session.phase = "pending".into();
            session.operation = "Studio frontend running получен; native revision всё ещё pending".into();
        }
        session.save()?;
        return Ok(true);
    }
    if status.source_sha != published || status.ready_sha != status.source_sha { return Err("Native running status не привязан к своей ready generation".into()); }
    verify_studio_artifact(session, &status)?;
    if !studio_inputs_equal(session, &status.source_sha, &published, &["native"])? {
        return Err("Stale native running status: native input digest изменился".into());
    }
    let frontend_ready = studio_inputs_equal(session, &status.source_sha, &published, &["frontend"])?;
    session.running_sha = Some(status.source_sha.clone());
    session.last_good_sha = Some(status.source_sha.clone());
    session.studio_status = Some(status);
    session.phase = if frontend_ready { "ready".into() } else { "pending".into() };
    session.operation = if frontend_ready { "Studio A1 native artifact и running lifecycle подтверждены".into() } else { "Studio native running подтверждён; frontend revision pending".into() };
    session.recovery = None;
    session.save()?;
    Ok(true)
}

fn recover_studio_v2(session: &mut Session) -> Result<bool, String> {
    if !session.studio_contract_v2 { return Ok(false); }
    let Some(marker) = read_studio_marker(session)? else { return Ok(false); };
    if marker.get("contract").and_then(|value| value.as_str()).is_none() { return Ok(false); }
    if marker.get("contract").and_then(|value| value.as_str()) != Some("dbm-dev-contract-v2") {
        return Err("Неизвестный Studio DEV contract".into());
    }
    let sha = marker.get("sha").and_then(|value| value.as_str()).filter(|value| valid_sha(value)).ok_or("Некорректный SHA в Studio ready v2")?;
    let state = marker.get("state").and_then(|value| value.as_str()).unwrap_or_default();
    if !["ready", "updating"].contains(&state) || marker.get("project").and_then(|value| value.as_str()) != Some("drmLLMstudio") ||
        marker.get("branch").and_then(|value| value.as_str()) != Some(session.branch.as_str()) ||
        marker.get("origin").and_then(|value| value.as_str()) != Some(session.origin.as_str()) ||
        marker.get("sourcePath").and_then(|value| value.as_str()) != Some(format!("worktrees/{sha}").as_str()) ||
        !marker.get("kind").and_then(|value| value.as_str()).is_some_and(|kind| ["frontend", "native", "runtime", "metadata"].contains(&kind)) ||
        !marker.get("changedPaths").and_then(|value| value.as_array()).is_some_and(|paths| paths.len() <= 50 && paths.iter().all(|path| path.as_str().is_some_and(|path| !path.is_empty() && path.len() <= 240 && !path.contains('\\') && !Path::new(path).is_absolute() && Path::new(path).components().all(|part| matches!(part, std::path::Component::Normal(_)))))) {
        return Err("Некорректный Studio ready contract v2".into());
    }
    let base = studio_marker(session, sha, state)?;
    if marker.get("configSha256") != base.get("configSha256") { return Err("Studio ready config identity изменён".into()); }
    let workspace = session.workspace(sha);
    clean_worktree(session, &workspace, sha)?;
    let mut changed = false;
    if state == "updating" {
        let mut ready = marker.clone();
        ready["state"] = serde_json::Value::String("ready".into());
        write_json(&session.root.join("ready.json"), &ready)?;
        changed = true;
    }
    if session.published_sha.as_deref() != Some(sha) {
        session.published_sha = Some(sha.into());
        session.current_sha = Some(sha.into());
        session.tracked_sha = Some(sha.into());
        session.publication_count = session.publication_count.saturating_add(1);
        changed = true;
    }
    if matches!(session.phase.as_str(), "updating" | "building" | "restarting" | "starting") {
        session.phase = "pending".into();
        session.operation = "Studio worktree опубликован; ожидание validated A1 running status".into();
        changed = true;
    }
    if changed { session.save()?; }
    Ok(changed)
}

fn publish_studio_source_v2(session: &mut Session, revision: &Revision, kind: &str) -> Result<(), String> {
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    let ready = session.root.join("ready.json");
    write_json(&ready, &studio_marker_v2(session, revision, "updating", kind)?)?;
    if let Err(error) = write_json(&ready, &studio_marker_v2(session, revision, "ready", kind)?) {
        let _ = recover_studio_v2(session);
        return Err(error);
    }
    session.published_sha = Some(revision.sha.clone());
    session.publication_count = session.publication_count.saturating_add(1);
    session.phase = "pending".into();
    session.operation = format!("Studio {kind} worktree опубликован; running_sha изменится только после validated A1 status");
    session.recovery = Some("A1 build/running confirmation pending; предыдущий running и last-good сохранены".into());
    session.save()?;
    Ok(())
}

fn transaction_directory(session: &Session, name: &str) -> Result<PathBuf, String> {
    let path = Path::new(name);
    if path.components().count() != 1 || !name.starts_with(".studio-") { return Err("Некорректный путь Studio transaction".into()); }
    Ok(session.root.join(path))
}

fn valid_revision_option(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|sha| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
}

fn recover_studio_transaction(session: &mut Session) -> Result<Option<String>, String> {
    let path = studio_transaction_path(session);
    if !path.is_file() { return Ok(None); }
    let transaction: StudioTransaction = serde_json::from_slice(&std::fs::read(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if !valid_revision_option(&transaction.previous_sha) || !valid_revision_option(&Some(transaction.target_sha.clone())) {
        return Err("Некорректный SHA в Studio transaction".into());
    }
    let backup = transaction_directory(session, &transaction.backup)?;
    let staging = transaction_directory(session, &transaction.staging)?;
    let source = session.root.join("source");
    let ready = session.root.join("ready.json");
    let target_workspace = session.workspace(&transaction.target_sha);
    let target = (|| -> Result<BTreeMap<String, String>, String> {
        clean_worktree(session, &target_workspace, &transaction.target_sha)?;
        source_digest(&target_workspace)
    })();
    let marker = read_studio_marker(session)?;
    let source_files = if source.is_dir() { Some(source_digest(&source)?) } else { None };
    let completed = target.as_ref().is_ok_and(|expected| source_files.as_ref() == Some(expected)) && marker.as_ref().is_some_and(|value| {
        value.get("state").and_then(|value| value.as_str()) == Some("ready") && value.get("sha").and_then(|value| value.as_str()) == Some(transaction.target_sha.as_str())
    });
    if completed {
        session.published_sha = Some(transaction.target_sha.clone());
        session.running_sha = Some(transaction.target_sha.clone());
        session.last_good_sha = Some(transaction.target_sha.clone());
        session.current_sha = Some(transaction.target_sha.clone());
        session.tracked_sha = Some(transaction.target_sha.clone());
        session.publication_count = transaction.previous_publication_count.saturating_add(1);
        session.phase = "ready".into();
        session.recovery = Some(format!("Завершена подтверждённая Studio publication {}", transaction.target_sha));
        let _ = std::fs::remove_file(&path);
        if backup.exists() { let _ = std::fs::remove_dir_all(&backup); }
        if staging.exists() { let _ = std::fs::remove_dir_all(&staging); }
        session.save()?;
        return Ok(session.recovery.clone());
    }

    let previous_files = match &transaction.previous_sha {
        Some(sha) => {
            let workspace = session.workspace(sha);
            clean_worktree(session, &workspace, sha)?;
            Some(source_digest(&workspace)?)
        }
        None => None,
    };
    let source_is_previous = source_files.as_ref().is_some() && source_files == previous_files;
    if source.exists() && !source_is_previous {
        let preserved = session.logs().join(format!("recovered-studio-{}", nonce()));
        std::fs::create_dir_all(&preserved).map_err(|e| e.to_string())?;
        std::fs::rename(&source, preserved.join("source")).map_err(|e| format!("Сохранение pending Studio source: {e}"))?;
    }
    if backup.exists() {
        if source.exists() {
            let preserved = session.logs().join(format!("recovered-studio-backup-{}", nonce()));
            std::fs::rename(&backup, preserved).map_err(|e| e.to_string())?;
        } else {
            std::fs::rename(&backup, &source).map_err(|e| format!("Восстановление Studio source: {e}"))?;
        }
    }
    if let Some(previous) = &transaction.previous_marker {
        write_json(&ready, previous)?;
    } else if ready.exists() {
        std::fs::remove_file(&ready).map_err(|e| e.to_string())?;
    }
    if transaction.previous_sha.is_some() && !source.is_dir() { return Err("Previous Studio source не восстановлен; transaction сохранён".into()); }
    session.published_sha = transaction.previous_sha.clone();
    session.running_sha = transaction.previous_sha.clone();
    session.last_good_sha = transaction.previous_sha.clone();
    session.current_sha = transaction.previous_sha.clone();
    session.tracked_sha = transaction.previous_sha.clone();
    session.publication_count = transaction.previous_publication_count;
    session.phase = if transaction.previous_sha.is_some() { "ready".into() } else { "starting".into() };
    session.recovery = Some(format!("Studio publication {} откачена; pending source сохранён", transaction.target_sha));
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    session.save()?;
    Ok(session.recovery.clone())
}

fn publish_studio_source(session: &mut Session, revision: &Revision) -> Result<(), String> {
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    let expected = source_digest(&revision.workspace)?;
    let source = session.root.join("source");
    let ready = session.root.join("ready.json");
    let previous_sha = session.published_sha.clone();
    let previous_marker = read_studio_marker(session)?;
    if source.exists() {
        let previous = previous_sha.as_ref().ok_or("Studio source существует без published SHA")?;
        let workspace = session.workspace(previous);
        clean_worktree(session, &workspace, previous)?;
        if source_digest(&source)? != source_digest(&workspace)? { return Err("Published Studio source изменён; замена заблокирована".into()); }
        if previous_marker.as_ref().and_then(|value| value.get("sha")).and_then(|value| value.as_str()) != Some(previous.as_str()) {
            return Err("ready.json не совпадает с published Studio SHA".into());
        }
    } else if previous_sha.is_some() {
        return Err("Published Studio source отсутствует".into());
    }
    let nonce = nonce();
    let staging = session.root.join(format!(".studio-staging-{nonce}"));
    let backup = session.root.join(format!(".studio-backup-{nonce}"));
    copy_source(&revision.workspace, &staging)?;
    if source_digest(&staging)? != expected { return Err("Studio staging digest не совпадает с worktree".into()); }
    let transaction = StudioTransaction { previous_sha: previous_sha.clone(), target_sha: revision.sha.clone(), previous_marker: previous_marker.clone(), previous_publication_count: session.publication_count, backup: backup.file_name().unwrap().to_string_lossy().into_owned(), staging: staging.file_name().unwrap().to_string_lossy().into_owned() };
    let transaction_path = studio_transaction_path(session);
    write_json(&transaction_path, &transaction)?;
    let result = (|| -> Result<(), String> {
        write_json(&ready, &studio_marker(session, &revision.sha, "updating")?)?;
        if source.exists() { std::fs::rename(&source, &backup).map_err(|e| format!("Сохранение previous Studio source: {e}"))?; }
        if let Err(error) = std::fs::rename(&staging, &source) {
            if backup.exists() && !source.exists() { let _ = std::fs::rename(&backup, &source); }
            return Err(format!("Установка Studio source: {error}"));
        }
        write_json(&ready, &studio_marker(session, &revision.sha, "ready")?)?;
        if source_digest(&source)? != expected { return Err("Studio source изменился во время publication".into()); }
        session.published_sha = Some(revision.sha.clone());
        session.running_sha = Some(revision.sha.clone());
        session.last_good_sha = Some(revision.sha.clone());
        session.current_sha = Some(revision.sha.clone());
        session.publication_count = transaction.previous_publication_count.saturating_add(1);
        session.phase = "ready".into();
        session.save()?;
        Ok(())
    })();
    if let Err(error) = result {
        let recovery = recover_studio_transaction(session);
        return match recovery {
            Ok(_) => Err(error),
            Err(recovery_error) => Err(format!("{error}; recovery: {recovery_error}")),
        };
    }
    let _ = std::fs::remove_file(&transaction_path);
    if backup.exists() { let _ = std::fs::remove_dir_all(&backup); }
    if staging.exists() { let _ = std::fs::remove_dir_all(&staging); }
    Ok(())
}

fn process_studio_revision<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, revision: &Revision, initial: bool, started: std::time::Instant) -> Result<bool, String> {
    if session.studio_contract_v2 {
        recover_studio_v2(session)?;
        sync_studio_running(session)?;
    }
    let already_processed = initial && session.published_sha.as_deref() == Some(revision.sha.as_str());
    let target_files = source_digest(&revision.workspace)?;
    let previous_files = match &session.published_sha {
        Some(sha) => source_digest(&session.workspace(sha))?,
        None => BTreeMap::new(),
    };
    let native_changed = studio_inputs_key(&target_files, &["native"])? != studio_inputs_key(&previous_files, &["native"])?;
    let runtime_changed = studio_inputs_key(&target_files, &["runtime"])? != studio_inputs_key(&previous_files, &["runtime"])?;
    let frontend_changed = studio_inputs_key(&target_files, &["frontend"])? != studio_inputs_key(&previous_files, &["frontend"])?;
    let classification = if already_processed {
        session.classification.as_str()
    } else if session.published_sha.is_none() {
        if session.studio_contract_v2 && native_changed { "studio-native-pending" } else { "frontend" }
    } else if runtime_changed {
        // Проверяем полный digest, даже когда список changedPaths обрезан.
        "studio-runtime-pending"
    } else if native_changed {
        "studio-native-pending"
    } else if frontend_changed {
        "frontend"
    } else {
        "metadata"
    };
    let classification = match classification {
        "frontend" => "frontend",
        "metadata" => "metadata",
        "none" => "none",
        "studio-runtime-pending" => "studio-runtime-pending",
        _ => "studio-native-pending",
    };
    session.commit_date = revision.commit_date.clone();
    session.version = revision.version.clone();
    session.classification = classification.into();
    session.changed_paths = revision.changed_paths.iter().take(50).cloned().collect();
    session.cache_hit = false;
    session.recovery = None;
    session.actions = match classification {
        "frontend" => vec!["Publish checked source to Studio A1; esbuild/HMR без Rust Core".into()],
        "metadata" => vec!["Metadata получена; ready generation A1 не меняется и esbuild не запускается".into()],
        "none" => vec!["Изменений нет".into()],
        "studio-runtime-pending" => vec!["A1 runtime изменён; текущая ready generation сохранена до explicit supervisor handoff".into()],
        _ => vec!["Studio Core/shell изменён; revision pending до явного A1 contract v2, verified new EXE и running-status handoff".into()],
    };
    if already_processed {
        if session.studio_contract_v2 {
            session.phase = if studio_current_running(session) { "ready".into() } else { "pending".into() };
        } else {
            session.phase = "ready".into();
        }
        session.operation = "Studio A1 generation уже опубликована; отслеживание GitHub и running status".into();
        session.last_duration_ms = Some(started.elapsed().as_millis() as u64);
        session.save()?;
        publish(inner, session, generation);
        return Ok(false);
    }
    let branch = session.branch.clone();
    record(app, inner, session, generation, "revision", format!("{} · {} · {}", revision.sha, classification, branch), Some(started.elapsed().as_millis() as u64));
    match classification {
        "frontend" => {
            if session.studio_contract_v2 {
                publish_studio_source_v2(session, revision, "frontend")?;
                session.operation = "Studio frontend worktree опубликован; A1 выполняет адресный esbuild/HMR без Rust".into();
            } else {
                publish_studio_source(session, revision)?;
                session.operation = "Studio source опубликован; A1 выполняет адресный frontend build/HMR".into();
                session.phase = "ready".into();
            }
        }
        "metadata" | "none" => {
            session.operation = "Studio metadata получена; опубликованная A1 generation и compilation counters не изменены".into();
            session.phase = if session.studio_contract_v2 && !studio_current_running(session) { "pending".into() } else { "ready".into() };
        }
        "studio-runtime-pending" => {
            session.operation = "Studio A1 runtime revision pending; last-good source остаётся опубликованным".into();
            session.phase = "pending".into();
            session.recovery = Some("Runtime handoff не выполнен; pending SHA и last-good source сохранены".into());
        }
        _ => {
            if session.studio_contract_v2 {
                publish_studio_source_v2(session, revision, "native")?;
                session.operation = "Studio native worktree опубликован; A1 выполняет addressed build и безопасный restart".into();
            } else {
                session.operation = "Studio Core/shell revision pending; старый EXE не перезапускается как будто он новый".into();
                session.phase = "pending".into();
                session.recovery = Some("Требуется явный A1 contract v2 с verified build и running-status handoff; last-good source сохранён".into());
            }
        }
    }
    session.last_duration_ms = Some(started.elapsed().as_millis() as u64);
    session.save()?;
    let operation = session.operation.clone();
    let duration = session.last_duration_ms;
    record(app, inner, session, generation, if classification == "frontend" { "frontend" } else { "studio" }, operation, duration);
    Ok(false)
}

fn restart_from_hit(session: &mut Session, revision: &Revision, identity: &CoreIdentity, hit: &CoreCacheHit) -> Result<CoreRestart, String> {
    let candidate = CoreRestart { sha: revision.sha.clone(), source_sha: hit.source_sha.clone(), key: hit.key.clone(), native_key: hit.native_key.clone(), cache_key: hit.cache_key.clone(), executable: hit.executable.clone() };
    if hit.key != identity.key {
        let changed = git(&session.repo(), &["diff", "--name-only", "-z", "--no-renames", &hit.source_sha, &revision.sha])?;
        let paths: Vec<String> = changed.split('\0').filter(|path| !path.is_empty()).map(str::to_string).collect();
        let classification = frontend_classification(&paths).ok_or("Core reuse отклонён: frontend provenance нельзя безопасно классифицировать")?;
        session.classification = classification.into();
        session.actions = actions_for(classification, false);
        session.actions.push("Сначала безопасный restart переиспользованного Core, затем актуальный frontend bundle".into());
    }
    session.prepared_core = Some(candidate.prepared());
    Ok(candidate)
}

fn process_once<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, initial: bool, cancel: &AtomicBool, cache_only: bool) -> Result<Option<CoreRestart>, String> {
    let started = std::time::Instant::now();
    let fetch_started = std::time::Instant::now();
    let network_started = std::time::Instant::now();
    let network = fetch_remote(session, cancel);
    let network_ms = network_started.elapsed().as_millis() as u64;
    let local_started = std::time::Instant::now();
    let fetched = match network {
        Ok(()) => match resolve_target(&session.repo()) {
            Ok(target) => fetch_revision_at(session, initial, target),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    let local_ms = local_started.elapsed().as_millis() as u64;
    let metric_sha = match &fetched {
        Ok(Some(revision)) => revision.sha.clone(),
        _ => session.current_sha.clone().unwrap_or_default(),
    };
    let fetch_stage = if matches!(&fetched, Ok(None)) { "git.poll" } else { "git.revision" };
    record_stage_breakdown(inner, generation, fetch_stage, &metric_sha, if fetched.is_ok() { "ok" } else { "error" }, fetch_started.elapsed().as_millis() as u64, None, Some(network_ms), Some(local_ms));
    let Some(revision) = fetched? else {
        if let Some(reason) = session.restart_deferred_reason.clone() {
            session.operation = reason;
            publish(inner, session, generation);
        } else if session.phase != "pending" {
            if session.phase != "failed" {
                session.phase = "ready".into();
                session.operation = format!("Отслеживание GitHub · интервал 8 с · последняя проверка UNIX {}", now());
            }
            publish(inner, session, generation);
        }
        return Ok(None);
    };
    if session.project == "drmLLMstudio" {
        if cache_only { return Err("Восстановление только из кэша доступно для Builder".into()); }
        return process_studio_revision(app, inner, session, generation, &revision, initial, started).map(|_| None);
    }
    let already_processed = initial && session.last_good_sha.as_deref() == Some(revision.sha.as_str());
    let identity_started = std::time::Instant::now();
    let target_identity = match core_key(session, &revision) {
        Ok(identity) => identity,
        Err(error) => {
            record_stage(inner, generation, "inputs.identity", &revision.sha, "error", identity_started, None);
            return Err(error);
        }
    };
    session.cache_key = Some(target_identity.key.clone());
    session.cache_native_key = Some(target_identity.native_key.clone());
    record_stage(inner, generation, "inputs.identity", &revision.sha, "ok", identity_started, None);
    let running_compatible = if let Some(running) = session.running_sha.clone() {
        if let Some(native_key) = session.last_good_native_key.clone() {
            native_key == target_identity.native_key
        } else {
            let workspace = session.workspace(&running);
            clean_worktree(session, &workspace, &running)?;
            let running_revision = Revision { sha: running, previous: None, workspace, commit_date: String::new(), version: None, changed_paths: vec![], tree_sha: None };
            let running_identity = core_key(session, &running_revision)?;
            session.last_good_native_key = Some(running_identity.native_key.clone());
            running_identity.native_key == target_identity.native_key
        }
    } else {
        false
    };
    let native_changed = !running_compatible;
    let path_classification = classify(&revision.changed_paths, revision.previous.is_none());
    let classification = if already_processed {
        match session.classification.as_str() {
            "frontend-css" => "frontend-css",
            "frontend-js" => "frontend-js",
            "frontend-html" => "frontend-html",
            "frontend-core" => "frontend-core",
            "metadata" => "metadata",
            "ci" => "ci",
            "external" => "external",
            "core" => "core",
            "full" => "full",
            _ => "none",
        }
    } else if !native_changed && session.running_sha.is_some() {
        frontend_classification(&revision.changed_paths).unwrap_or_else(|| {
            if matches!(path_classification, "metadata" | "ci" | "none") { path_classification } else { "external" }
        })
    } else {
        path_classification
    };
    let core_required = !running_compatible;
    if let Some(prepared) = session.prepared_core.clone() {
        if prepared.native_key != target_identity.native_key {
            session.prepared_core = None;
            record(app, inner, session, generation, "candidate-rejected", format!("Prepared Core {} отклонён для {}: native_key не совпадает", prepared.source_sha, revision.sha), None);
        } else if !core_required {
            session.prepared_core = None;
            record(app, inner, session, generation, "core-reuse", format!("Running Core уже совместим с {}; отдельный prepared candidate не требуется", revision.sha), None);
        }
    }
    if !core_required && !already_processed {
        record(app, inner, session, generation, "compilation-avoided", format!("Cargo не запущен: running Core совместим с {} по native_key", revision.sha), None);
    }
    session.commit_date = revision.commit_date.clone();
    session.version = revision.version.clone();
    session.classification = classification.into();
    session.changed_paths = revision.changed_paths.iter().take(50).cloned().collect();
    session.actions = actions_for(classification, core_required);
    session.cache_hit = false;
    session.recovery = None;
    session.last_duration_ms = Some(started.elapsed().as_millis() as u64);
    session.save()?;
    publish(inner, session, generation);
    let branch = session.branch.clone();
    record(app, inner, session, generation, "revision", format!("{} · {} · {}", revision.sha, classification, branch), Some(started.elapsed().as_millis() as u64));
    let frontend_started = std::time::Instant::now();
    let frontend_verified = verify_frontend_files(session, &revision, &target_identity.frontend_inputs);
    record_stage(inner, generation, "frontend.verify", &revision.sha, if frontend_verified.is_ok() { "ok" } else { "error" }, frontend_started, None);
    frontend_verified?;
    let mut restart = None;
    if core_required {
        session.building_sha = Some(revision.sha.clone());
        let cache_started = std::time::Instant::now();
        let cached = cached_core(session, &revision, &target_identity);
        record_stage(inner, generation, "cache.lookup", &revision.sha, if cached.is_ok() { "ok" } else { "error" }, cache_started, Some(cached.as_ref().is_ok_and(Option::is_some)));
        let cached = match cached {
            Ok(cached) => cached,
            Err(error) => {
                record(app, inner, session, generation, "candidate-rejected", error.clone(), None);
                return Err(error);
            }
        };
        let hit = match cached {
            Some(hit) => {
                session.cache_hit = true;
                session.building_sha = None;
                session.actions.push("Core cache hit: native inputs, provenance и SHA-256 EXE проверены; компиляция не запущена".into());
                hit
            }
            None => {
                if cache_only {
                    session.building_sha = None;
                    return Err("Восстановление DEV: совместимый проверенный Core отсутствует; автоматическая компиляция запрещена".into());
                }
                let build_started = std::time::Instant::now();
                let built = run_core_build(app, inner, session, generation, &revision, &target_identity, cancel);
                record_stage(inner, generation, "cargo.build", &revision.sha, if built.is_ok() { "ok" } else { "error" }, build_started, Some(false));
                built?
            }
        };
        if hit.reuse != CoreReuse::Built {
            let kind = if hit.reuse == CoreReuse::Prepared { "candidate-reuse" } else { "core-reuse" };
            record(app, inner, session, generation, kind, format!("Core reuse · source {} · target {} · cache {}", hit.source_sha, revision.sha, hit.cache_key), Some(hit.duration_ms));
            record(app, inner, session, generation, "compilation-avoided", format!("Cargo не запущен для {}; использован проверенный Core {}", revision.sha, hit.source_sha), None);
        }
        session.last_duration_ms = Some(hit.duration_ms);
        session.actions.push(format!("Verified Core: {}", hit.executable.display()));
        let candidate = restart_from_hit(session, &revision, &target_identity, &hit)?;
        restart = Some(candidate);
    } else if initial && !session.native_dev && session.running_sha.is_some() {
        let cache_started = std::time::Instant::now();
        let existing = existing_core(session, &revision, &target_identity);
        record_stage(inner, generation, "cache.existing", &revision.sha, if existing.is_ok() { "ok" } else { "error" }, cache_started, Some(true));
        let hit = existing?;
        session.cache_hit = true;
        session.last_duration_ms = Some(hit.duration_ms);
        session.actions.push("Повторный вход DEV: существующий verified Core проверен без компиляции".into());
        session.actions.push(format!("Verified Core: {}", hit.executable.display()));
        let candidate = restart_from_hit(session, &revision, &target_identity, &hit)?;
        restart = Some(candidate);
        record(app, inner, session, generation, "core-reuse", "Повторный вход DEV использует проверенный running Core".into(), Some(hit.duration_ms));
        record(app, inner, session, generation, "compilation-avoided", format!("Cargo не запущен при повторном входе DEV для {}", revision.sha), None);
    }
    session.current_sha = Some(revision.sha.clone());
    session.building_sha = None;
    session.phase = if restart.is_some() { "pending".into() } else { "ready".into() };
    session.operation = if restart.is_some() { "Core готов; безопасный restart" } else { "Отслеживание GitHub · интервал 8 с" }.into();
    session.last_duration_ms = Some(started.elapsed().as_millis() as u64);
    session.save()?;
    record_stage(inner, generation, "revision.total", &revision.sha, "ok", started, Some(session.cache_hit));
    let operation = session.operation.clone();
    let duration_ms = session.last_duration_ms;
    record(app, inner, session, generation, if restart.is_some() { "restart" } else { "frontend" }, operation, duration_ms);
    Ok(restart)
}

struct StudioChild {
    child: std::process::Child,
    #[cfg(windows)]
    job: process_tree::Job,
    output: std::sync::mpsc::Receiver<String>,
    readers: Vec<JoinHandle<()>>,
    started: std::time::Instant,
}

impl Drop for StudioChild {
    fn drop(&mut self) {
        #[cfg(windows)]
        let _ = self.job.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
        for reader in self.readers.drain(..) { let _ = reader.join(); }
    }
}

#[derive(Default)]
struct StudioRuntime {
    child: Option<StudioChild>,
    restart_at: Option<std::time::Instant>,
    attempts: u32,
    fatal_guard_failure: bool,
}

fn fatal_studio_guard_line(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("Error: DEV path verification failed")
        || line.starts_with("Error: DEV path contains a reparse point")
        || line.starts_with("Error: DEV path contains a symlink or junction")
        || line.starts_with("Error: DEV session must be absolute")
}

fn studio_endpoint(line: &str) -> Option<String> {
    let value = line.trim();
    let rest = value.strip_prefix("http://127.0.0.1:").or_else(|| value.strip_prefix("http://[::1]:"))?;
    let (port, prefix) = rest.split_once('/')?;
    let bytes = prefix.as_bytes();
    if port.parse::<u16>().ok().is_none_or(|port| port == 0) || bytes.len() != 33 || bytes[32] != b'/' || !bytes[..32].iter().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)) {
        return None;
    }
    Some(value.to_string())
}

fn studio_log_message(line: &str) -> String {
    let lower = line.to_lowercase();
    if ["token", "secret", "authorization", "password", "api key", "api-key", "credential"].iter().any(|marker| lower.contains(marker)) || line.contains("http://127.0.0.1:") || line.contains("http://[::1]:") {
        return "[redacted Studio output]".into();
    }
    line.chars().take(1000).collect()
}

fn studio_output_reader(reader: impl Read + Send + 'static, sender: std::sync::mpsc::Sender<String>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        loop {
            let mut bytes = Vec::new();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&bytes).trim().to_string();
                    if !line.is_empty() && sender.send(line).is_err() { break; }
                }
                Err(_) => break,
            }
        }
    })
}

fn ensure_studio_appdata(session: &Session) -> Result<PathBuf, String> {
    fn checked_directory(path: &Path) -> Result<(), String> {
        let metadata = std::fs::symlink_metadata(path).map_err(|e| format!("Studio appdata {}: {e}", path.display()))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() { return Err(format!("Studio appdata не является обычным каталогом: {}", path.display())); }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 { return Err(format!("Studio appdata reparse point запрещён: {}", path.display())); }
        }
        Ok(())
    }
    let root = session.root.canonicalize().map_err(|e| e.to_string())?;
    checked_directory(&root)?;
    let appdata = root.join("appdata");
    match std::fs::symlink_metadata(&appdata) {
        Ok(_) => checked_directory(&appdata)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(&appdata).map_err(|e| e.to_string())?,
        Err(error) => return Err(format!("Studio appdata: {error}")),
    }
    checked_directory(&appdata)?;
    let canonical = appdata.canonicalize().map_err(|e| e.to_string())?;
    if canonical.parent() != Some(root.as_path()) || canonical == session.stable_config || session.studio_root.as_deref() == Some(canonical.as_path()) {
        return Err("Studio appdata выйдет за изолированную сессию".into());
    }
    Ok(canonical)
}

fn spawn_studio(session: &Session) -> Result<StudioChild, String> {
    if session.project != "drmLLMstudio" { return Err("Studio supervisor запрошен для другого проекта".into()); }
    let published = session.published_sha.as_ref().ok_or("Нет опубликованной Studio generation")?;
    let marker = read_studio_marker(session)?.ok_or("Studio ready.json отсутствует")?;
    if marker.get("state").and_then(|value| value.as_str()) != Some("ready") || marker.get("sha").and_then(|value| value.as_str()) != Some(published.as_str()) {
        return Err("Studio supervisor не запущен для неподтверждённой generation".into());
    }
    let root = session.studio_root.as_ref().ok_or("Нет trusted Studio root")?;
    let native = session.studio_executable.as_ref().map(|path| path.to_string_lossy().into_owned());
    let launch = studio_launch(&root.to_string_lossy(), native.as_deref())?;
    if session.studio_runtime_sha256.as_deref() != Some(launch.runtime_sha256.as_str()) || session.studio_executable_sha256 != launch.executable_sha256 {
        return Err("Trusted Studio runtime или EXE изменён после создания сессии".into());
    }
    if launch.root.starts_with(&session.root) || session.root.starts_with(&launch.root) { return Err("Studio supervisor пути пересекаются".into()); }
    let appdata = ensure_studio_appdata(session)?;
    let script = launch.root.join("apps/desktop/dev/live.mjs").canonicalize().map_err(|e| e.to_string())?;
    // Node.js on Windows does not accept Win32 verbatim (\\?\\) paths as its entrypoint.
    // Keep canonical paths for trusted-root containment checks; normalize only process arguments.
    let mut command = hidden_command("node");
    command.arg(git_path_argument(&script)?).arg("--session").arg(git_path_argument(&session.root)?);
    if let Some(executable) = &launch.executable { command.arg("--native").arg(git_path_argument(executable)?); }
    command.current_dir(git_path_argument(&launch.root)?).env("APPDATA", git_path_argument(&appdata)?).env("DBM_CONFIG_DIR", git_path_argument(&session.data())?).env("DBM_DEV_SESSION", git_path_argument(&session.root)?)
        .env_remove("DBM_UPDATE_HEALTH_FILE").env_remove("DBM_UPDATE_MODE").env_remove("DBM_DEV_HEALTH_FILE")
        .env_remove("DBM_DEV_STABLE_EXE").env_remove("DBM_DEV_STABLE_CONFIG")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") { command.env_remove(name); }
    }
    #[cfg(windows)]
    let (mut child, job) = process_tree::Job::spawn(&mut command).map_err(|e| format!("Запуск Studio A1: {e}"))?;
    #[cfg(not(windows))]
    let mut child = command.spawn().map_err(|e| format!("Запуск Studio A1: {e}"))?;
    let stdout = child.stdout.take().ok_or("Studio stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("Studio stderr unavailable")?;
    let (sender, receiver) = std::sync::mpsc::channel();
    let readers = vec![studio_output_reader(stdout, sender.clone()), studio_output_reader(stderr, sender)];
    Ok(StudioChild { child, #[cfg(windows)] job, output: receiver, readers, started: std::time::Instant::now() })
}

fn service_studio<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, cancel: &AtomicBool, runtime: &mut StudioRuntime) -> Result<(), String> {
    if session.project != "drmLLMstudio" || cancel.load(Ordering::Relaxed) { return Ok(()); }
    if runtime.child.as_ref().is_some_and(|child| child.started.elapsed() >= Duration::from_secs(30)) { runtime.attempts = 0; }
    let lines = runtime.child.as_ref().map(|child| child.output.try_iter().collect::<Vec<_>>()).unwrap_or_default();
    for line in lines {
        if fatal_studio_guard_line(&line) { runtime.fatal_guard_failure = true; }
        if let Some(endpoint) = studio_endpoint(&line) {
            {
                let mut state = inner.lock().map_err(|e| e.to_string())?;
                if state.generation == generation {
                    state.studio_endpoint = Some(endpoint.clone());
                    state.snapshot.endpoint_url = Some(endpoint);
                }
            }
            record(app, inner, session, generation, "studio", "Studio loopback endpoint готов; URL показан только в локальном snapshot".into(), None);
        } else {
            let message = studio_log_message(&line);
            if !message.is_empty() { record(app, inner, session, generation, "studio-output", message, None); }
        }
    }
    let exited = match runtime.child.as_mut() {
        Some(child) => child.child.try_wait().map_err(|e| e.to_string())?,
        None => None,
    };
    if let Some(status) = exited {
        runtime.child = None;
        if cancel.load(Ordering::Relaxed) { return Ok(()); }
        runtime.attempts = runtime.attempts.saturating_add(1);
        let message = if runtime.fatal_guard_failure {
            format!("Studio A1 supervisor завершился: {status}; ошибка защиты DEV пути, автоматический повтор остановлен; last-good generation сохранена")
        } else {
            format!("Studio A1 supervisor завершился: {status}; last-good generation сохранена")
        };
        session.recovery = Some(message.clone());
        if !runtime.fatal_guard_failure && runtime.attempts <= 3 && session.published_sha.is_some() {
            if !matches!(session.phase.as_str(), "pending") { session.phase = "ready".into(); }
            runtime.restart_at = Some(std::time::Instant::now() + Duration::from_secs(2));
        } else {
            session.phase = "failed".into();
            runtime.restart_at = None;
        }
        session.save()?;
        record(app, inner, session, generation, "recovery", message, None);
    }
    let restart = runtime.restart_at.is_some_and(|at| std::time::Instant::now() >= at);
    let initial = runtime.child.is_none() && runtime.restart_at.is_none() && runtime.attempts == 0 && session.published_sha.is_some();
    if runtime.child.is_none() && (restart || initial) && !matches!(session.phase.as_str(), "failed" | "stopped") {
        match spawn_studio(session) {
            Ok(child) => {
                runtime.child = Some(child);
                runtime.restart_at = None;
                runtime.fatal_guard_failure = false;
                session.recovery = None;
                session.operation = "Studio A1 supervisor запущен; frontend HMR и loopback recovery принадлежат A1".into();
                session.save()?;
                record(app, inner, session, generation, "recovery", "Studio A1 supervisor запущен без компиляции Rust".into(), None);
            }
            Err(error) => {
                runtime.attempts = runtime.attempts.saturating_add(1);
                session.recovery = Some(error.clone());
                if runtime.attempts <= 3 {
                    runtime.restart_at = Some(std::time::Instant::now() + Duration::from_secs(2));
                } else {
                    runtime.restart_at = None;
                    session.phase = "failed".into();
                }
                session.save()?;
                record(app, inner, session, generation, "error", format!("Studio A1 launch: {error}"), None);
            }
        }
    }
    Ok(())
}

fn activate_candidate(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, candidate: &CoreRestart, cancel: &AtomicBool, jobs: &Arc<Mutex<JobState>>) -> Result<RestartOutcome, String> {
    if let Some(pending) = session.queue.pending_sha().filter(|sha| *sha != candidate.sha) {
        let reason = format!("Ревизия {pending} новее кандидата {}; переключение пропущено по latest-wins", candidate.sha);
        session.phase = "updating".into();
        session.operation = reason.clone();
        session.save()?;
        record(app, inner, session, generation, "queue", reason.clone(), None);
        return Ok(RestartOutcome::Superseded(reason));
    }
    let current = std::env::current_exe().ok().and_then(|path| path.canonicalize().ok());
    let same = current.as_ref().and_then(|path| path.canonicalize().ok()).zip(candidate.executable.canonicalize().ok()).is_some_and(|(current, executable)| current == executable);
    if session.native_dev && same {
        verify_core_candidate(session, candidate)?;
        let previous = RunningCore::capture(session);
        activate_core(session, candidate);
        session.phase = "ready".into();
        session.operation = "Текущий process уже использует verified EXE; restart не требуется".into();
        session.recovery = None;
        if let Err(error) = session.save() {
            previous.restore(session);
            return Err(error);
        }
        record(app, inner, session, generation, "cache", "Текущий process уже использует этот verified EXE; restart не требуется".into(), None);
        return Ok(RestartOutcome::AlreadyRunning);
    }
    restart_dev(app, inner, session, generation, candidate, cancel, jobs)
}

fn fail_revision(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, error: String, cancelled: bool) {
    let operational = matches!(session.phase.as_str(), "updating" | "building" | "restarting") || session.prepared_core.is_some();
    let failed_sha = session.prepared_core.as_ref().map(|candidate| candidate.target_sha.clone()).or_else(|| if operational { session.current_sha.clone() } else { None });
    if !cancelled {
        if let Some(sha) = failed_sha {
            session.failure.mark(&sha);
        }
    }
    session.building_sha = None;
    session.prepared_core = None;
    session.restart_deferred_reason = None;
    session.phase = "failed".into();
    session.operation = error.clone();
    session.recovery = session.last_good_sha.clone().map(|sha| format!("Последняя рабочая ревизия {sha} и её verified EXE сохранены"));
    let _ = session.save();
    if operational { record(app, inner, session, generation, "candidate-rejected", error.clone(), None); }
    record(app, inner, session, generation, "error", error, None);
}

fn run_worker(app: tauri::AppHandle, inner: Arc<Mutex<DevInner>>, mut session: Session, generation: u64, cancel: Arc<AtomicBool>, jobs: Arc<Mutex<JobState>>, cache_only: bool) {
    let mut initial = true;
    let mut studio = StudioRuntime::default();
    let mut deferred: Option<CoreRestart> = None;
    loop {
        if cancel.load(Ordering::Relaxed) { break; }
        let lock_started = std::time::Instant::now();
        let mut lock_wait_published = false;
        let _update = loop {
            match UpdateLock::acquire(&session) {
                Ok(lock) => break lock,
                Err(_) if lock_started.elapsed() < LOCK_WAIT_TIMEOUT && !cancel.load(Ordering::Relaxed) => {
                    if !lock_wait_published {
                        session.phase = "starting".into();
                        session.operation = "Ожидание завершения предыдущего DEV owner; concurrent build не запускается".into();
                        publish(&inner, &session, generation);
                        lock_wait_published = true;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(error) => {
                    session.phase = "failed".into();
                    session.operation = error.clone();
                    let _ = session.save();
                    record(&app, &inner, &mut session, generation, "error", error, None);
                    return;
                }
            }
        };
        if let Some(candidate) = deferred.clone() {
            match activate_candidate(&app, &inner, &mut session, generation, &candidate, &cancel, &jobs) {
                Ok(RestartOutcome::Restarted) => return,
                Ok(RestartOutcome::AlreadyRunning) => deferred = None,
                Ok(RestartOutcome::Deferred(_)) => {}
                Ok(RestartOutcome::Superseded(_)) => deferred = None,
                Err(error) => {
                    deferred = None;
                    fail_revision(&app, &inner, &mut session, generation, error, cancel.load(Ordering::Relaxed));
                }
            }
        }
        let mut immediate = false;
        match process_once(&app, &inner, &mut session, generation, initial, &cancel, cache_only) {
            Ok(candidate) => {
                initial = false;
                if candidate.is_none() && session.prepared_core.is_none() {
                    deferred = None;
                }
                if let Some(candidate) = candidate {
                    if session.queue.pending_sha().is_some_and(|sha| sha != candidate.sha) {
                        deferred = None;
                        session.operation = "Подготовленный Core сохранён для проверки совместимости с последней ревизией очереди".into();
                        let _ = session.save();
                        publish(&inner, &session, generation);
                    } else {
                        deferred = Some(candidate);
                    }
                    immediate = true;
                }
            }
            Err(error) => {
                let preserve_ready = deferred.is_some() && session.prepared_core.is_some() && !matches!(session.phase.as_str(), "updating" | "building" | "restarting");
                if preserve_ready {
                    let reason = session.restart_deferred_reason.clone().unwrap_or_else(|| "Кандидат готов и сохранён".into());
                    session.operation = format!("{reason} · ошибка повторного Git poll: {error}");
                    session.recovery = Some(error.clone());
                    let _ = session.save();
                    record(&app, &inner, &mut session, generation, "queue", format!("Git poll недоступен; готовый кандидат сохранён: {error}"), None);
                } else {
                    deferred = None;
                    fail_revision(&app, &inner, &mut session, generation, error, cancel.load(Ordering::Relaxed));
                    if cache_only { return; }
                    immediate = session.queue.pending_sha().is_some();
                }
                initial = false;
            }
        }
        if let Err(error) = service_studio(&app, &inner, &mut session, generation, &cancel, &mut studio) {
            session.phase = "failed".into();
            let _ = session.save();
            record(&app, &inner, &mut session, generation, "error", error, None);
            return;
        }
        drop(_update);
        if immediate {
            continue;
        }
        for _ in 0..(POLL_INTERVAL.as_millis() / 200) {
            if cancel.load(Ordering::Relaxed) { return; }
            if let Err(error) = service_studio(&app, &inner, &mut session, generation, &cancel, &mut studio) {
                session.phase = "failed".into();
                let _ = session.save();
                record(&app, &inner, &mut session, generation, "error", error, None);
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn retire_worker(inner: &Arc<Mutex<DevInner>>) -> Option<JoinHandle<()>> {
    let mut state = inner.lock().ok()?;
    state.generation = state.generation.wrapping_add(1);
    state.studio_endpoint = None;
    state.snapshot.endpoint_url = None;
    state.operation_started = None;
    if let Some(cancel) = &state.cancel { cancel.store(true, Ordering::Relaxed); }
    state.cancel = None;
    state.worker.take()
}

fn spawn_worker(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: Session, jobs: Arc<Mutex<JobState>>) -> Result<(), String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let generation = {
        let mut state = inner.lock().map_err(|e| e.to_string())?;
        state.cancel = Some(cancel.clone());
        state.generation
    };
    let thread_app = app.clone();
    let thread_inner = inner.clone();
    let thread_cancel = cancel.clone();
    let handle = std::thread::Builder::new().name("builder-live-dev".into()).spawn(move || run_worker(thread_app, thread_inner, session, generation, thread_cancel, jobs, false)).map_err(|e| e.to_string())?;
    inner.lock().map_err(|e| e.to_string())?.worker = Some(handle);
    Ok(())
}

fn starting_snapshot(workspace: &str, branch: &str) -> DevSnapshot {
    DevSnapshot { active: true, phase: "starting".into(), branch: branch.into(), workspace: workspace.into(), operation: "Запрос DEV принят; инициализация изолированной сессии".into(), mode: if std::env::var_os("DBM_DEV_SESSION").is_some() { "dev".into() } else { "stable".into() }, can_return_stable: std::env::var_os("DBM_DEV_SESSION").is_some(), ..DevSnapshot::default() }
}

#[tauri::command]
pub(crate) async fn dev_start(app: tauri::AppHandle, app_state: tauri::State<'_, AppState>, state: tauri::State<'_, DevState>, workspace: String, branch: String, native_exe: Option<String>, trusted_studio_root: Option<String>, cache_only: Option<bool>) -> Result<DevSnapshot, String> {
    if !valid_branch(&branch) { return Err("Допустимы только develop и feature/<имя>".into()); }
    let jobs = app_state.0.clone();
    let job = app_state.0.lock().map_err(|e| e.to_string())?;
    if dev_activation_pending() { return Err("Дождитесь завершения текущего переключения DEV".into()); }
    if job.running || job.updating || launched_app_running()? { return Err("Завершите Stable-сборку, обновление или запущенное приложение перед DEV".into()); }
    let inner = state.inner.clone();
    let previous = retire_worker(&inner);
    let cancel = Arc::new(AtomicBool::new(false));
    let generation = {
        let mut current = inner.lock().map_err(|e| e.to_string())?;
        current.generation = current.generation.wrapping_add(1);
        current.session = None;
        current.snapshot = starting_snapshot(&workspace, &branch);
        current.stages = StageRecorder::default();
        current.operation_started = None;
        current.cancel = Some(cancel.clone());
        current.generation
    };
    let snapshot = inner.lock().map_err(|e| e.to_string())?.snapshot.clone();
    drop(job);
    let thread_app = app.clone();
    let thread_inner = inner.clone();
    let thread_cancel = cancel.clone();
    let handle = std::thread::Builder::new().name("builder-dev-start".into()).spawn(move || {
        if let Some(previous) = previous { let _ = previous.join(); }
        if thread_cancel.load(Ordering::Relaxed) { return; }
        let result = (|| -> Result<Session, String> {
            let dev_root = dev_root()?;
            std::fs::create_dir_all(&dev_root).map_err(|e| e.to_string())?;
            Session::create(&workspace, &branch, dev_root, native_exe, trusted_studio_root)
        })();
        match result {
            Ok(mut session) => {
                session.phase = "starting".into();
                session.operation = "Получение выбранной ветки GitHub".into();
                if let Err(error) = session.save() {
                    record(&thread_app, &thread_inner, &mut session, generation, "error", error, None);
                    return;
                }
                publish(&thread_inner, &session, generation);
                let root = session.root.display().to_string();
                record(&thread_app, &thread_inner, &mut session, generation, "info", format!("Изолированная сессия · {root}"), None);
                if thread_cancel.load(Ordering::Relaxed) { return; }
                run_worker(thread_app, thread_inner, session, generation, thread_cancel, jobs, cache_only.unwrap_or(false));
            }
            Err(error) => {
                if let Ok(mut current) = thread_inner.lock() {
                    if current.generation == generation {
                        current.snapshot.active = false;
                        current.snapshot.phase = "failed".into();
                        current.snapshot.operation = error.clone();
                        current.snapshot.events.push(DevEvent { timestamp: now(), kind: "error".into(), message: error.clone(), sha: String::new(), duration_ms: None });
                    }
                }
                let _ = thread_app.emit("dev-event", DevEvent { timestamp: now(), kind: "error".into(), message: error, sha: String::new(), duration_ms: None });
            }
        }
    }).map_err(|e| e.to_string())?;
    inner.lock().map_err(|e| e.to_string())?.worker = Some(handle);
    Ok(snapshot)
}

#[tauri::command]
pub(crate) fn dev_status(app: tauri::AppHandle, app_state: tauri::State<'_, AppState>, state: tauri::State<'_, DevState>) -> Result<DevSnapshot, String> {
    let inner = state.inner.clone();
    let needs_resume = {
        let current = inner.lock().map_err(|e| e.to_string())?;
        current.session.is_none() && current.snapshot.phase == "stable" && std::env::var_os("DBM_DEV_SESSION").is_some()
    };
    if needs_resume {
        let root = PathBuf::from(std::env::var_os("DBM_DEV_SESSION").unwrap());
        let mut session = Session::load(&root)?;
        let recovery = session.recover()?;
        let generation = {
            let mut current = inner.lock().map_err(|e| e.to_string())?;
            current.generation = current.generation.wrapping_add(1);
            current.generation
        };
        publish(&inner, &session, generation);
        if let Some(recovery) = recovery { record(&app, &inner, &mut session, generation, "recovery", recovery, None); }
        spawn_worker(&app, &inner, session, app_state.0.clone())?;
    }
    let mut current = inner.lock().map_err(|e| e.to_string())?;
    refresh_active_operation(&mut current);
    Ok(current.snapshot.clone())
}

#[tauri::command]
pub(crate) async fn dev_stop(app: tauri::AppHandle, state: tauri::State<'_, DevState>) -> Result<DevSnapshot, String> {
    let inner = state.inner.clone();
    let previous = retire_worker(&inner);
    let session = inner.lock().map_err(|e| e.to_string())?.session.clone();
    let generation = inner.lock().map_err(|e| e.to_string())?.generation;
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(previous) = previous { let _ = previous.join(); }
        let Some(mut session) = session else {
            let mut current = inner.lock().map_err(|e| e.to_string())?;
            current.snapshot = DevSnapshot::default();
            return Ok(current.snapshot.clone());
        };
        let cancel = Arc::new(AtomicBool::new(false));
        if session.native_dev {
            return_stable(&app, &inner, &mut session, generation, &cancel)?;
        } else {
            session.phase = "stopped".into();
            session.operation = "DEV остановлен; Stable и его данные не изменены".into();
            session.save()?;
            let operation = session.operation.clone();
            record(&app, &inner, &mut session, generation, "stable", operation, None);
        }
        let snapshot = inner.lock().map_err(|e| e.to_string())?.snapshot.clone();
        Ok(snapshot)
    }).await.map_err(|e| e.to_string())?
}

fn frontend_revision(session: &Session, expected_sha: &str, classifications: &[&str]) -> Result<Revision, String> {
    if !session.native_dev { return Err("Frontend DEV применяется только внутри изолированного DEV-процесса".into()); }
    if session.project != "drmBuildManager" { return Err("Этот frontend bundle предназначен только для Builder".into()); }
    if session.phase != "ready" || !classifications.contains(&session.classification.as_str()) { return Err("Текущая ревизия не допускает запрошенный frontend action".into()); }
    let sha = session.current_sha.as_ref().ok_or("Нет SHA frontend")?;
    if sha != expected_sha { return Err("DEV-ревизия изменилась после запроса frontend bundle".into()); }
    let workspace = session.workspace(sha);
    // verify_frontend checks the exact clean worktree through verify_frontend_files.
    let revision = Revision { sha: sha.clone(), previous: None, workspace, commit_date: String::new(), version: None, changed_paths: vec![], tree_sha: None };
    verify_frontend(session, &revision)?;
    Ok(revision)
}

#[tauri::command]
pub(crate) fn dev_frontend_asset(state: tauri::State<'_, DevState>, asset: String, expected_sha: Option<String>) -> Result<String, String> {
    if asset != "style.css" { return Err("Этот command применяет только style.css".into()); }
    let state = state.inner.lock().map_err(|e| e.to_string())?;
    let session = state.session.as_ref().ok_or("DEV-сессия не активна")?;
    let current = session.current_sha.clone().ok_or("Нет SHA frontend")?;
    let expected = expected_sha.as_deref().unwrap_or(&current);
    let revision = frontend_revision(session, expected, &["frontend-css"])?;
    Ok(std::fs::read_to_string(revision.workspace.join("portable-next/ui/style.css")).map_err(|e| e.to_string())?)
}

fn frontend_bundle(session: &Session, expected_sha: &str) -> Result<DevFrontendBundle, String> {
    let revision = frontend_revision(session, expected_sha, &["frontend-js", "frontend-html"])?;
    let ui = revision.workspace.join("portable-next/ui");
    Ok(DevFrontendBundle {
        schema_version: 1,
        project: session.project.clone(),
        sha: revision.sha,
        html: std::fs::read_to_string(ui.join("index.html")).map_err(|e| e.to_string())?,
        css: std::fs::read_to_string(ui.join("style.css")).map_err(|e| e.to_string())?,
        javascript: std::fs::read_to_string(ui.join("app.js")).map_err(|e| e.to_string())?,
    })
}

#[tauri::command]
pub(crate) fn dev_frontend_bundle(state: tauri::State<'_, DevState>, expected_sha: String) -> Result<DevFrontendBundle, String> {
    let state = state.inner.lock().map_err(|e| e.to_string())?;
    let session = state.session.as_ref().ok_or("DEV-сессия не активна")?;
    frontend_bundle(session, &expected_sha)
}

#[tauri::command]
pub(crate) fn dev_frontend_javascript(window: tauri::WebviewWindow, state: tauri::State<'_, DevState>, expected_sha: String) -> Result<(), String> {
    let bundle = {
        let state = state.inner.lock().map_err(|e| e.to_string())?;
        let session = state.session.as_ref().ok_or("DEV-сессия не активна")?;
        frontend_bundle(session, &expected_sha)?
    };
    window.eval(&bundle.javascript).map_err(|e| format!("DEV JavaScript rejected: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_schema_allowlist_rejects_tracked_and_unknown_files() {
        let root = std::env::temp_dir().join(format!("dbm-schema-test-{}-{}", std::process::id(), nonce()));
        std::fs::create_dir_all(root.join("portable-next/gen/schemas")).unwrap();
        let root = root.canonicalize().unwrap();
        let relative = "portable-next/gen/schemas/windows-schema.json";
        std::fs::write(root.join(relative), "{}").unwrap();
        assert!(generated_tauri_schema(&root, &format!("? {relative}")));
        assert!(!generated_tauri_schema(&root, &format!(" M {relative}")));
        let capabilities = "portable-next/gen/schemas/capabilities.json";
        std::fs::write(root.join(capabilities), "{}").unwrap();
        assert!(generated_tauri_schema(&root, &format!("? {capabilities}")));
        assert!(!generated_tauri_schema(&root, &format!(" M {capabilities}")));
        assert!(!generated_tauri_schema(&root, "? portable-next/gen/schemas/unknown.json"));
        assert!(!generated_tauri_schema(&root, "? portable-next/gen/schemas/desktop-schema.json"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn git_path_argument_preserves_dos_unc_and_spaces() {
        for (input, expected) in [
            (r"\\?\G:\Mega\dev sessions\worktree", r"G:\Mega\dev sessions\worktree"),
            (r"\\?\UNC\server\share\dev", r"\\server\share\dev"),
            (r"G:\Mega\dev", r"G:\Mega\dev"),
            ("/tmp/dev", "/tmp/dev"),
        ] {
            assert_eq!(super::git_path_argument(std::path::Path::new(input)).unwrap(), expected);
        }
        assert!(super::git_path_argument(std::path::Path::new(r"\\?\Volume{abc}\dev")).is_err());
    }

    use super::*;

    #[test]
    fn tree_paths_preserve_unicode_and_reject_non_blobs() {
        let entries = format!(
            "100644 blob {}\tportable-next/ui/привет мир.js\0100755 blob {}\tportable-next/scripts/имя\tс tab.rs\0",
            "a".repeat(40),
            "b".repeat(40),
        );
        assert_eq!(checked_tree_paths(&entries).unwrap(), vec![
            "portable-next/ui/привет мир.js".to_string(),
            "portable-next/scripts/имя\tс tab.rs".to_string(),
        ]);
        let symlink = format!("120000 blob {}\tportable-next/ui/link.js\0", "c".repeat(40));
        assert!(checked_tree_paths(&symlink).unwrap_err().contains("запрещены"));
        let submodule = format!("160000 commit {}\tportable-next/dependency\0", "d".repeat(40));
        assert!(checked_tree_paths(&submodule).unwrap_err().contains("запрещены"));
        assert!(checked_tree_paths("100644 blob malformed\0").is_err());
    }

    fn strings(paths: &[&str]) -> Vec<String> { paths.iter().map(|path| path.to_string()).collect() }

    fn init_repository(path: &Path) {
        std::fs::create_dir_all(path).unwrap();
        git(path, &["init", "-b", "develop"]).unwrap();
        git(path, &["config", "user.name", "DEV Fixture"]).unwrap();
        git(path, &["config", "user.email", "dev-fixture@example.invalid"]).unwrap();
    }

    fn write_frontend(root: &Path, css: &str) {
        let ui = root.join("portable-next/ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(ui.join("index.html"), "<main>fixture</main>").unwrap();
        std::fs::write(ui.join("style.css"), css).unwrap();
        std::fs::write(ui.join("app.js"), "void 0;").unwrap();
        std::fs::write(ui.join("dev-runtime.js"), "void 0;").unwrap();
        std::fs::write(root.join("portable-next/tauri.conf.json"), "{\"version\":\"1.0.0\"}").unwrap();
        std::fs::write(root.join(".gitignore"), "*.tmp\n").unwrap();
        std::fs::write(root.join("tracked.txt"), "base\n").unwrap();
    }

    fn write_core_inputs(root: &Path) {
        write_frontend(root, "fixture");
        let portable = root.join("portable-next");
        std::fs::create_dir_all(portable.join("src")).unwrap();
        std::fs::create_dir_all(portable.join("icons")).unwrap();
        std::fs::create_dir_all(portable.join("capabilities")).unwrap();
        std::fs::create_dir_all(root.join(".cargo")).unwrap();
        std::fs::create_dir_all(root.join("profiles/fixture")).unwrap();
        std::fs::write(portable.join("capabilities/main.json"), "{}").unwrap();
        std::fs::write(root.join(".cargo/config.toml"), "[build]\n").unwrap();
        std::fs::write(portable.join("Cargo.toml"), "[package]\nname=\"drmbuildmanager\"\nversion=\"0.1.0\"\nedition=\"2021\"\n\n[profile.live-dev]\ninherits=\"dev\"\n").unwrap();
        std::fs::write(portable.join("Cargo.lock"), "version = 4\n\n[[package]]\nname = \"drmbuildmanager\"\nversion = \"0.1.0\"\n").unwrap();
        std::fs::write(portable.join("build.rs"), "fn main() {}\n").unwrap();
        std::fs::write(portable.join("src/main.rs"), "mod child;\nconst PROFILE: &[u8] = include_bytes!(\"../../profiles/fixture/profile.json\");\nfn main() {}\n").unwrap();
        std::fs::write(portable.join("src/child.rs"), "pub fn child() {}\n").unwrap();
        std::fs::write(portable.join("icons/icon.ico"), b"icon").unwrap();
        std::fs::write(root.join("profiles/fixture/profile.json"), "{\"fixture\":1}").unwrap();
        std::fs::write(portable.join("tauri.conf.json"), "{\"version\":\"1.0.0\",\"build\":{\"frontendDist\":\"ui\"},\"bundle\":{\"icon\":[\"icons/icon.ico\"]}}").unwrap();
    }

    fn verified_fixture_core(session: &Session, revision: &Revision) -> CoreIdentity {
        let identity = core_key(session, revision).unwrap();
        let (receipt_path, executable) = verified_paths(session, &identity.key).unwrap();
        std::fs::create_dir_all(receipt_path.parent().unwrap()).unwrap();
        std::fs::write(&executable, b"verified-fixture").unwrap();
        let receipt = CoreReceipt { schema_version: 2, key: identity.key.clone(), native_key: identity.native_key.clone(), source_sha: revision.sha.clone(), tree_sha: identity.tree.clone(), target: identity.target.clone(), toolchain_sha256: identity.toolchain_sha256.clone(), executable_sha256: file_sha256(&executable).unwrap(), executable: format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX), created_at: now(), duration_ms: 1 };
        write_json(&receipt_path, &receipt).unwrap();
        identity
    }

    fn commit_fixture(root: &Path, message: &str) -> String {
        git(root, &["add", "."]).unwrap();
        git(root, &["commit", "-m", message]).unwrap();
        git(root, &["rev-parse", "HEAD"]).unwrap()
    }

    fn fixture_session(root: &Path, origin: &Path, stable_exe: &Path, stable_config: &Path) -> Session {
        for path in [root.to_path_buf(), root.join("repo"), root.join("data"), root.join("logs"), root.join("cache"), root.join("worktrees"), root.join("empty-hooks")] {
            std::fs::create_dir_all(&path).unwrap();
        }
        std::fs::create_dir_all(stable_config).unwrap();
        std::fs::create_dir_all(stable_exe.parent().unwrap()).unwrap();
        std::fs::write(stable_exe, b"stable-fixture").unwrap();
        let root = root.canonicalize().unwrap();
        let repo = root.join("repo");
        git(&root, &["init", "--bare", "--template=", repo.to_str().unwrap()]).unwrap();
        git(&repo, &["remote", "add", "origin", origin.to_str().unwrap()]).unwrap();
        git(&repo, &["config", "core.hooksPath", root.join("empty-hooks").to_str().unwrap()]).unwrap();
        git(&repo, &["config", "core.fsmonitor", "false"]).unwrap();
        git(&repo, &["config", "submodule.recurse", "false"]).unwrap();
        Session {
            schema_version: 1,
            id: "0123456789abcdef".into(),
            project: "drmBuildManager".into(),
            origin: origin.to_string_lossy().into_owned(),
            branch: "develop".into(),
            root,
            stable_exe: stable_exe.canonicalize().unwrap(),
            stable_config: stable_config.canonicalize().unwrap(),
            tracked_sha: None,
            current_sha: None,
            last_good_sha: None,
            running_sha: None,
            last_good_key: None,
            last_good_native_key: None,
            phase: "starting".into(),
            commit_date: String::new(),
            version: None,
            classification: "none".into(),
            actions: vec![],
            changed_paths: vec![],
            cache_hit: false,
            last_duration_ms: None,
            operation: String::new(),
            recovery: None,
            queue: RevisionQueue::default(),
            failure: FailureGuard::default(),
            building_sha: None,
            cache_key: None,
            cache_native_key: None,
            target_reused: None,
            restart_deferred_reason: None,
            prepared_core: None,
            studio_root: None,
            studio_executable: None,
            studio_runtime_sha256: None,
            studio_executable_sha256: None,
            published_sha: None,
            compile_count: 0,
            publication_count: 0,
            studio_contract_v2: false,
            studio_status: None,
            native_dev: false,
            events: vec![],
        }
    }

    fn write_studio_runtime(root: &Path, native_v2: bool, serve_fixture: bool) {
        let dev = root.join("apps/desktop/dev");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(root.join("apps/desktop/node_modules/esbuild")).unwrap();
        std::fs::write(root.join("apps/desktop/node_modules/esbuild/package.json"), "{\"name\":\"esbuild\"}").unwrap();
        std::fs::write(root.join("apps/desktop/package-lock.json"), "{\"lockfileVersion\":3}").unwrap();
        for (name, source) in [("native.mjs", "export const runtime = \"native\";\n"), ("client.js", "export const client = true;\n"), ("client-core.mjs", "export const core = true;\n")] {
            std::fs::write(dev.join(name), source).unwrap();
        }
        let contract = if native_v2 { "const contract = \"dbm-dev-contract-v2\";\n" } else { "" };
        let server = if serve_fixture {
            "import { createServer } from 'node:http';\nconst server = createServer((_req, res) => res.end('ok'));\nserver.listen(0, '127.0.0.1', () => console.log(`http://127.0.0.1:${server.address().port}/${'a'.repeat(32)}/`));\n"
        } else {
            ""
        };
        std::fs::write(dev.join("live.mjs"), format!("{contract}{server}export function ready() {{}}\nexport function follow() {{}}\nexport function serve() {{}}\n")).unwrap();
    }

    fn fixture_studio_session(root: &Path, origin: &Path, stable_exe: &Path, stable_config: &Path, trusted: &Path) -> Session {
        let mut session = fixture_session(root, origin, stable_exe, stable_config);
        session.project = "drmLLMstudio".into();
        session.origin = "https://github.com/dreamkinRU/drmLLMstudio.git".into();
        session.studio_root = Some(trusted.canonicalize().unwrap());
        session.studio_runtime_sha256 = Some(studio_launch(&trusted.to_string_lossy(), None).unwrap().runtime_sha256);
        session.studio_contract_v2 = std::fs::read_to_string(trusted.join("apps/desktop/dev/live.mjs")).is_ok_and(|source| source.contains("dbm-dev-contract-v2"));
        session
    }

    fn write_studio_repository(root: &Path) {
        std::fs::create_dir_all(root.join("apps/desktop/src")).unwrap();
        std::fs::create_dir_all(root.join("apps/desktop/dev")).unwrap();
        std::fs::write(root.join("apps/desktop/src/StudioApp.tsx"), "export const version = 1;\n").unwrap();
        std::fs::write(root.join("apps/desktop/dev/main.tsx"), "import { version } from '../src/StudioApp';\nconsole.log(version);\n").unwrap();
        std::fs::write(root.join("README.md"), "fixture\n").unwrap();
    }

    #[derive(Default)]
    struct FixtureApp {
        exits: Mutex<Vec<i32>>,
        events: Mutex<Vec<DevEvent>>,
    }

    impl DevApp for FixtureApp {
        fn emit_dev(&self, event: DevEvent) {
            self.events.lock().unwrap().push(event);
        }

        fn exit_app(&self, code: i32) {
            self.exits.lock().unwrap().push(code);
        }
    }

    fn running_core_fixture(base: &Path) -> (PathBuf, Session, Revision, FixtureApp, Arc<Mutex<DevInner>>) {
        let remote = base.join("remote");
        init_repository(&remote);
        write_core_inputs(&remote);
        commit_fixture(&remote, "base");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let previous = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        let identity = verified_fixture_core(&session, &previous);
        session.running_sha = Some(previous.sha.clone());
        session.last_good_sha = Some(previous.sha.clone());
        session.current_sha = Some(previous.sha.clone());
        session.tracked_sha = Some(previous.sha.clone());
        session.last_good_key = Some(identity.key);
        session.last_good_native_key = Some(identity.native_key);
        session.phase = "ready".into();
        session.native_dev = true;
        (remote, session, previous, FixtureApp::default(), Arc::new(Mutex::new(DevInner::default())))
    }

    fn restart_fixture(base: &Path) -> (Session, Revision) {
        let remote = base.join("remote");
        init_repository(&remote);
        write_frontend(&remote, "fixture");
        commit_fixture(&remote, "fixture");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("settings.json"), b"stable-owner").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let revision = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        session.running_sha = Some(revision.sha.clone());
        session.last_good_sha = Some(revision.sha.clone());
        session.last_good_key = Some("a".repeat(64));
        session.phase = "ready".into();
        session.save().unwrap();
        (session, revision)
    }

    #[test]
    fn performance_snapshot_is_additive_and_old_session_defaults_load() {
        let base = std::env::temp_dir().join(format!("dbm-dev-snapshot-contract-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("stable.exe"), b"stable").unwrap();
        let session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let mut old = serde_json::to_value(&session).unwrap();
        let object = old.as_object_mut().unwrap();
        for key in ["queue", "failure", "buildingSha", "cacheKey", "cacheNativeKey", "targetReused", "restartDeferredReason", "candidateSha", "candidateReady", "preparedCore", "lastGoodNativeKey"] {
            object.remove(key);
        }
        let restored: Session = serde_json::from_value(old).unwrap();
        assert_eq!(restored.queue.pending_sha(), None);
        assert_eq!(restored.failure.failed_sha(), None);
        assert_eq!(restored.cache_key, None);
        assert!(restored.prepared_core.is_none());

        let snapshot = serde_json::to_value(session.snapshot()).unwrap();
        assert_eq!(snapshot.get("lastGoodSha").and_then(|value| value.as_str()), Some(""));
        assert_eq!(snapshot.pointer("/queue/latestWins").and_then(|value| value.as_bool()), Some(true));
        assert_eq!(snapshot.pointer("/queue/pendingSha"), Some(&serde_json::Value::Null));
        assert_eq!(snapshot.pointer("/cache/hit").and_then(|value| value.as_bool()), Some(false));
        assert!(snapshot.get("activeOperation").is_some_and(|value| value.is_null()));
        assert!(snapshot.get("stageMetrics").and_then(|value| value.as_array()).is_some());
        assert!(snapshot.get("restartDeferredReason").is_some_and(|value| value.is_null()));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn branches_and_project_origins_are_allowlisted() {
        for branch in ["develop", "feature/voice", "feature/agent-2/live_dev"] { assert!(valid_branch(branch), "{branch}"); }
        for branch in ["main", "stable", "release/x", "feature/../main", "feature/.hidden", "feature/x.lock", "feature/x..y"] { assert!(!valid_branch(branch), "{branch}"); }
        assert_eq!(project_origin("git@github.com:dreamkinRU/drmBuildManager.git"), Some(("drmBuildManager", "https://github.com/dreamkinRU/drmBuildManager.git".into())));
        assert_eq!(project_origin("https://github.com/dreamkinRU/drmLLMstudio.git"), Some(("drmLLMstudio", "https://github.com/dreamkinRU/drmLLMstudio.git".into())));
        assert_eq!(project_origin("https://example.com/dreamkinRU/drmBuildManager.git"), None);
        assert_eq!(project_origin("https://github.com/dreamkinRU/drmLLMstudio-fork.git"), None);
    }

    #[test]
    fn classification_avoids_unnecessary_core_builds() {
        assert_eq!(classify(&[], false), "none");
        assert_eq!(classify(&strings(&["portable-next/ui/style.css"]), false), "frontend-css");
        assert_eq!(classify(&strings(&["portable-next/ui/style.css", "docs/DEV_LIVE.md"]), false), "frontend-css");
        assert_eq!(classify(&strings(&["portable-next/ui/app.js"]), false), "frontend-js");
        assert_eq!(classify(&strings(&["portable-next/ui/index.html"]), false), "frontend-html");
        assert_eq!(classify(&strings(&["portable-next/ui/dev-runtime.js"]), false), "frontend-core");
        assert_eq!(classify(&strings(&["portable-next/src/main.rs"]), false), "core");
        assert_eq!(classify(&strings(&["docs/DEV_LIVE.md", "tests/dev/test_live.py"]), false), "metadata");
        assert_eq!(classify(&strings(&[".github/workflows/portable-next.yml"]), false), "ci");
        assert_eq!(classify(&strings(&["unknown/binary.bin"]), false), "full");
        assert_eq!(classify(&strings(&["portable-next/ui/style.css"]), true), "full");
        assert!(!actions_for("frontend-css", false).iter().any(|action| action.contains("cargo")));
        let frontend_actions = actions_for("frontend-js", false).join("\n");
        assert!(frontend_actions.contains("без Rust"), "{frontend_actions}");
        assert!(!frontend_actions.contains("Core-сборка"), "{frontend_actions}");
        let runtime_actions = actions_for("frontend-core", true).join("\n");
        assert!(runtime_actions.contains("Core-сборка и restart"), "{runtime_actions}");
    }

    #[test]
    fn toolchain_fingerprint_includes_build_overrides_only() {
        let values = toolchain_environment([
            (std::ffi::OsString::from("PATH"), std::ffi::OsString::from("excluded-path")),
            (std::ffi::OsString::from("CARGO_BUILD_JOBS"), std::ffi::OsString::from("8")),
            (std::ffi::OsString::from("CARGO_PROFILE_DEV_OPT_LEVEL"), std::ffi::OsString::from("3")),
            (std::ffi::OsString::from("CARGO_PROFILE_LIVE_DEV_OPT_LEVEL"), std::ffi::OsString::from("1")),
            (std::ffi::OsString::from("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER"), std::ffi::OsString::from("link.exe")),
            (std::ffi::OsString::from("RUSTC_WRAPPER"), std::ffi::OsString::from("wrapper")),
        ]);
        let keys: Vec<&str> = values.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["CARGO_PROFILE_LIVE_DEV_OPT_LEVEL", "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER", "RUSTC_WRAPPER"]);
        assert_eq!(values[0].1, "1");
        assert!(!format!("{values:?}").contains("excluded-path"));
    }

    #[test]
    fn studio_main_without_a1_uses_separately_selected_trusted_checkout() {
        let base = std::env::temp_dir().join(format!("dbm-studio-trusted-{}-{}", std::process::id(), nonce()));
        let main = base.join("main");
        let trusted = base.join("trusted");
        let isolated = base.join("sessions");
        std::fs::create_dir_all(&main).unwrap();
        std::fs::create_dir_all(&isolated).unwrap();
        write_studio_runtime(&trusted, true, false);
        let error = studio_launch(&main.to_string_lossy(), None).unwrap_err();
        assert!(error.contains("live.mjs") && error.contains("отдельную доверенную DEV-копию"), "{error}");
        let chosen = studio_trusted_root(&main.to_string_lossy(), Some(&trusted.to_string_lossy()), &isolated).unwrap();
        assert_eq!(chosen, trusted.canonicalize().unwrap());
        assert!(studio_launch(&chosen.to_string_lossy(), None).is_ok());
        assert_eq!(studio_trusted_root(&main.to_string_lossy(), None, &isolated).unwrap(), main.canonicalize().unwrap());
        assert!(studio_trusted_root(&main.to_string_lossy(), Some(&isolated.to_string_lossy()), &isolated).is_err());
        assert!(studio_trusted_root(&main.to_string_lossy(), Some(&base.to_string_lossy()), &isolated).is_err());
        assert!(!main.join("apps").exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn studio_contract_classification_and_endpoint_are_fail_closed() {
        let base = std::env::temp_dir().join(format!("dbm-studio-contract-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let trusted = base.join("trusted");
        write_studio_runtime(&trusted, false, false);
        let browser = studio_launch(&trusted.to_string_lossy(), None).unwrap();
        assert!(browser.executable.is_none());
        std::fs::write(trusted.join("apps/desktop/dev/native.mjs"), "export const runtime = \"changed\";\n").unwrap();
        let changed = studio_launch(&trusted.to_string_lossy(), None).unwrap();
        assert_ne!(changed.runtime_sha256, browser.runtime_sha256);
        let error = studio_launch(&trusted.to_string_lossy(), Some("missing.exe")).unwrap_err();
        assert!(error.contains("dbm-dev-contract-v2"), "{error}");
        write_studio_runtime(&trusted, true, false);
        let executable = base.join("studio.exe");
        std::fs::write(&executable, b"debug-fixture").unwrap();
        let native = studio_launch(&trusted.to_string_lossy(), Some(&executable.to_string_lossy())).unwrap();
        assert_eq!(native.executable_sha256.as_deref(), Some(file_sha256(&executable).unwrap().as_str()));
        assert_eq!(studio_classification(&strings(&["apps/desktop/src/StudioApp.tsx", "docs/DEV_LIVE.md"]), false), "frontend");
        assert_eq!(studio_classification(&strings(&["docs/DEV_LIVE.md", "TEAM_PROTOCOL.md"]), false), "metadata");
        for protected in ["tools/llama-native/src/main.rs", "crates/drm-llm/src/lib.rs"] {
            assert_eq!(studio_classification(&strings(&["crates/core/lib.rs", protected]), false), "studio-runtime-pending");
        }
        assert_eq!(studio_classification(&strings(&["apps/desktop/dev/live.mjs"]), false), "studio-runtime-pending");
        assert_eq!(studio_classification(&strings(&["crates/core/lib.rs"]), false), "studio-native-pending");
        let endpoint = format!("http://127.0.0.1:43210/{}/", "a".repeat(32));
        assert_eq!(studio_endpoint(&endpoint).as_deref(), Some(endpoint.as_str()));
        for invalid in ["https://127.0.0.1:43210/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/", "http://example.com:43210/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/", "http://127.0.0.1:43210/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA/", "http://127.0.0.1:43210/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaé/"] {
            assert_eq!(studio_endpoint(invalid), None, "{invalid}");
        }
        assert_eq!(studio_log_message("Authorization: secret-value"), "[redacted Studio output]");
        assert_eq!(studio_log_message(&format!("embedded {}", endpoint)), "[redacted Studio output]");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn studio_publication_skips_metadata_and_native_revert_preserves_last_good() {
        fn process(app: &FixtureApp, inner: &Arc<Mutex<DevInner>>, session: &mut Session, revision: &Revision, initial: bool) {
            process_studio_revision(app, inner, session, 0, revision, initial, std::time::Instant::now()).unwrap();
        }
        let base = std::env::temp_dir().join(format!("dbm-studio-publish-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_studio_repository(&remote);
        commit_fixture(&remote, "base");
        let trusted = base.join("trusted");
        write_studio_runtime(&trusted, false, false);
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("settings.json"), b"stable-owner").unwrap();
        let mut session = fixture_studio_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable, &trusted);
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        process(&app, &inner, &mut session, &first, true);
        assert_eq!(session.published_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.publication_count, 1);
        assert_eq!(session.compile_count, 0);
        assert!(session.root.join("source/apps/desktop/src/StudioApp.tsx").is_file());
        let first_source = source_digest(&session.root.join("source")).unwrap();

        std::fs::create_dir_all(remote.join("docs")).unwrap();
        std::fs::write(remote.join("docs/DEV_LIVE.md"), "metadata").unwrap();
        commit_fixture(&remote, "docs");
        let docs = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        process(&app, &inner, &mut session, &docs, false);
        assert_eq!(session.classification, "metadata");
        assert_eq!(session.published_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.current_sha.as_deref(), Some(docs.sha.as_str()));
        assert_eq!(session.publication_count, 1);
        assert_eq!(source_digest(&session.root.join("source")).unwrap(), first_source);
        assert_eq!(read_studio_marker(&session).unwrap().unwrap().get("sha").and_then(|value| value.as_str()), Some(first.sha.as_str()));

        std::fs::write(remote.join("apps/desktop/src/StudioApp.tsx"), "export const version = 2;\n").unwrap();
        commit_fixture(&remote, "frontend");
        let frontend = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        process(&app, &inner, &mut session, &frontend, false);
        assert_eq!(session.classification, "frontend");
        assert_eq!(session.published_sha.as_deref(), Some(frontend.sha.as_str()));
        assert_eq!(session.publication_count, 2);
        assert_eq!(session.compile_count, 0);
        let frontend_source = source_digest(&session.root.join("source")).unwrap();

        std::fs::create_dir_all(remote.join("crates/core")).unwrap();
        std::fs::write(remote.join("crates/core/lib.rs"), "pub fn core() {}\n").unwrap();
        commit_fixture(&remote, "native");
        let native = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        process(&app, &inner, &mut session, &native, false);
        assert_eq!(session.phase, "pending");
        assert_eq!(session.classification, "studio-native-pending");
        assert_eq!(session.published_sha.as_deref(), Some(frontend.sha.as_str()));
        assert_eq!(source_digest(&session.root.join("source")).unwrap(), frontend_source);
        assert!(session.recovery.as_deref().is_some_and(|value| value.contains("contract v2")));

        std::fs::remove_file(remote.join("crates/core/lib.rs")).unwrap();
        commit_fixture(&remote, "revert native");
        let reverted = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        process(&app, &inner, &mut session, &reverted, false);
        assert_eq!(session.phase, "ready");
        assert_eq!(session.classification, "metadata");
        assert_eq!(session.published_sha.as_deref(), Some(frontend.sha.as_str()));
        assert_eq!(session.publication_count, 2);

        let owner = session.root.join("source/owner.txt");
        std::fs::write(&owner, "keep-owner").unwrap();
        std::fs::write(remote.join("docs/DEV_LIVE.md"), "metadata two").unwrap();
        commit_fixture(&remote, "docs two");
        let error = match fetch_revision(&mut session, false, &cancel) {
            Err(error) => error,
            Ok(_) => panic!("dirty published Studio source was accepted"),
        };
        assert!(error.contains("Published Studio source"), "{error}");
        assert_eq!(std::fs::read_to_string(owner).unwrap(), "keep-owner");
        assert_eq!(std::fs::read(stable.join("settings.json")).unwrap(), b"stable-owner");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn studio_contract_v2_separates_publication_from_validated_running_and_recovers() {
        let base = std::env::temp_dir().join(format!("dbm-studio-v2-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_studio_repository(&remote);
        commit_fixture(&remote, "base");
        let trusted = base.join("trusted");
        write_studio_runtime(&trusted, true, false);
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("settings.json"), b"stable-owner").unwrap();
        let mut session = fixture_studio_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable, &trusted);
        assert!(session.studio_contract_v2);
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        process_studio_revision(&app, &inner, &mut session, 0, &first, true, std::time::Instant::now()).unwrap();
        assert_eq!(session.published_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.running_sha, None);
        assert_eq!(session.last_good_sha, None);
        assert_eq!(session.phase, "pending");
        assert_eq!(session.publication_count, 1);
        assert_eq!(session.compile_count, 0);
        assert!(!session.root.join("source").exists());
        let marker = read_studio_marker(&session).unwrap().unwrap();
        assert_eq!(marker.get("contract").and_then(|value| value.as_str()), Some("dbm-dev-contract-v2"));
        assert_eq!(marker.get("sourcePath").and_then(|value| value.as_str()), Some(format!("worktrees/{}", first.sha).as_str()));

        let frontend_status = |sha: &str, generation: u64| serde_json::json!({
            "schema": "dbm-dev-running-v1", "contract": "dbm-dev-contract-v2", "project": "drmLLMstudio",
            "state": "running", "kind": "frontend", "sourceSha": sha, "readySha": sha,
            "generation": generation, "revision": 0, "bundleSha256": "a".repeat(64), "cssSha256": "b".repeat(64)
        });
        write_json(&session.root.join("running.json"), &frontend_status(&first.sha, 1)).unwrap();
        assert!(sync_studio_running(&mut session).unwrap());
        assert_eq!(session.running_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.phase, "ready");

        std::fs::create_dir_all(remote.join("docs")).unwrap();
        std::fs::write(remote.join("docs/DEV_LIVE.md"), "metadata").unwrap();
        commit_fixture(&remote, "docs");
        let docs = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        process_studio_revision(&app, &inner, &mut session, 0, &docs, false, std::time::Instant::now()).unwrap();
        assert_eq!(session.classification, "metadata");
        assert_eq!(session.publication_count, 1);
        assert_eq!(session.published_sha.as_deref(), Some(first.sha.as_str()));

        std::fs::write(remote.join("apps/desktop/src/StudioApp.tsx"), "export const version = 2;\n").unwrap();
        commit_fixture(&remote, "frontend");
        let second = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        process_studio_revision(&app, &inner, &mut session, 0, &second, false, std::time::Instant::now()).unwrap();
        assert_eq!(session.published_sha.as_deref(), Some(second.sha.as_str()));
        assert_eq!(session.running_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.publication_count, 2);
        write_json(&session.root.join("running.json"), &frontend_status(&first.sha, 2)).unwrap();
        assert!(sync_studio_running(&mut session).is_err());
        assert_eq!(session.running_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.studio_status.as_ref().unwrap().generation, 1);
        write_json(&session.root.join("running.json"), &frontend_status(&second.sha, 3)).unwrap();
        assert!(sync_studio_running(&mut session).unwrap());
        assert_eq!(session.running_sha.as_deref(), Some(second.sha.as_str()));
        assert_eq!(session.phase, "ready");

        std::fs::create_dir_all(remote.join("crates/core")).unwrap();
        std::fs::write(remote.join("crates/core/lib.rs"), "pub fn core() {}\n").unwrap();
        commit_fixture(&remote, "native");
        let third = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        process_studio_revision(&app, &inner, &mut session, 0, &third, false, std::time::Instant::now()).unwrap();
        assert_eq!(session.published_sha.as_deref(), Some(third.sha.as_str()));
        assert_eq!(session.running_sha.as_deref(), Some(second.sha.as_str()));
        assert_eq!(session.phase, "pending");
        assert_eq!(read_studio_marker(&session).unwrap().unwrap().get("kind").and_then(|value| value.as_str()), Some("native"));
        let revisions = session.root.join("revisions");
        std::fs::create_dir_all(&revisions).unwrap();
        let artifact = revisions.join("studio.exe");
        std::fs::write(&artifact, b"verified-native").unwrap();
        let native_status = serde_json::json!({
            "schema": "dbm-dev-running-v1", "contract": "dbm-dev-contract-v2", "project": "drmLLMstudio",
            "state": "running", "kind": "native", "sourceSha": third.sha, "readySha": third.sha,
            "generation": 4, "revision": 7, "artifactPath": "revisions/studio.exe",
            "artifactSha256": file_sha256(&artifact).unwrap()
        });
        write_json(&session.root.join("running.json"), &native_status).unwrap();
        assert!(sync_studio_running(&mut session).unwrap());
        assert_eq!(session.running_sha.as_deref(), Some(third.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(third.sha.as_str()));
        assert_eq!(session.phase, "ready");
        assert_eq!(session.compile_count, 0);

        for state in ["running", "pending"] {
            let mut stale = native_status.clone();
            stale["generation"] = serde_json::Value::from(5);
            stale["state"] = serde_json::json!(state);
            stale["sourceSha"] = serde_json::json!(second.sha);
            stale["readySha"] = serde_json::json!(second.sha);
            write_json(&session.root.join("running.json"), &stale).unwrap();
            assert!(sync_studio_running(&mut session).is_err());
            assert_eq!(session.studio_status.as_ref().unwrap().generation, 4);
        }
        let mut tampered = native_status.clone();
        tampered["generation"] = serde_json::Value::from(5);
        tampered["artifactSha256"] = serde_json::Value::String("0".repeat(64));
        write_json(&session.root.join("running.json"), &tampered).unwrap();
        assert!(sync_studio_running(&mut session).is_err());
        assert_eq!(session.running_sha.as_deref(), Some(third.sha.as_str()));
        assert_eq!(session.studio_status.as_ref().unwrap().generation, 4);
        let pending = serde_json::json!({
            "schema": "dbm-dev-running-v1", "contract": "dbm-dev-contract-v2", "project": "drmLLMstudio",
            "state": "pending", "kind": "native", "sourceSha": third.sha, "readySha": third.sha,
            "generation": 6, "revision": 8, "error": "build pending"
        });
        write_json(&session.root.join("running.json"), &pending).unwrap();
        assert!(sync_studio_running(&mut session).unwrap());
        assert_eq!(session.phase, "pending");
        assert_eq!(session.running_sha.as_deref(), Some(third.sha.as_str()));

        session.published_sha = Some(second.sha.clone());
        session.publication_count = 2;
        session.phase = "updating".into();
        assert!(recover_studio_v2(&mut session).unwrap());
        assert_eq!(session.published_sha.as_deref(), Some(third.sha.as_str()));
        assert_eq!(session.publication_count, 3);
        assert_eq!(session.running_sha.as_deref(), Some(third.sha.as_str()));
        assert_eq!(std::fs::read(stable.join("settings.json")).unwrap(), b"stable-owner");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn studio_transaction_finalizes_completed_and_rolls_back_prepared() {
        let base = std::env::temp_dir().join(format!("dbm-studio-transaction-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_studio_repository(&remote);
        commit_fixture(&remote, "base");
        let trusted = base.join("trusted");
        write_studio_runtime(&trusted, false, false);
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        let mut session = fixture_studio_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable, &trusted);
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        process_studio_revision(&app, &inner, &mut session, 0, &first, true, std::time::Instant::now()).unwrap();
        std::fs::write(remote.join("apps/desktop/src/StudioApp.tsx"), "export const version = 2;\n").unwrap();
        commit_fixture(&remote, "second");
        let second = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        let previous_marker = read_studio_marker(&session).unwrap();
        let backup = session.root.join(".studio-backup-complete");
        std::fs::rename(session.root.join("source"), &backup).unwrap();
        copy_source(&second.workspace, &session.root.join("source")).unwrap();
        write_json(&session.root.join("ready.json"), &studio_marker(&session, &second.sha, "ready").unwrap()).unwrap();
        let transaction = StudioTransaction { previous_sha: Some(first.sha.clone()), target_sha: second.sha.clone(), previous_marker, previous_publication_count: 1, backup: ".studio-backup-complete".into(), staging: ".studio-staging-complete".into() };
        write_json(&studio_transaction_path(&session), &transaction).unwrap();
        let recovery = recover_studio_transaction(&mut session).unwrap().unwrap();
        assert!(recovery.contains("Завершена"), "{recovery}");
        assert_eq!(session.published_sha.as_deref(), Some(second.sha.as_str()));
        assert_eq!(session.publication_count, 2);
        assert!(!studio_transaction_path(&session).exists());
        assert!(!backup.exists());

        std::fs::write(remote.join("apps/desktop/src/StudioApp.tsx"), "export const version = 3;\n").unwrap();
        commit_fixture(&remote, "third");
        let third = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        let previous_marker = read_studio_marker(&session).unwrap();
        let staging = session.root.join(".studio-staging-rollback");
        copy_source(&third.workspace, &staging).unwrap();
        write_json(&session.root.join("ready.json"), &studio_marker(&session, &third.sha, "updating").unwrap()).unwrap();
        let transaction = StudioTransaction { previous_sha: Some(second.sha.clone()), target_sha: third.sha.clone(), previous_marker, previous_publication_count: 2, backup: ".studio-backup-rollback".into(), staging: ".studio-staging-rollback".into() };
        write_json(&studio_transaction_path(&session), &transaction).unwrap();
        let recovery = recover_studio_transaction(&mut session).unwrap().unwrap();
        assert!(recovery.contains("откачена"), "{recovery}");
        assert_eq!(session.published_sha.as_deref(), Some(second.sha.as_str()));
        assert_eq!(session.publication_count, 2);
        assert_eq!(read_studio_marker(&session).unwrap().unwrap().get("sha").and_then(|value| value.as_str()), Some(second.sha.as_str()));
        assert_eq!(source_digest(&session.root.join("source")).unwrap(), source_digest(&second.workspace).unwrap());
        assert!(staging.is_dir());
        assert!(!studio_transaction_path(&session).exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn studio_appdata_rejects_symlink_without_touching_target() {
        let base = std::env::temp_dir().join(format!("dbm-studio-appdata-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        let session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("owner.txt"), "keep").unwrap();
        std::os::unix::fs::symlink(&outside, session.root.join("appdata")).unwrap();
        assert!(ensure_studio_appdata(&session).is_err());
        assert_eq!(std::fs::read_to_string(outside.join("owner.txt")).unwrap(), "keep");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn studio_supervisor_owns_loopback_child_and_keeps_capability_url_out_of_journal() {
        let base = std::env::temp_dir().join(format!("dbm-studio-supervisor-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_studio_repository(&remote);
        commit_fixture(&remote, "base");
        let trusted = base.join("trusted");
        write_studio_runtime(&trusted, false, true);
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        let mut session = fixture_studio_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable, &trusted);
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        process_studio_revision(&app, &inner, &mut session, 0, &first, true, std::time::Instant::now()).unwrap();
        let child = spawn_studio(&session).unwrap();
        let pid = child.child.id();
        let mut runtime = StudioRuntime { child: Some(child), restart_at: None, attempts: 0, fatal_guard_failure: false };
        inner.lock().unwrap().generation = 0; // Keep fixture state aligned with the supplied generation.
        for _ in 0..50 {
            service_studio(&app, &inner, &mut session, 0, &cancel, &mut runtime).unwrap();
            if inner.lock().unwrap().snapshot.endpoint_url.is_some() { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
        let endpoint = inner.lock().unwrap().snapshot.endpoint_url.clone().unwrap_or_else(|| {
            let recent = app.events.lock().unwrap().iter().rev().take(12).map(|event| format!("{}: {}", event.kind, event.message)).collect::<Vec<_>>().join("\n");
            panic!("Studio fixture endpoint missing; recent events:\n{recent}");
        });
        assert!(endpoint.starts_with("http://127.0.0.1:"));
        let journal = std::fs::read_to_string(session.logs().join("dev.jsonl")).unwrap();
        assert!(!journal.contains("http://127.0.0.1"), "capability URL leaked into journal");
        session.phase = "pending".into();
        session.classification = "studio-native-pending".into();
        session.save().unwrap();
        runtime.child.as_mut().unwrap().child.kill().unwrap();
        for _ in 0..50 {
            service_studio(&app, &inner, &mut session, 0, &cancel, &mut runtime).unwrap();
            if runtime.child.is_none() { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(runtime.child.is_none());
        assert_eq!(session.phase, "pending");
        assert!(runtime.restart_at.is_some());
        drop(runtime);
        assert!(!pid_running(pid), "Studio child {pid} survived owner drop");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn data_isolation_and_dirty_worktree_fail_closed() {
        let base = std::env::temp_dir().join(format!("dbm-dev-fixture-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_frontend(&remote, "first");
        let first_sha = commit_fixture(&remote, "first");
        let original = base.join("original");
        git(&base, &["clone", "--", remote.to_str().unwrap(), original.to_str().unwrap()]).unwrap();
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("settings.json"), b"stable-owner").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        assert_eq!(first.sha, first_sha);
        assert_ne!(session.data(), session.stable_config);
        assert_eq!(std::fs::read(stable.join("settings.json")).unwrap(), b"stable-owner");

        std::fs::write(original.join("tracked.txt"), "original-owner").unwrap();
        std::fs::write(original.join("local.txt"), "keep-local").unwrap();
        std::fs::write(remote.join("remote.txt"), "second").unwrap();
        let second_sha = commit_fixture(&remote, "second");
        let second = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        assert_eq!(second.sha, second_sha);
        assert_eq!(std::fs::read_to_string(original.join("tracked.txt")).unwrap(), "original-owner");
        assert_eq!(std::fs::read_to_string(original.join("local.txt")).unwrap(), "keep-local");

        std::fs::write(second.workspace.join("portable-next/ui/style.css"), "dirty-staged").unwrap();
        git(&second.workspace, &["add", "portable-next/ui/style.css"]).unwrap();
        std::fs::write(second.workspace.join("tracked.txt"), "dirty-unstaged").unwrap();
        std::fs::write(second.workspace.join("owner-untracked.txt"), "keep-untracked").unwrap();
        std::fs::write(second.workspace.join("owner.tmp"), "keep-ignored").unwrap();
        std::fs::write(remote.join("third.txt"), "third").unwrap();
        commit_fixture(&remote, "third");
        let error = match fetch_revision(&mut session, false, &cancel) {
            Err(error) => error,
            Ok(_) => panic!("dirty worktree was accepted"),
        };
        assert!(error.contains("Dirty worktree"), "{error}");
        for path in ["portable-next/ui/style.css", "tracked.txt", "owner-untracked.txt", "owner.tmp"] {
            assert!(error.contains(path), "{path} absent from {error}");
        }
        assert_eq!(session.current_sha.as_deref(), Some(second_sha.as_str()));
        assert_eq!(std::fs::read_to_string(second.workspace.join("portable-next/ui/style.css")).unwrap(), "dirty-staged");
        assert_eq!(std::fs::read_to_string(second.workspace.join("tracked.txt")).unwrap(), "dirty-unstaged");
        assert_eq!(std::fs::read_to_string(second.workspace.join("owner-untracked.txt")).unwrap(), "keep-untracked");
        assert_eq!(std::fs::read_to_string(second.workspace.join("owner.tmp")).unwrap(), "keep-ignored");
        assert_eq!(std::fs::read(stable.join("settings.json")).unwrap(), b"stable-owner");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn health_command_separates_dev_and_stable_environment() {
        let base = std::env::temp_dir().join(format!("dbm-dev-env-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_frontend(&remote, "fixture");
        commit_fixture(&remote, "fixture");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("settings.json"), b"stable-owner").unwrap();
        let session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let health = session.logs().join("dev-health-fixture.ready");
        let environment = |command: &Command, key: &str| {
            command.get_envs().find(|(name, _)| *name == std::ffi::OsStr::new(key)).and_then(|(_, value)| value).map(|value| value.to_string_lossy().into_owned())
        };
        let dev = health_command(&session, &session.stable_exe, true, &health).unwrap();
        assert_eq!(environment(&dev, "DBM_CONFIG_DIR").as_deref(), Some(session.data().to_string_lossy().as_ref()));
        assert_eq!(environment(&dev, "DBM_DEV_SESSION").as_deref(), Some(session.root.to_string_lossy().as_ref()));
        assert_eq!(environment(&dev, "DBM_DEV_STABLE_EXE").as_deref(), Some(session.stable_exe.to_string_lossy().as_ref()));
        assert_eq!(environment(&dev, "DBM_UPDATE_HEALTH_FILE"), None);
        let stable_command = health_command(&session, &session.stable_exe, false, &health).unwrap();
        assert_eq!(environment(&stable_command, "DBM_CONFIG_DIR").as_deref(), Some(session.stable_config.to_string_lossy().as_ref()));
        assert_eq!(environment(&stable_command, "DBM_DEV_SESSION"), None);
        assert_eq!(environment(&stable_command, "DBM_DEV_ROOT"), None);
        assert_eq!(std::fs::read(stable.join("settings.json")).unwrap(), b"stable-owner");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn health_marker_is_atomic_and_confined() {
        let base = std::env::temp_dir().join(format!("dbm-dev-marker-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("logs");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("dev-health-marker.ready");
        write_health_marker(&path, &root, 42, true).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value.get("pid").and_then(|value| value.as_u64()), Some(42));
        assert_eq!(value.get("mode").and_then(|value| value.as_str()), Some("dev"));
        assert!(!std::fs::read_dir(&root).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().contains(".part-")));

        let outside = base.join("dev-health-outside.ready");
        assert!(write_health_marker(&outside, &root, 42, true).is_err());
        assert!(!outside.exists());
        assert!(write_health_marker(&root.join("other.ready"), &root, 42, true).is_err());

        let directory = root.join("dev-health-directory.ready");
        std::fs::create_dir(&directory).unwrap();
        assert!(write_health_marker(&directory, &root, 42, false).is_err());
        assert!(!std::fs::read_dir(&root).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().contains(".part-")));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn health_helper_process() {
        let Ok(mode) = std::env::var("DBM_DEV_TEST_HEALTH_MODE") else { return };
        let path = PathBuf::from(std::env::var_os("DBM_DEV_TEST_HEALTH_FILE").unwrap());
        let root = path.parent().unwrap();
        match mode.as_str() {
            "valid" => publish_dev_health(&path, root, true).unwrap(),
            "wrong" => write_health_marker(&path, root, 1, false).unwrap(),
            "exit" => std::process::exit(7),
            "wait" => std::thread::sleep(Duration::from_secs(30)),
            _ => panic!("unknown health helper mode"),
        }
    }

    fn health_child(mode: &str, path: &Path) -> std::process::Child {
        Command::new(std::env::current_exe().unwrap())
            .args(["health_helper_process", "--nocapture"])
            .env("DBM_DEV_TEST_HEALTH_MODE", mode)
            .env("DBM_DEV_TEST_HEALTH_FILE", path)
            .spawn()
            .unwrap()
    }

    #[test]
    fn health_ack_and_rollback_reject_invalid_children() {
        let base = std::env::temp_dir().join(format!("dbm-dev-health-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let cancel = AtomicBool::new(false);
        let last_good = base.join("last-good.exe");
        std::fs::write(&last_good, b"previous-good").unwrap();

        let valid_path = base.join("dev-health-valid.ready");
        let mut valid = health_child("valid", &valid_path);
        wait_for_health(&mut valid, &valid_path, &cancel).unwrap();
        rollback_child(&mut valid, &valid_path);
        assert!(!valid_path.exists());

        let wrong_path = base.join("dev-health-wrong.ready");
        let mut wrong = health_child("wrong", &wrong_path);
        let error = wait_for_health(&mut wrong, &wrong_path, &cancel).unwrap_err();
        assert!(error.contains("принадлежит другому"), "{error}");
        rollback_child(&mut wrong, &wrong_path);
        assert!(!wrong_path.exists());

        let exit_path = base.join("dev-health-exit.ready");
        let mut exited = health_child("exit", &exit_path);
        assert!(wait_for_health(&mut exited, &exit_path, &cancel).is_err());
        rollback_child(&mut exited, &exit_path);

        let wait_path = base.join("dev-health-wait.ready");
        let mut waiting = health_child("wait", &wait_path);
        let stopped = AtomicBool::new(true);
        assert!(wait_for_health(&mut waiting, &wait_path, &stopped).is_err());
        rollback_child(&mut waiting, &wait_path);
        assert!(waiting.try_wait().unwrap().is_some());
        assert_eq!(std::fs::read(&last_good).unwrap(), b"previous-good");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restart_health_timing_records_success_and_spawn_failure() {
        let base = std::env::temp_dir().join(format!("dbm-dev-health-metrics-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (mut session, revision) = restart_fixture(&base);
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let candidate_path = base.join("candidate.exe");
        std::fs::write(&candidate_path, b"candidate").unwrap();
        let candidate = CoreRestart {
            sha: revision.sha.clone(),
            source_sha: revision.sha.clone(),
            key: "b".repeat(64),
            native_key: "n".repeat(64),
            cache_key: "b".repeat(64),
            executable: candidate_path,
        };
        session.prepared_core = Some(candidate.prepared());
        let ready_path = session.logs().join("dev-health-metrics-valid.ready");
        let spawned_path = ready_path.clone();
        let outcome = restart_dev_with_spawn(&app, &inner, &mut session, 0, &candidate, &cancel, move |_| {
            Ok((health_child("valid", &spawned_path), spawned_path.clone()))
        });
        assert!(outcome.is_ok(), "{outcome:?}");
        {
            let state = inner.lock().unwrap();
            let health: Vec<_> = state.snapshot.stage_metrics.iter()
                .filter(|metric| metric.stage == "restart.health").collect();
            assert_eq!(health.len(), 1);
            assert_eq!(health[0].status, "ok");
            assert_eq!(health[0].sha, revision.sha);
        }

        let error = restart_dev_with_spawn(&app, &inner, &mut session, 0, &candidate, &cancel, |_| {
            Err("fixture spawn refused".into())
        }).unwrap_err();
        assert!(error.contains("fixture spawn refused"), "{error}");
        {
            let state = inner.lock().unwrap();
            let health: Vec<_> = state.snapshot.stage_metrics.iter()
                .filter(|metric| metric.stage == "restart.health").collect();
            assert_eq!(health.len(), 2);
            assert_eq!(health[1].status, "error");
            assert_eq!(health[1].sha, revision.sha);
            assert!(state.snapshot.stage_metrics.iter().any(|metric| metric.stage == "restart.gate" && metric.status == "error"));
        }
        assert_eq!(session.last_good_sha.as_deref(), Some(revision.sha.as_str()));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restart_health_ack_and_rollback_preserve_last_good() {
        let base = std::env::temp_dir().join(format!("dbm-dev-restart-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (mut session, revision) = restart_fixture(&base);
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let candidate = base.join("candidate.exe");
        let previous = base.join("last-good.exe");
        std::fs::write(&candidate, b"candidate").unwrap();
        std::fs::write(&previous, b"previous-good").unwrap();
        let candidate_restart = CoreRestart { sha: revision.sha.clone(), source_sha: revision.sha.clone(), key: "b".repeat(64), native_key: "n".repeat(64), cache_key: "b".repeat(64), executable: candidate.clone() };
        session.prepared_core = Some(candidate_restart.prepared());

        let valid_path = session.logs().join("dev-health-restart-valid.ready");
        let spawn_path = valid_path.clone();
        let spawn_candidate = candidate.clone();
        restart_dev_with_spawn(&app, &inner, &mut session, 0, &candidate_restart, &cancel, move |_| {
            assert!(spawn_candidate.is_file());
            Ok((health_child("valid", &spawn_path), spawn_path.clone()))
        }).unwrap();
        assert_eq!(session.phase, "ready");
        assert_eq!(session.running_sha.as_deref(), Some(revision.sha.as_str()));
        assert_eq!(session.last_good_key.as_deref(), Some(candidate_restart.key.as_str()));
        assert_eq!(*app.exits.lock().unwrap(), vec![0]);
        assert!(valid_path.is_file());
        assert_eq!(std::fs::read(&previous).unwrap(), b"previous-good");
        std::fs::remove_file(&valid_path).unwrap();

        let previous_sha = "d".repeat(40);
        session.running_sha = Some(previous_sha.clone());
        session.last_good_sha = Some(previous_sha.clone());
        session.last_good_key = Some("a".repeat(64));
        session.current_sha = Some(revision.sha.clone());
        let wrong_path = session.logs().join("dev-health-restart-wrong.ready");
        let spawn_path = wrong_path.clone();
        let error = restart_dev_with_spawn(&app, &inner, &mut session, 0, &candidate_restart, &cancel, move |_| {
            Ok((health_child("wrong", &spawn_path), spawn_path.clone()))
        }).unwrap_err();
        assert!(error.contains("принадлежит другому"), "{error}");
        assert_eq!(session.phase, "ready");
        assert_eq!(session.running_sha.as_deref(), Some(previous_sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous_sha.as_str()));
        assert_eq!(session.last_good_key.as_deref(), Some("a".repeat(64).as_str()));
        assert_eq!(session.current_sha.as_deref(), Some(revision.sha.as_str()));
        assert!(session.recovery.as_deref().is_some_and(|value| value.contains("принадлежит другому")));
        assert_eq!(*app.exits.lock().unwrap(), vec![0]);
        assert!(app.events.lock().unwrap().iter().any(|event| event.kind == "recovery"));
        assert!(!wrong_path.exists());
        assert_eq!(std::fs::read(&candidate).unwrap(), b"candidate");
        assert_eq!(std::fs::read(&previous).unwrap(), b"previous-good");
        assert_eq!(std::fs::read(session.stable_config.join("settings.json")).unwrap(), b"stable-owner");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restart_gate_defers_before_spawn_without_touching_last_good() {
        let base = std::env::temp_dir().join(format!("dbm-dev-defer-spawn-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (mut session, revision) = restart_fixture(&base);
        let previous_sha = "d".repeat(40);
        session.running_sha = Some(previous_sha.clone());
        session.last_good_sha = Some(previous_sha.clone());
        let candidate = base.join("candidate.exe");
        std::fs::write(&candidate, b"candidate").unwrap();
        let candidate_restart = CoreRestart { sha: revision.sha.clone(), source_sha: revision.sha.clone(), key: "b".repeat(64), native_key: "n".repeat(64), cache_key: "b".repeat(64), executable: candidate };
        session.prepared_core = Some(candidate_restart.prepared());
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let outcome = restart_dev_gated_with_spawn(&app, &inner, &mut session, 0, &candidate_restart, &cancel, |_| panic!("deferred candidate must not spawn"), |_, _| {
            Ok(RestartGate::Deferred("user build active".into()))
        }).unwrap();
        assert_eq!(outcome, RestartOutcome::Deferred("user build active".into()));
        assert_eq!(session.running_sha.as_deref(), Some(previous_sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous_sha.as_str()));
        assert_eq!(session.last_good_key.as_deref(), Some("a".repeat(64).as_str()));
        assert!(session.prepared_core.is_some());
        assert_eq!(session.restart_deferred_reason.as_deref(), Some("user build active"));
        assert!(app.exits.lock().unwrap().is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restart_gate_rechecks_after_health_and_rolls_back_candidate() {
        let base = std::env::temp_dir().join(format!("dbm-dev-defer-health-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (mut session, revision) = restart_fixture(&base);
        let previous_sha = "d".repeat(40);
        session.running_sha = Some(previous_sha.clone());
        session.last_good_sha = Some(previous_sha.clone());
        let candidate = base.join("candidate.exe");
        std::fs::write(&candidate, b"candidate").unwrap();
        let candidate_restart = CoreRestart { sha: revision.sha.clone(), source_sha: revision.sha.clone(), key: "b".repeat(64), native_key: "n".repeat(64), cache_key: "b".repeat(64), executable: candidate };
        session.prepared_core = Some(candidate_restart.prepared());
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);
        let health = session.logs().join("dev-health-deferred.ready");
        let spawn_health = health.clone();
        let gate_calls = std::sync::atomic::AtomicUsize::new(0);
        let outcome = restart_dev_gated_with_spawn(&app, &inner, &mut session, 0, &candidate_restart, &cancel, move |_| {
            Ok((health_child("valid", &spawn_health), spawn_health.clone()))
        }, |_, _| {
            if gate_calls.fetch_add(1, Ordering::Relaxed) == 0 {
                Ok(RestartGate::Ready)
            } else {
                Ok(RestartGate::Deferred("user build started during health wait".into()))
            }
        }).unwrap();
        assert_eq!(outcome, RestartOutcome::Deferred("user build started during health wait".into()));
        assert_eq!(session.running_sha.as_deref(), Some(previous_sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous_sha.as_str()));
        assert!(session.prepared_core.is_some());
        assert!(!health.exists());
        assert!(app.exits.lock().unwrap().is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn stable_return_health_ack_and_rollback_preserve_dev() {
        let base = std::env::temp_dir().join(format!("dbm-dev-stable-return-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("settings.json"), b"stable-owner").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        session.native_dev = true;
        session.phase = "ready".into();
        let expected_sha = "a".repeat(40);
        session.current_sha = Some(expected_sha.clone());
        session.running_sha = session.current_sha.clone();
        session.last_good_sha = session.current_sha.clone();
        session.save().unwrap();
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));
        let cancel = AtomicBool::new(false);

        let valid_path = session.logs().join("dev-health-stable-valid.ready");
        let spawn_path = valid_path.clone();
        return_stable_with_spawn(&app, &inner, &mut session, 0, &cancel, move |_| {
            Ok((health_child("valid", &spawn_path), spawn_path.clone()))
        }).unwrap();
        assert_eq!(session.phase, "stopped");
        assert_eq!(*app.exits.lock().unwrap(), vec![0]);
        assert!(session.data().is_dir());
        assert_eq!(std::fs::read(stable.join("settings.json")).unwrap(), b"stable-owner");
        std::fs::remove_file(&valid_path).unwrap();

        session.phase = "ready".into();
        session.recovery = None;
        let wrong_path = session.logs().join("dev-health-stable-wrong.ready");
        let spawn_path = wrong_path.clone();
        let error = return_stable_with_spawn(&app, &inner, &mut session, 0, &cancel, move |_| {
            Ok((health_child("wrong", &spawn_path), spawn_path.clone()))
        }).unwrap_err();
        assert!(error.contains("принадлежит другому"), "{error}");
        assert_eq!(session.phase, "ready");
        assert_eq!(session.current_sha.as_deref(), Some(expected_sha.as_str()));
        assert!(session.recovery.is_some());
        assert_eq!(*app.exits.lock().unwrap(), vec![0]);
        assert!(!wrong_path.exists());
        assert!(session.data().is_dir());
        assert_eq!(std::fs::read(stable.join("settings.json")).unwrap(), b"stable-owner");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn no_op_poll_and_clean_check_use_bounded_git_calls() {
        let base = std::env::temp_dir().join(format!("dbm-dev-git-calls-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_frontend(&remote, "fixture");
        commit_fixture(&remote, "base");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("stable.exe"), b"stable").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        reset_git_call_count();
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        assert_eq!(git_call_count(), 7, "initial fetch must combine metadata, tree paths and clean checks");

        reset_git_call_count();
        clean_worktree(&session, &first.workspace, &first.sha).unwrap();
        assert_eq!(git_call_count(), 1);

        reset_git_call_count();
        assert!(fetch_revision(&mut session, false, &cancel).unwrap().is_none());
        assert_eq!(git_call_count(), 3, "no-op poll must be fetch + metadata + one status");

        let wrong_sha = "0".repeat(40);
        assert!(clean_worktree(&session, &first.workspace, &wrong_sha).unwrap_err().contains("SHA"));
        git(&first.workspace, &["checkout", "-b", "attached"]).unwrap();
        assert!(clean_worktree(&session, &first.workspace, &first.sha).unwrap_err().contains("не отсоединён"));
        git(&first.workspace, &["checkout", "--detach", &first.sha]).unwrap();
        clean_worktree(&session, &first.workspace, &first.sha).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn git_queue_coalesces_to_latest_without_duplicate_work() {
        let base = std::env::temp_dir().join(format!("dbm-dev-git-queue-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_frontend(&remote, "first");
        commit_fixture(&remote, "first");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("stable.exe"), b"stable").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        session.phase = "building".into();
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));

        std::fs::write(remote.join("tracked.txt"), "second").unwrap();
        let second = commit_fixture(&remote, "second");
        assert!(queue_remote_revision(&app, &inner, &mut session, 0, &first.sha, &cancel, std::time::Instant::now()).unwrap());
        assert_eq!(session.queue.pending_sha(), Some(second.as_str()));

        std::fs::write(remote.join("tracked.txt"), "third").unwrap();
        let third = commit_fixture(&remote, "third");
        assert!(queue_remote_revision(&app, &inner, &mut session, 0, &first.sha, &cancel, std::time::Instant::now()).unwrap());
        assert_eq!(session.queue.pending_sha(), Some(third.as_str()));
        assert_eq!(session.queue.coalesced_count(), 1);
        assert!(!queue_remote_revision(&app, &inner, &mut session, 0, &first.sha, &cancel, std::time::Instant::now()).unwrap());
        assert_eq!(session.queue.coalesced_count(), 1);

        let latest = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        assert_eq!(latest.sha, third);
        assert_eq!(session.queue.pending_sha(), None);
        assert!(!session.workspace(&second).exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn build_worktree_path_is_reused_across_revisions() {
        let base = std::env::temp_dir().join(format!("dbm-dev-stable-worktree-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_core_inputs(&remote);
        commit_fixture(&remote, "base");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("stable.exe"), b"stable").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        reset_git_call_count();
        let (first_build, first_reused) = prepare_build_workspace(&session, &first).unwrap();
        assert_eq!(git_call_count(), 2, "new build worktree must be add + one status");
        assert!(!first_reused);
        assert_eq!(first_build, session.build_workspace());

        std::fs::create_dir_all(remote.join("docs")).unwrap();
        std::fs::write(remote.join("docs/DEV_LIVE.md"), "metadata").unwrap();
        commit_fixture(&remote, "docs");
        let second = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        reset_git_call_count();
        let (second_build, second_reused) = prepare_build_workspace(&session, &second).unwrap();
        assert_eq!(git_call_count(), 4, "ff build worktree must be status + ancestry + checkout + status");
        assert!(second_reused);
        assert_eq!(second_build, first_build);
        assert_eq!(git(&second_build, &["rev-parse", "HEAD"]).unwrap(), second.sha);
        assert_eq!(git(&first.workspace, &["rev-parse", "HEAD"]).unwrap(), first.sha);
        assert_ne!(second.workspace, second_build);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn frontend_receipt_is_content_addressed_across_sha() {
        let base = std::env::temp_dir().join(format!("dbm-dev-frontend-content-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_frontend(&remote, "fixture");
        commit_fixture(&remote, "base");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("stable.exe"), b"stable").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        assert!(!verify_frontend(&session, &first).unwrap());

        std::fs::create_dir_all(remote.join("docs")).unwrap();
        std::fs::write(remote.join("docs/DEV_LIVE.md"), "metadata").unwrap();
        commit_fixture(&remote, "docs");
        let second = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        assert!(verify_frontend(&session, &second).unwrap());
        let receipts = std::fs::read_dir(session.cache().join("frontend")).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(receipts.len(), 1);
        assert!(receipts[0].file_name().to_string_lossy().ends_with(".json"));
        assert!(!session.cache().join("frontend").join(format!("{}.json", first.sha)).exists());
        assert!(!session.cache().join("frontend").join(format!("{}.json", second.sha)).exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn builder_process_skips_metadata_frontend_and_uses_verified_native_cache() {
        let base = std::env::temp_dir().join(format!("dbm-builder-process-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_core_inputs(&remote);
        commit_fixture(&remote, "base");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        let first_identity = verified_fixture_core(&session, &first);
        session.running_sha = Some(first.sha.clone());
        session.last_good_sha = Some(first.sha.clone());
        session.current_sha = Some(first.sha.clone());
        session.tracked_sha = Some(first.sha.clone());
        session.last_good_key = Some(first_identity.key.clone());
        session.phase = "ready".into();
        session.native_dev = true;
        let app = FixtureApp::default();
        let inner = Arc::new(Mutex::new(DevInner::default()));

        std::fs::create_dir_all(remote.join("docs")).unwrap();
        std::fs::write(remote.join("docs/DEV_LIVE.md"), "docs").unwrap();
        commit_fixture(&remote, "docs");
        assert!(process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().is_none());
        assert_eq!(session.classification, "metadata");
        assert_eq!(session.running_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.compile_count, 0);

        std::fs::write(remote.join("portable-next/ui/app.js"), "console.log('hot');").unwrap();
        commit_fixture(&remote, "frontend");
        assert!(process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().is_none());
        assert_eq!(session.classification, "frontend-js");
        assert_eq!(session.running_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.compile_count, 0);

        std::fs::create_dir_all(remote.join("misc")).unwrap();
        std::fs::write(remote.join("misc/note.bin"), b"unrelated").unwrap();
        commit_fixture(&remote, "unrelated");
        assert!(process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().is_none());
        assert_eq!(session.classification, "external");
        assert_eq!(session.compile_count, 0);
        let previous = session.current_sha.clone().unwrap();

        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"native\"); }\n").unwrap();
        commit_fixture(&remote, "native");
        let native = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        let native_identity = verified_fixture_core(&session, &native);
        session.tracked_sha = Some(previous.clone());
        session.current_sha = Some(previous.clone());
        session.last_good_sha = Some(previous.clone());
        session.phase = "ready".into();
        let candidate = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().expect("native revision requires restart");
        verify_core_candidate(&session, &candidate).unwrap();
        assert_eq!(session.classification, "core");
        assert_eq!(candidate.sha, native.sha);
        assert_eq!(candidate.key, native_identity.key);
        assert_eq!(session.running_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous.as_str()));
        assert_eq!(session.last_good_key.as_deref(), Some(first_identity.key.as_str()));
        assert!(session.cache_hit);
        assert_eq!(session.compile_count, 0);

        let wrong_path = session.logs().join("dev-health-process-wrong.ready");
        let spawn_path = wrong_path.clone();
        let error = restart_dev_with_spawn(&app, &inner, &mut session, 0, &candidate, &cancel, move |_| {
            Ok((health_child("wrong", &spawn_path), spawn_path.clone()))
        }).unwrap_err();
        assert!(error.contains("принадлежит другому"), "{error}");
        assert_eq!(session.running_sha.as_deref(), Some(first.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous.as_str()));
        assert_eq!(session.last_good_key.as_deref(), Some(first_identity.key.as_str()));
        assert_eq!(session.current_sha.as_deref(), Some(native.sha.as_str()));

        let (receipt_path, _) = verified_paths(&session, &native_identity.key).unwrap();
        let mut receipt: CoreReceipt = serde_json::from_slice(&std::fs::read(&receipt_path).unwrap()).unwrap();
        receipt.native_key = "0".repeat(64);
        write_json(&receipt_path, &receipt).unwrap();
        assert!(cached_core(&session, &native, &native_identity).is_err());
        assert!(verify_core_candidate(&session, &candidate).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn prepared_core_reuses_native_inputs_across_frontend_revisions() {
        let base = std::env::temp_dir().join(format!("dbm-dev-prepared-reuse-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        let cancel = AtomicBool::new(false);

        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"rust-a\"); }\n").unwrap();
        let rust = commit_fixture(&remote, "rust-a");
        let rust_candidate = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().expect("rust revision requires a candidate");
        assert_eq!(rust_candidate.sha, rust);
        assert_eq!(session.compile_count, 1);
        assert_eq!(session.running_sha.as_deref(), Some(previous.sha.as_str()));

        std::fs::write(remote.join("portable-next/ui/style.css"), "css-b").unwrap();
        let css = commit_fixture(&remote, "css-b");
        let css_candidate = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().expect("compatible prepared Core must be reused");
        assert_eq!(css_candidate.sha, css);
        assert_eq!(session.compile_count, 1, "CSS revision recompiled a compatible prepared Core");
        assert_eq!(css_candidate.key, rust_candidate.key);
        assert_eq!(css_candidate.source_sha, rust);
        assert_eq!(css_candidate.cache_key, css_candidate.native_key);
        assert_eq!(session.running_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(session.phase, "pending");

        std::fs::write(remote.join("portable-next/ui/app.js"), "console.log('js-c');").unwrap();
        let javascript = commit_fixture(&remote, "js-c");
        let js_candidate = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().expect("latest frontend must reuse the same Core");
        assert_eq!(js_candidate.sha, javascript);
        assert_eq!(js_candidate.key, rust_candidate.key);
        assert_eq!(js_candidate.source_sha, rust);
        assert_eq!(session.compile_count, 1, "JS revision recompiled a compatible prepared Core");
        assert_eq!(session.current_sha.as_deref(), Some(javascript.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(session.prepared_core.as_ref().map(|candidate| candidate.target_sha.as_str()), Some(javascript.as_str()));
        assert_eq!(session.classification, "frontend-js");
        assert_eq!(session.phase, "pending");
        let events = app.events.lock().unwrap();
        assert!(events.iter().any(|event| event.kind == "candidate-reuse" && event.message.contains("Core reuse")));
        assert!(events.iter().any(|event| event.kind == "compilation-avoided"));
        drop(events);

        verify_core_candidate(&session, &js_candidate).unwrap();
        activate_core(&mut session, &js_candidate);
        session.phase = "ready".into();
        assert_eq!(session.running_sha.as_deref(), Some(javascript.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(javascript.as_str()));
        assert!(session.prepared_core.is_none());
        let bundle = frontend_bundle(&session, &javascript).unwrap();
        assert!(bundle.javascript.contains("js-c"));

        for (name, content, classification) in [("style.css", "css-d", "frontend-css"), ("app.js", "console.log('js-e');", "frontend-js"), ("style.css", "css-f", "frontend-css")] {
            std::fs::write(remote.join("portable-next/ui").join(name), content).unwrap();
            let sha = commit_fixture(&remote, classification);
            assert!(process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().is_none());
            assert_eq!(session.current_sha.as_deref(), Some(sha.as_str()));
            assert_eq!(session.classification, classification);
            assert_eq!(session.compile_count, 1);
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn new_rust_revision_rejects_prepared_core_and_preserves_running() {
        let base = std::env::temp_dir().join(format!("dbm-dev-native-incompatible-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        let previous_identity = core_key(&session, &previous).unwrap();
        let (_, previous_executable) = verified_paths(&session, &previous_identity.key).unwrap();
        let previous_hash = file_sha256(&previous_executable).unwrap();
        let cancel = AtomicBool::new(false);

        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"rust-a\"); }\n").unwrap();
        commit_fixture(&remote, "rust-a");
        let first = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        assert_eq!(session.compile_count, 1);
        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"rust-b\"); }\n").unwrap();
        let rust_b = commit_fixture(&remote, "rust-b");
        let second = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        assert_eq!(session.compile_count, 2);
        assert_eq!(second.sha, rust_b);
        assert_eq!(second.source_sha, rust_b);
        assert_ne!(second.native_key, first.native_key);
        assert_ne!(second.executable, first.executable);
        assert_eq!(session.running_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(file_sha256(&previous_executable).unwrap(), previous_hash);
        assert!(app.events.lock().unwrap().iter().any(|event| event.kind == "candidate-rejected" && event.message.contains("native_key")));
        let mut stale = first.clone();
        stale.sha = rust_b;
        assert!(verify_core_candidate(&session, &stale).is_err());
        verify_core_candidate(&session, &second).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn damaged_prepared_exe_is_rejected_without_cargo() {
        let base = std::env::temp_dir().join(format!("dbm-dev-damaged-prepared-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        let previous_identity = core_key(&session, &previous).unwrap();
        let (_, previous_executable) = verified_paths(&session, &previous_identity.key).unwrap();
        let previous_hash = file_sha256(&previous_executable).unwrap();
        let cancel = AtomicBool::new(false);
        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"rust-a\"); }\n").unwrap();
        commit_fixture(&remote, "rust-a");
        let candidate = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        assert_eq!(session.compile_count, 1);
        std::fs::write(&candidate.executable, b"tampered").unwrap();
        std::fs::write(remote.join("portable-next/ui/style.css"), "css-b").unwrap();
        commit_fixture(&remote, "css-b");
        let error = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap_err();
        assert!(error.contains("SHA-256"), "{error}");
        assert_eq!(session.compile_count, 1);
        assert_eq!(session.running_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(file_sha256(&previous_executable).unwrap(), previous_hash);
        assert!(app.events.lock().unwrap().iter().any(|event| event.kind == "candidate-rejected" && event.message.contains("SHA-256")));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn queued_frontend_revisions_coalesce_without_recompilation() {
        let base = std::env::temp_dir().join(format!("dbm-dev-frontend-queue-reuse-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        let cancel = AtomicBool::new(false);
        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"rust-a\"); }\n").unwrap();
        let rust_a = commit_fixture(&remote, "rust-a");
        let first = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        assert_eq!(session.compile_count, 1);
        session.phase = "building".into();

        std::fs::write(remote.join("portable-next/ui/style.css"), "css-b").unwrap();
        let css_b = commit_fixture(&remote, "css-b");
        assert!(queue_remote_revision(&app, &inner, &mut session, 0, &rust_a, &cancel, std::time::Instant::now()).unwrap());
        std::fs::write(remote.join("portable-next/ui/app.js"), "console.log('js-c');").unwrap();
        let js_c = commit_fixture(&remote, "js-c");
        assert!(queue_remote_revision(&app, &inner, &mut session, 0, &rust_a, &cancel, std::time::Instant::now()).unwrap());
        assert_eq!(session.queue.pending_sha(), Some(js_c.as_str()));
        assert_eq!(session.queue.coalesced_count(), 1);

        let latest = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        assert_eq!(latest.sha, js_c);
        assert_eq!(latest.source_sha, first.source_sha);
        assert_eq!(latest.key, first.key);
        assert_eq!(session.compile_count, 1);
        assert_eq!(session.queue.pending_sha(), None);
        assert_eq!(session.queue.coalesced_count(), 1);
        assert!(!session.workspace(&css_b).exists());
        assert_eq!(session.running_sha.as_deref(), Some(previous.sha.as_str()));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn saved_dev_reentry_without_compatible_core_does_not_compile() {
        let base = std::env::temp_dir().join(format!("dbm-dev-reentry-no-build-{}-{}", std::process::id(), nonce()));
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        session.native_dev = false;
        let before = session.compile_count;
        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"new-native-input\"); }\n").unwrap();
        commit_fixture(&remote, "new-native-input");
        let result = process_once(&app, &inner, &mut session, 0, true, &AtomicBool::new(false), true);
        assert!(matches!(result, Err(ref error) if error.contains("автоматическая компиляция запрещена")));
        assert_eq!(session.compile_count, before);
        assert_eq!(session.running_sha.as_deref(), Some(previous.sha.as_str()));
        assert!(session.building_sha.is_none());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn native_cache_reuses_verified_exe_after_candidate_state_loss() {
        let base = std::env::temp_dir().join(format!("dbm-dev-native-cache-recovery-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        let cancel = AtomicBool::new(false);
        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"rust-a\"); }\n").unwrap();
        let rust_a = commit_fixture(&remote, "rust-a");
        let first = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        assert_eq!(session.compile_count, 1);
        session.prepared_core = None;
        session.phase = "ready".into();
        session.save().unwrap();
        let mut restored: Session = serde_json::from_slice(&std::fs::read(session.marker()).unwrap()).unwrap();
        restored.native_dev = true;
        std::fs::write(remote.join("portable-next/ui/style.css"), "css-b").unwrap();
        let css_b = commit_fixture(&remote, "css-b");
        let candidate = process_once(&app, &inner, &mut restored, 0, true, &cancel, false).unwrap().unwrap();
        assert_eq!(candidate.sha, css_b);
        assert_eq!(candidate.source_sha, rust_a);
        assert_eq!(candidate.key, first.key);
        assert_eq!(restored.compile_count, 1);
        assert_eq!(restored.running_sha.as_deref(), Some(previous.sha.as_str()));
        assert!(app.events.lock().unwrap().iter().any(|event| event.kind == "core-reuse" && event.message.contains("Core reuse")));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn prepared_core_survives_session_recovery() {
        let base = std::env::temp_dir().join(format!("dbm-dev-prepared-recovery-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        let cancel = AtomicBool::new(false);
        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"rust-a\"); }\n").unwrap();
        let rust_a = commit_fixture(&remote, "rust-a");
        let first = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        std::fs::write(remote.join("portable-next/ui/style.css"), "css-b").unwrap();
        let css_b = commit_fixture(&remote, "css-b");
        let prepared = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap().unwrap();
        assert_eq!(prepared.source_sha, rust_a);
        assert_eq!(session.compile_count, 1);
        session.phase = "restarting".into();
        session.save().unwrap();

        let mut restored: Session = serde_json::from_slice(&std::fs::read(session.marker()).unwrap()).unwrap();
        restored.native_dev = true;
        restored.recover().unwrap();
        assert_eq!(restored.prepared_core.as_ref().map(|candidate| candidate.target_sha.as_str()), Some(css_b.as_str()));
        assert_eq!(restored.running_sha.as_deref(), Some(previous.sha.as_str()));
        let candidate = process_once(&app, &inner, &mut restored, 0, true, &cancel, false).unwrap().unwrap();
        assert_eq!(candidate.sha, css_b);
        assert_eq!(candidate.source_sha, first.source_sha);
        assert_eq!(candidate.key, first.key);
        assert_eq!(restored.compile_count, 1);
        verify_core_candidate(&restored, &candidate).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn compile_error_preserves_previous_verified_exe() {
        let base = std::env::temp_dir().join(format!("dbm-dev-compile-error-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let (remote, mut session, previous, app, inner) = running_core_fixture(&base);
        let previous_identity = core_key(&session, &previous).unwrap();
        let (_, previous_executable) = verified_paths(&session, &previous_identity.key).unwrap();
        let previous_hash = file_sha256(&previous_executable).unwrap();
        let cancel = AtomicBool::new(false);
        std::fs::write(remote.join("portable-next/src/main.rs"), "fn main( { not valid rust\n").unwrap();
        commit_fixture(&remote, "broken-rust");
        let error = process_once(&app, &inner, &mut session, 0, false, &cancel, false).unwrap_err();
        assert!(error.contains("Core build"), "{error}");
        assert_eq!(session.compile_count, 1);
        assert_eq!(session.running_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(session.last_good_sha.as_deref(), Some(previous.sha.as_str()));
        assert_eq!(file_sha256(&previous_executable).unwrap(), previous_hash);
        assert!(session.prepared_core.is_none());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn core_cache_uses_inputs_not_revision_and_rejects_changed_inputs() {
        let base = std::env::temp_dir().join(format!("dbm-dev-inputs-{}-{}", std::process::id(), nonce()));
        let _ = std::fs::remove_dir_all(&base);
        let remote = base.join("remote");
        init_repository(&remote);
        write_core_inputs(&remote);
        commit_fixture(&remote, "base");
        let stable = base.join("stable");
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(stable.join("stable.exe"), b"stable").unwrap();
        let mut session = fixture_session(&base.join("dev/session"), &remote, &stable.join("stable.exe"), &stable);
        let cancel = AtomicBool::new(false);
        let first = fetch_revision(&mut session, true, &cancel).unwrap().unwrap();
        reset_git_call_count();
        let first_identity = core_key(&session, &first).unwrap();
        assert_eq!(git_call_count(), 0, "fetched tree SHA must be reused by core identity");
        let inputs = core_inputs(&first).unwrap();
        for path in ["portable-next/src/main.rs", "portable-next/src/child.rs", "portable-next/ui/index.html", "portable-next/ui/app.js", "portable-next/ui/style.css", "portable-next/ui/dev-runtime.js", "portable-next/icons/icon.ico", "portable-next/capabilities/main.json", ".cargo/config.toml", "profiles/fixture/profile.json", "portable-next/Cargo.toml", "portable-next/Cargo.lock", "portable-next/build.rs", "portable-next/tauri.conf.json"] {
            assert!(inputs.contains_key(path), "missing input {path}");
        }
        assert!(!inputs.contains_key("docs/DEV_LIVE.md"));
        let (receipt_path, executable) = verified_paths(&session, &first_identity.key).unwrap();
        std::fs::create_dir_all(receipt_path.parent().unwrap()).unwrap();
        std::fs::write(&executable, b"verified-fixture").unwrap();
        let receipt = CoreReceipt { schema_version: 2, key: first_identity.key.clone(), native_key: first_identity.native_key.clone(), source_sha: first.sha.clone(), tree_sha: first_identity.tree.clone(), target: first_identity.target.clone(), toolchain_sha256: first_identity.toolchain_sha256.clone(), executable_sha256: file_sha256(&executable).unwrap(), executable: format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX), created_at: now(), duration_ms: 1 };
        write_json(&receipt_path, &receipt).unwrap();

        std::fs::create_dir_all(remote.join("docs")).unwrap();
        std::fs::write(remote.join("docs/DEV_LIVE.md"), "metadata only").unwrap();
        commit_fixture(&remote, "docs");
        let docs = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        let docs_identity = core_key(&session, &docs).unwrap();
        assert_ne!(docs.sha, first.sha);
        assert_ne!(docs_identity.tree, first_identity.tree);
        assert_eq!(docs_identity.key, first_identity.key);
        assert_eq!(docs_identity.native_key, first_identity.native_key);
        let cached = cached_core(&session, &docs, &docs_identity).unwrap().unwrap();
        assert_eq!(cached.key, first_identity.key);
        let stored: CoreReceipt = serde_json::from_slice(&std::fs::read(&receipt_path).unwrap()).unwrap();
        assert_eq!(stored.source_sha, first.sha);

        std::fs::write(remote.join("portable-next/ui/app.js"), "console.log('changed');").unwrap();
        commit_fixture(&remote, "frontend");
        let frontend = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        let frontend_identity = core_key(&session, &frontend).unwrap();
        assert_ne!(frontend_identity.key, docs_identity.key);
        assert_eq!(frontend_identity.native_key, docs_identity.native_key);
        assert!(cached_core(&session, &frontend, &frontend_identity).unwrap().is_none());

        std::fs::write(remote.join("portable-next/src/child.rs"), "pub fn child() { println!(\"changed\"); }\n").unwrap();
        commit_fixture(&remote, "rust");
        let rust = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        let rust_identity = core_key(&session, &rust).unwrap();
        assert_ne!(rust_identity.native_key, frontend_identity.native_key);
        assert!(cached_core(&session, &rust, &rust_identity).unwrap().is_none());

        std::fs::write(remote.join("profiles/fixture/profile.json"), "{\"fixture\":2}").unwrap();
        commit_fixture(&remote, "included profile");
        let profile = fetch_revision(&mut session, false, &cancel).unwrap().unwrap();
        assert_ne!(core_key(&session, &profile).unwrap().native_key, rust_identity.native_key);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn core_cache_rejects_tampering() {
        let root = std::env::temp_dir().join(format!("dbm-dev-cache-{}-{}", std::process::id(), nonce()));
        let session = Session {
            schema_version: 1, id: "0123456789abcdef".into(), project: "drmBuildManager".into(), origin: "https://github.com/dreamkinRU/drmBuildManager.git".into(), branch: "develop".into(), root: root.clone(), stable_exe: root.join("stable.exe"), stable_config: root.clone(), tracked_sha: None, current_sha: None, last_good_sha: None, running_sha: None, last_good_key: None, last_good_native_key: None, phase: "ready".into(), commit_date: String::new(), version: None, classification: "core".into(), actions: vec![], changed_paths: vec![], cache_hit: false, last_duration_ms: None, operation: String::new(), recovery: None, queue: RevisionQueue::default(), failure: FailureGuard::default(), building_sha: None, cache_key: None, cache_native_key: None, target_reused: None, restart_deferred_reason: None, prepared_core: None, native_dev: false, studio_root: None, studio_executable: None, studio_runtime_sha256: None, studio_executable_sha256: None, published_sha: None, compile_count: 0, publication_count: 0, studio_contract_v2: false, studio_status: None, events: vec![],
        };
        let key = "a".repeat(64);
        let (receipt_path, executable) = verified_paths(&session, &key).unwrap();
        std::fs::create_dir_all(receipt_path.parent().unwrap()).unwrap();
        std::fs::write(&executable, b"first").unwrap();
        let receipt = CoreReceipt { schema_version: 2, key: key.clone(), native_key: "d".repeat(64), source_sha: "b".repeat(40), tree_sha: "c".repeat(40), target: "fixture-target".into(), toolchain_sha256: "e".repeat(64), executable_sha256: file_sha256(&executable).unwrap(), executable: format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX), created_at: now(), duration_ms: 1 };
        write_json(&receipt_path, &receipt).unwrap();
        let parsed: CoreReceipt = serde_json::from_slice(&std::fs::read(&receipt_path).unwrap()).unwrap();
        assert_eq!(parsed.executable_sha256, receipt.executable_sha256);
        std::fs::write(&executable, b"tampered").unwrap();
        assert_ne!(file_sha256(&executable).unwrap(), parsed.executable_sha256);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn update_lock_excludes_active_owner_and_preserves_stale() {
        let root = std::env::temp_dir().join(format!("dbm-dev-lock-{}-{}", std::process::id(), nonce()));
        std::fs::create_dir_all(root.join("logs")).unwrap();
        let session = Session {
            schema_version: 1, id: "0123456789abcdef".into(), project: "drmBuildManager".into(), origin: "https://github.com/dreamkinRU/drmBuildManager.git".into(), branch: "develop".into(), root: root.clone(), stable_exe: root.join("stable.exe"), stable_config: root.clone(), tracked_sha: None, current_sha: None, last_good_sha: None, running_sha: None, last_good_key: None, last_good_native_key: None, phase: "ready".into(), commit_date: String::new(), version: None, classification: "none".into(), actions: vec![], changed_paths: vec![], cache_hit: false, last_duration_ms: None, operation: String::new(), recovery: None, queue: RevisionQueue::default(), failure: FailureGuard::default(), building_sha: None, cache_key: None, cache_native_key: None, target_reused: None, restart_deferred_reason: None, prepared_core: None, native_dev: false, studio_root: None, studio_executable: None, studio_runtime_sha256: None, studio_executable_sha256: None, published_sha: None, compile_count: 0, publication_count: 0, studio_contract_v2: false, studio_status: None, events: vec![],
        };
        let first = UpdateLock::acquire(&session).unwrap();
        assert!(UpdateLock::acquire(&session).is_err());
        drop(first);
        let second = UpdateLock::acquire(&session).unwrap();
        drop(second);
        std::fs::write(root.join("update.lock"), format!("{}:stale", u32::MAX)).unwrap();
        let third = UpdateLock::acquire(&session).unwrap();
        assert!(std::fs::read_dir(session.logs()).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with("stale-update-")));
        drop(third);
        assert!(!root.join("update.lock").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_session_recovers_last_good_without_deleting_pending() {
        let root = std::env::temp_dir().join(format!("dbm-dev-recovery-{}-{}", std::process::id(), nonce()));
        std::fs::create_dir_all(root.join("repo")).unwrap();
        std::fs::create_dir_all(root.join("logs")).unwrap();
        let old = "a".repeat(40);
        let pending = "b".repeat(40);
        let mut session = Session {
            schema_version: 1, id: "0123456789abcdef".into(), project: "drmBuildManager".into(), origin: "https://github.com/dreamkinRU/drmBuildManager.git".into(), branch: "develop".into(), root: root.clone(), stable_exe: root.join("stable.exe"), stable_config: root.clone(), tracked_sha: Some(pending.clone()), current_sha: Some(pending.clone()), last_good_sha: Some(old.clone()), running_sha: Some(old.clone()), last_good_key: Some("c".repeat(64)), last_good_native_key: None, phase: "building".into(), commit_date: String::new(), version: None, classification: "core".into(), actions: vec![], changed_paths: vec![], cache_hit: false, last_duration_ms: None, operation: String::new(), recovery: None, queue: RevisionQueue::default(), failure: FailureGuard::default(), building_sha: None, cache_key: None, cache_native_key: None, target_reused: None, restart_deferred_reason: None, prepared_core: None, native_dev: true, studio_root: None, studio_executable: None, studio_runtime_sha256: None, studio_executable_sha256: None, published_sha: None, compile_count: 0, publication_count: 0, studio_contract_v2: false, studio_status: None, events: vec![],
        };
        session.save().unwrap();
        std::fs::create_dir_all(session.workspace(&pending)).unwrap();
        let recovery = session.recover().unwrap().unwrap();
        assert!(recovery.contains(&pending));
        assert_eq!(session.tracked_sha.as_deref(), Some(old.as_str()));
        assert_eq!(session.current_sha.as_deref(), Some(old.as_str()));
        assert_eq!(session.running_sha.as_deref(), Some(old.as_str()));
        assert!(session.workspace(&pending).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn studio_path_guard_failures_are_fatal_not_transient() {
        for line in [
            "Error: DEV path verification failed (exit=3): Access denied",
            "Error: DEV path contains a reparse point",
            "Error: DEV path contains a symlink or junction",
            "Error: DEV session must be absolute",
        ] {
            assert!(super::fatal_studio_guard_line(line), "{line}");
        }
        for line in [
            "Error: connection reset",
            "Studio path available",
            "DEV path verification failed (exit=3)",
            "normal runtime output",
        ] {
            assert!(!super::fatal_studio_guard_line(line), "{line}");
        }
    }

}
