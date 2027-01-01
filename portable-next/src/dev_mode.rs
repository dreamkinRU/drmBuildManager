use super::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::collections::BTreeMap;

const POLL_INTERVAL: Duration = Duration::from_secs(8);
const BUILD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(30);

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
    remote_sha: String,
    commit_date: String,
    version: Option<String>,
    classification: String,
    actions: Vec<String>,
    changed_paths: Vec<String>,
    cache_hit: bool,
    last_duration_ms: Option<u64>,
    operation: String,
    recovery: Option<String>,
    can_return_stable: bool,
    events: Vec<DevEvent>,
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
            remote_sha: String::new(),
            commit_date: String::new(),
            version: None,
            classification: "none".into(),
            actions: vec![],
            changed_paths: vec![],
            cache_hit: false,
            last_duration_ms: None,
            operation: "Stable".into(),
            recovery: None,
            can_return_stable: false,
            events: vec![],
        }
    }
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

    fn snapshot(&self) -> DevSnapshot {
        DevSnapshot {
            active: self.phase != "stopped",
            mode: if self.native_dev { "dev".into() } else { "stable".into() },
            phase: self.phase.clone(),
            project: self.project.clone(),
            origin: self.origin.clone(),
            branch: self.branch.clone(),
            session_root: self.root.to_string_lossy().into_owned(),
            workspace: self.current_sha.as_ref().map(|sha| self.workspace(sha).to_string_lossy().into_owned()).unwrap_or_default(),
            sha: self.current_sha.clone().unwrap_or_default(),
            running_sha: self.running_sha.clone().unwrap_or_default(),
            remote_sha: self.tracked_sha.clone().unwrap_or_default(),
            commit_date: self.commit_date.clone(),
            version: self.version.clone(),
            classification: self.classification.clone(),
            actions: self.actions.clone(),
            changed_paths: self.changed_paths.clone(),
            cache_hit: self.cache_hit,
            last_duration_ms: self.last_duration_ms,
            operation: self.operation.clone(),
            recovery: self.recovery.clone(),
            can_return_stable: self.native_dev,
            events: self.events.clone(),
        }
    }

    fn save(&self) -> Result<(), String> { write_json(&self.marker(), self) }
}

struct DevInner {
    snapshot: DevSnapshot,
    session: Option<Session>,
    cancel: Option<Arc<AtomicBool>>,
    worker: Option<JoinHandle<()>>,
    generation: u64,
}

impl Default for DevInner {
    fn default() -> Self {
        Self { snapshot: DevSnapshot::default(), session: None, cancel: None, worker: None, generation: 0 }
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
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CoreReceipt {
    schema_version: u32,
    key: String,
    source_sha: String,
    tree_sha: String,
    executable_sha256: String,
    executable: String,
    created_at: u64,
    duration_ms: u64,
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
    Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]).output().ok().is_some_and(|output| {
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

fn builder_origin(origin: &str) -> Option<String> {
    let normalized = origin.trim().trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/').to_ascii_lowercase();
    let repository = normalized
        .strip_prefix("https://github.com/")
        .or_else(|| normalized.strip_prefix("http://github.com/"))
        .or_else(|| normalized.strip_prefix("ssh://git@github.com/"))
        .or_else(|| normalized.strip_prefix("git@github.com:"))
        .unwrap_or(&normalized);
    (repository == "dreamkinru/drmbuildmanager").then(|| "https://github.com/dreamkinRU/drmBuildManager.git".into())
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
    if paths.iter().all(|path| frontend(path) || metadata(path)) && paths.iter().any(|path| frontend(path)) { return "frontend-core"; }
    if paths.iter().all(|path| metadata(path)) { return "metadata"; }
    if paths.iter().all(|path| ci(path)) { return "ci"; }
    if paths.iter().all(|path| core(path) || frontend(path) || metadata(path)) && paths.iter().any(|path| core(path)) { return "core"; }
    "full"
}

fn actions_for(classification: &str, core_required: bool) -> Vec<String> {
    let mut actions = Vec::new();
    match classification {
        "none" => actions.push("Изменений нет; сборка не требуется".into()),
        "frontend-css" => actions.push("Применить CSS без Core-сборки и перезапуска".into()),
        "frontend-core" => actions.push("HTML/JS: точечная Builder Core-сборка и restart; hot reload без Core не входит в пакет".into()),
        "metadata" => actions.push("Обновить метаданные без компиляции".into()),
        "ci" => actions.push("Workflow изменён; локальный и тяжёлый CI не запускаются".into()),
        "core" => actions.push("Собрать только изменённый Builder Core".into()),
        "full" => actions.push("Неизвестные входы: консервативная сборка Builder Core".into()),
        _ => actions.push("Классификация недоступна".into()),
    }
    if core_required && classification != "frontend-core" && classification != "core" && classification != "full" {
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

impl Session {
    fn create(workspace: &str, branch: &str, dev_root: PathBuf) -> Result<Self, String> {
        if !valid_branch(branch) { return Err("Допустимы только develop и feature/<имя>".into()); }
        let project = inspect(workspace.to_string())?;
        let origin = builder_origin(&project.origin).ok_or("Builder DEV принимает только dreamkinRU/drmBuildManager; Studio orchestration отдельна: drmLLMstudio#575")?;
        let (stable_exe, stable_config) = stable_identity()?;
        Self::create_at("drmBuildManager".into(), origin, branch, dev_root, stable_exe, stable_config)
    }

    fn create_at(project: String, origin: String, branch: &str, dev_root: PathBuf, stable_exe: PathBuf, stable_config: PathBuf) -> Result<Self, String> {
        if !valid_branch(branch) { return Err("Недопустимая ветка DEV".into()); }
        if builder_origin(&origin).as_deref() != Some(origin.as_str()) { return Err("Недопустимый origin DEV".into()); }
        let native_dev = std::env::var_os("DBM_DEV_SESSION").is_some();
        let id = build_graph::digest(format!("{origin}\0{branch}").as_bytes())[..16].to_string();
        let root = dev_root.canonicalize().map_err(|e| format!("DEV root: {e}"))?.join(&id);
        if root.join("session.json").is_file() {
            let mut session = Self::load(&root)?;
            if session.origin != origin || session.branch != branch || session.stable_exe != stable_exe || session.stable_config != stable_config {
                return Err("Сессия DEV привязана к другому источнику или Stable".into());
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
            native_dev,
            events: vec![],
        };
        git(&root, &["init", "--bare", "--template=", session.repo().to_str().ok_or("Некорректный путь Git")?])?;
        let repo = session.repo();
        git(&repo, &["remote", "add", "origin", &origin])?;
        git(&repo, &["config", "core.hooksPath", session.root.join("empty-hooks").to_str().ok_or("Некорректный путь hooks")?])?;
        git(&repo, &["config", "core.fsmonitor", "false"])?;
        git(&repo, &["config", "submodule.recurse", "false"])?;
        session.save()?;
        Ok(session)
    }

    fn load(root: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(root.join("session.json")).map_err(|e| format!("Чтение сессии DEV: {e}"))?;
        let mut session: Self = serde_json::from_slice(&bytes).map_err(|e| format!("Разбор сессии DEV: {e}"))?;
        if session.schema_version != 1 || session.id.len() != 16 || !valid_branch(&session.branch) || builder_origin(&session.origin).as_deref() != Some(session.origin.as_str()) {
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
        session.native_dev = std::env::var_os("DBM_DEV_SESSION").is_some_and(|value| PathBuf::from(value).canonicalize().ok().as_ref() == Some(&expected));
        session.events = read_journal(&session.logs());
        Ok(session)
    }

    fn recover(&mut self) -> Result<Option<String>, String> {
        if !matches!(self.phase.as_str(), "updating" | "building" | "restarting") { return Ok(None); }
        let _lock = UpdateLock::acquire(self)?;
        let pending = self.tracked_sha.clone();
        self.tracked_sha = self.last_good_sha.clone();
        self.current_sha = self.last_good_sha.clone();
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

fn publish(inner: &Arc<Mutex<DevInner>>, session: &Session, generation: u64) {
    if let Ok(mut state) = inner.lock() {
        if state.generation != generation { return; }
        state.snapshot = session.snapshot();
        state.session = Some(session.clone());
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

fn clean_worktree(session: &Session, path: &Path, sha: &str) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| format!("Worktree DEV: {e}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() { return Err("Worktree DEV подменён ссылкой".into()); }
    let parent = session.worktrees().canonicalize().map_err(|e| e.to_string())?;
    let canonical = path.canonicalize().map_err(|e| e.to_string())?;
    if canonical.parent() != Some(parent.as_path()) || canonical.as_path() != path { return Err("Каталог worktree DEV подменён".into()); }
    if git(path, &["rev-parse", "--verify", "HEAD"])? != sha { return Err("SHA изолированного worktree изменён".into()); }
    if git(path, &["rev-parse", "--abbrev-ref", "HEAD"])? != "HEAD" { return Err("Изолированный worktree не отсоединён".into()); }
    let status = git(path, &["status", "--porcelain=v1", "-z", "--ignored", "-uall"])?;
    if !status.is_empty() { return Err(format!("Dirty worktree DEV сохранён без изменений: {}", status.replace('\0', "; "))); }
    Ok(())
}

fn fetch_revision(session: &mut Session, initial: bool, cancel: &AtomicBool) -> Result<Option<Revision>, String> {
    let repo = session.repo();
    let previous = session.tracked_sha.clone();
    let mut args = vec!["fetch".to_string()];
    if previous.is_none() { args.push("--depth=1".into()); }
    args.extend(["--no-tags".into(), "--no-recurse-submodules".into(), "--refmap=".into(), "origin".into(), format!("refs/heads/{}", session.branch)]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    network_git(&repo, &refs, || cancel.load(Ordering::Relaxed), |_| {})?;
    let target = git(&repo, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"])?;
    if target.len() != 40 || !target.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("GitHub вернул некорректный SHA".into()); }
    if let Some(current) = session.current_sha.clone() {
        clean_worktree(session, &session.workspace(&current), &current)?;
    }
    if previous.as_deref() == Some(target.as_str()) && !initial { return Ok(None); }
    if let Some(old) = &previous {
        if old != &target { git(&repo, &["merge-base", "--is-ancestor", old, &target]).map_err(|_| "Ветка DEV переписана; требуется новая сессия без force".to_string())?; }
    }
    let entries = git(&repo, &["ls-tree", "-r", "-z", &target])?;
    if entries.split('\0').any(|entry| !entry.is_empty() && !entry.starts_with("100644 blob ") && !entry.starts_with("100755 blob ")) {
        return Err("В DEV запрещены символические ссылки и подмодули".into());
    }
    let workspace = session.workspace(&target);
    if workspace.exists() {
        clean_worktree(session, &workspace, &target)?;
    } else {
        std::fs::create_dir_all(session.worktrees()).map_err(|e| e.to_string())?;
        git(&repo, &["-c", "submodule.recurse=false", "worktree", "add", "--detach", "--", workspace.to_str().ok_or("Некорректный путь worktree")?, &target])?;
        clean_worktree(session, &workspace, &target)?;
    }
    let details = git(&repo, &["show", "-s", "--format=%H%x09%cI", &target])?;
    let (sha, commit_date) = details.split_once('\t').ok_or("Некорректные данные коммита")?;
    if sha != target { return Err("SHA коммита изменился во время получения".into()); }
    let classification_base = session.last_good_sha.clone().or_else(|| previous.clone());
    let changed = if let Some(old) = &classification_base {
        git(&repo, &["diff", "--name-only", "-z", "--no-renames", old, &target])?
    } else {
        git(&repo, &["ls-tree", "-r", "--name-only", "-z", &target])?
    };
    let changed_paths: Vec<String> = changed.split('\0').filter(|path| !path.is_empty()).map(str::to_string).collect();
    let version = commit_version(&workspace, &target);
    session.tracked_sha = Some(target.clone());
    session.current_sha = Some(target.clone());
    session.phase = "updating".into();
    session.save()?;
    Ok(Some(Revision { sha: target, previous: classification_base, workspace, commit_date: commit_date.into(), version, changed_paths }))
}

fn verify_frontend(session: &Session, revision: &Revision) -> Result<bool, String> {
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    let mut files = BTreeMap::new();
    for name in ["index.html", "style.css", "app.js"] {
        let path = revision.workspace.join("portable-next/ui").join(name);
        let bytes = std::fs::read(&path).map_err(|e| format!("Frontend {name}: {e}"))?;
        files.insert(name.to_string(), build_graph::digest(&bytes));
    }
    let receipt = session.cache().join("frontend").join(format!("{}.json", revision.sha));
    if receipt.is_file() {
        let old: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(&receipt).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if old == files { return Ok(true); }
        return Err("Frontend cache receipt не совпадает с проверенными файлами".into());
    }
    std::fs::create_dir_all(receipt.parent().ok_or("Нет каталога frontend cache")?).map_err(|e| e.to_string())?;
    write_json(&receipt, &files)?;
    Ok(false)
}

fn tool_output(executable: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(executable).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{executable}: {e}"))?;
    if !output.status.success() { return Err(format!("{executable}: {}", String::from_utf8_lossy(&output.stderr).trim())); }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

fn core_key(_session: &Session, revision: &Revision) -> Result<(String, String, String), String> {
    let tree = git(&revision.workspace, &["rev-parse", "HEAD^{tree}"])?;
    let rustc = tool_output("rustc", &["-vV"])?;
    let cargo = tool_output("cargo", &["--version"])?;
    let mut recipe = Vec::new();
    for name in ["Cargo.toml", "Cargo.lock", "build.rs", "tauri.conf.json"] {
        recipe.extend(std::fs::read(revision.workspace.join("portable-next").join(name)).map_err(|e| format!("{name}: {e}"))?);
    }
    let key = build_graph::digest(format!("{}\0{}\0{}\0{}", revision.sha, tree, rustc, cargo).as_bytes());
    let key = build_graph::digest(format!("{key}\0{}", build_graph::digest(&recipe)).as_bytes());
    Ok((key, tree, format!("{rustc}\n{cargo}")))
}

fn verified_paths(session: &Session, key: &str) -> Result<(PathBuf, PathBuf), String> {
    if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("Некорректный ключ Core cache".into()); }
    let directory = session.cache().join("verified").join(key);
    let executable = directory.join(format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX));
    Ok((directory.join("receipt.json"), executable))
}

fn cached_core(session: &Session, revision: &Revision) -> Result<Option<(String, PathBuf, u64)>, String> {
    let started = std::time::Instant::now();
    let (key, tree, _) = core_key(session, revision)?;
    let (receipt_path, executable) = verified_paths(session, &key)?;
    if !receipt_path.is_file() { return Ok(None); }
    let receipt: CoreReceipt = serde_json::from_slice(&std::fs::read(&receipt_path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let expected_name = format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX);
    if receipt.schema_version != 1 || receipt.key != key || receipt.source_sha != revision.sha || receipt.tree_sha != tree || receipt.executable != expected_name {
        return Err("Core cache receipt относится к другому входу".into());
    }
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    let actual = file_sha256(&executable)?;
    if actual != receipt.executable_sha256 { return Err("SHA-256 кэшированного Core EXE не совпадает; кэш не принят".into()); }
    Ok(Some((key, executable, started.elapsed().as_millis() as u64)))
}

fn existing_core(session: &Session) -> Result<(PathBuf, u64), String> {
    let started = std::time::Instant::now();
    let sha = session.running_sha.as_ref().ok_or("Нет running SHA для DEV")?;
    let key = session.last_good_key.as_ref().ok_or("Нет ключа verified Core")?;
    let (receipt_path, executable) = verified_paths(session, key)?;
    let receipt: CoreReceipt = serde_json::from_slice(&std::fs::read(&receipt_path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let workspace = session.workspace(sha);
    let tree = git(&workspace, &["rev-parse", "HEAD^{tree}"])?;
    let expected_name = format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX);
    if receipt.schema_version != 1 || receipt.key != key.as_str() || receipt.source_sha != sha.as_str() || receipt.tree_sha != tree || receipt.executable != expected_name {
        return Err("Verified Core относится к другой ревизии".into());
    }
    clean_worktree(session, &workspace, sha)?;
    if file_sha256(&executable)? != receipt.executable_sha256 { return Err("SHA-256 verified Core не совпадает".into()); }
    Ok((executable, started.elapsed().as_millis() as u64))
}

fn run_core_build(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, revision: &Revision, cancel: &AtomicBool) -> Result<(String, PathBuf, u64), String> {
    let started = std::time::Instant::now();
    let (key, tree, _) = core_key(session, revision)?;
    let (receipt_path, verified_exe) = verified_paths(session, &key)?;
    let target = session.cache().join("target");
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(session.logs()).map_err(|e| e.to_string())?;
    let log_path = session.logs().join(format!("core-{}-{}.log", &revision.sha[..12], nonce()));
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let manifest = revision.workspace.join("portable-next/Cargo.toml");
    let mut command = Command::new("cargo");
    command.args(["build", "--release", "--locked", "--manifest-path"]).arg(&manifest)
        .current_dir(&revision.workspace)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_TERM_COLOR", "never")
        .env("DBM_CONFIG_DIR", session.data())
        .env("DBM_DEV_BUILD", "1")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    session.phase = "building".into();
    session.operation = "Core: cargo build --release --locked".into();
    publish(inner, session, generation);
    record(app, inner, session, generation, "build", format!("Core build started · {}", revision.sha), None);
    #[cfg(windows)]
    let (mut child, _owned_job) = process_tree::Job::spawn(&mut command).map_err(|e| format!("Запуск Core build: {e}"))?;
    #[cfg(not(windows))]
    let mut child = command.spawn().map_err(|e| format!("Запуск Core build: {e}"))?;
    let stdout = child.stdout.take().ok_or("Core stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("Core stderr unavailable")?;
    let out_log = log.try_clone().map_err(|e| e.to_string())?;
    let err_log = log.try_clone().map_err(|e| e.to_string())?;
    let out = std::thread::spawn(move || -> std::io::Result<()> { let mut reader = BufReader::new(stdout); let mut log = out_log; let mut bytes = Vec::new(); loop { bytes.clear(); let read = reader.read_until(b'\n', &mut bytes)?; if read == 0 { break; } log.write_all(&bytes)?; } log.flush() });
    let err = std::thread::spawn(move || -> std::io::Result<()> { let mut reader = BufReader::new(stderr); let mut log = err_log; let mut bytes = Vec::new(); loop { bytes.clear(); let read = reader.read_until(b'\n', &mut bytes)?; if read == 0 { break; } log.write_all(&bytes)?; } log.flush() });
    let status = loop {
        if cancel.load(Ordering::Relaxed) { let _ = child.kill(); let _ = child.wait(); break Err("Core build остановлен пользователем".to_string()); }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(error) => { let _ = child.kill(); let _ = child.wait(); break Err(format!("Core build: {error}")); }
        }
        if started.elapsed() >= BUILD_TIMEOUT { let _ = child.kill(); let _ = child.wait(); break Err("Core build: превышен лимит 15 минут".into()); }
        std::thread::sleep(Duration::from_millis(100));
    };
    #[cfg(windows)]
    drop(_owned_job);
    let out_result = out.join().map_err(|_| "Core stdout reader panicked".to_string())?;
    let err_result = err.join().map_err(|_| "Core stderr reader panicked".to_string())?;
    let status = status?;
    out_result.map_err(|e| format!("Журнал Core stdout: {e}"))?;
    err_result.map_err(|e| format!("Журнал Core stderr: {e}"))?;
    if !status.success() { return Err(format!("Core build завершился с ошибкой. Журнал: {}", log_path.display())); }
    clean_worktree(session, &revision.workspace, &revision.sha)?;
    if git(&revision.workspace, &["rev-parse", "HEAD^{tree}"])? != tree { return Err("Дерево исходников изменилось во время Core build".into()); }
    let built = target.join("release").join(format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX));
    let hash = file_sha256(&built)?;
    let directory = verified_exe.parent().ok_or("Нет каталога verified Core")?;
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let temporary = directory.join(format!(".dev-core-{}-{}.part", std::process::id(), nonce()));
    std::fs::copy(&built, &temporary).map_err(|e| e.to_string())?;
    if file_sha256(&temporary)? != hash { let _ = std::fs::remove_file(&temporary); return Err("Копия Core EXE не прошла SHA-256".into()); }
    std::fs::rename(&temporary, &verified_exe).map_err(|e| format!("Сохранение verified Core: {e}"))?;
    let duration_ms = started.elapsed().as_millis() as u64;
    let receipt = CoreReceipt { schema_version: 1, key: key.clone(), source_sha: revision.sha.clone(), tree_sha: tree, executable_sha256: hash, executable: format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX), created_at: now(), duration_ms };
    write_json(&receipt_path, &receipt)?;
    record(app, inner, session, generation, "cache", format!("Core EXE сохранён с проверенным SHA-256 · {}", verified_exe.display()), Some(duration_ms));
    Ok((key, verified_exe, duration_ms))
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
        std::thread::sleep(Duration::from_millis(100));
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

fn restart_dev(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, executable: &Path, cancel: &AtomicBool) -> Result<(), String> {
    restart_dev_with_spawn(app, inner, session, generation, cancel, |session| spawn_with_health(session, executable, true))
}

fn restart_dev_with_spawn<A: DevApp + ?Sized>(app: &A, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, cancel: &AtomicBool, spawn: impl FnOnce(&Session) -> Result<(std::process::Child, PathBuf), String>) -> Result<(), String> {
    let sha = session.running_sha.clone().ok_or("Нет подтверждённого running SHA")?;
    let workspace = session.workspace(&sha);
    clean_worktree(session, &workspace, &sha)?;
    session.phase = "restarting".into();
    session.operation = "Безопасный restart: ожидание health ack".into();
    session.save()?;
    publish(inner, session, generation);
    let (mut child, health) = spawn(session)?;
    match wait_for_health(&mut child, &health, cancel) {
        Ok(()) => {
            session.phase = "ready".into();
            session.operation = "DEV health ack получен; отслеживание GitHub продолжено".into();
            if let Err(error) = session.save() {
                rollback_child(&mut child, &health);
                return Err(format!("Сохранение состояния после health ack: {error}"));
            }
            record(app, inner, session, generation, "restart", format!("DEV health ack получен · PID {}", child.id()), None);
            app.exit_app(0);
            Ok(())
        }
        Err(error) => {
            rollback_child(&mut child, &health);
            session.phase = if session.last_good_sha.is_some() { "ready".into() } else { "failed".into() };
            session.operation = "Предыдущий DEV сохранён; restart не выполнен".into();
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

fn process_once(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: &mut Session, generation: u64, initial: bool, cancel: &AtomicBool) -> Result<bool, String> {
    let started = std::time::Instant::now();
    let Some(revision) = fetch_revision(session, initial, cancel)? else {
        if session.phase != "failed" { session.phase = "ready".into(); session.operation = "Отслеживание GitHub · интервал 8 с".into(); publish(inner, session, generation); }
        return Ok(false);
    };
    let already_processed = initial && session.last_good_sha.as_deref() == Some(revision.sha.as_str());
    let classification = if already_processed {
        if session.classification == "frontend-css" { "frontend-css" } else { "none" }
    } else {
        classify(&revision.changed_paths, revision.previous.is_none())
    };
    let core_required = if already_processed { false } else if initial {
        session.running_sha.is_none() || matches!(classification, "frontend-core" | "core" | "full")
    } else {
        matches!(classification, "frontend-core" | "core" | "full")
    };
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
    verify_frontend(session, &revision)?;
    let mut restart = false;
    if core_required {
        let cached = cached_core(session, &revision)?;
        let (key, executable, duration_ms) = match cached {
            Some((key, executable, duration_ms)) => {
                session.cache_hit = true;
                session.actions.push("Core cache hit: входы и SHA-256 EXE проверены; компиляция не запущена".into());
                record(app, inner, session, generation, "cache", format!("Core cache hit · {}", revision.sha), Some(duration_ms));
                (key, executable, duration_ms)
            }
            None => run_core_build(app, inner, session, generation, &revision, cancel)?,
        };
        session.running_sha = Some(revision.sha.clone());
        session.last_good_key = Some(key);
        session.last_duration_ms = Some(duration_ms);
        restart = true;
        session.actions.push(format!("Verified Core: {}", executable.display()));
    } else if initial && !session.native_dev && session.running_sha.is_some() {
        let (executable, duration_ms) = existing_core(session)?;
        session.cache_hit = true;
        session.last_duration_ms = Some(duration_ms);
        session.actions.push("Повторный вход DEV: существующий verified Core проверен без компиляции".into());
        session.actions.push(format!("Verified Core: {}", executable.display()));
        restart = true;
        record(app, inner, session, generation, "cache", "Повторный вход DEV использует проверенный Core cache".into(), Some(duration_ms));
    }
    session.current_sha = Some(revision.sha.clone());
    session.last_good_sha = Some(revision.sha.clone());
    session.phase = "ready".into();
    session.operation = if restart { "Core готов; безопасный restart".into() } else { "Отслеживание GitHub · интервал 8 с".into() };
    session.last_duration_ms = Some(started.elapsed().as_millis() as u64);
    session.save()?;
    let operation = session.operation.clone();
    let duration_ms = session.last_duration_ms;
    record(app, inner, session, generation, if restart { "restart" } else { "frontend" }, operation, duration_ms);
    Ok(restart)
}

fn run_worker(app: tauri::AppHandle, inner: Arc<Mutex<DevInner>>, mut session: Session, generation: u64, cancel: Arc<AtomicBool>) {
    let mut initial = true;
    loop {
        if cancel.load(Ordering::Relaxed) { break; }
        let _update = match UpdateLock::acquire(&session) {
            Ok(lock) => lock,
            Err(error) => {
                session.phase = "failed".into();
                session.operation = error.clone();
                let _ = session.save();
                record(&app, &inner, &mut session, generation, "error", error, None);
                return;
            }
        };
        match process_once(&app, &inner, &mut session, generation, initial, &cancel) {
            Ok(restart) => {
                initial = false;
                if restart {
                    let key = session.last_good_key.clone().unwrap_or_default();
                    let executable = verified_paths(&session, &key).map(|(_, path)| path);
                    match executable {
                        Ok(executable) => {
                            let current = std::env::current_exe().ok().and_then(|path| path.canonicalize().ok());
                            let same = current.as_ref().and_then(|path| path.canonicalize().ok()).zip(executable.canonicalize().ok()).is_some_and(|(current, executable)| current == executable);
                            if session.native_dev && same && session.current_sha == session.running_sha {
                                record(&app, &inner, &mut session, generation, "cache", "Текущий process уже использует этот verified EXE; restart не требуется".into(), None);
                            } else if restart_dev(&app, &inner, &mut session, generation, &executable, &cancel).is_ok() { return; }
                        }
                        Err(error) => record(&app, &inner, &mut session, generation, "error", error, None),
                    }
                }
            }
            Err(error) => {
                session.phase = "failed".into();
                session.operation = error.clone();
                session.recovery = session.last_good_sha.clone().map(|sha| format!("Последняя рабочая ревизия {sha} и её verified EXE сохранены"));
                let _ = session.save();
                record(&app, &inner, &mut session, generation, "error", error, None);
                initial = false;
            }
        }
        drop(_update);
        for _ in 0..(POLL_INTERVAL.as_millis() / 200) {
            if cancel.load(Ordering::Relaxed) { return; }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn retire_worker(inner: &Arc<Mutex<DevInner>>) -> Option<JoinHandle<()>> {
    let mut state = inner.lock().ok()?;
    state.generation = state.generation.wrapping_add(1);
    if let Some(cancel) = &state.cancel { cancel.store(true, Ordering::Relaxed); }
    state.cancel = None;
    state.worker.take()
}

fn spawn_worker(app: &tauri::AppHandle, inner: &Arc<Mutex<DevInner>>, session: Session) -> Result<(), String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let generation = {
        let mut state = inner.lock().map_err(|e| e.to_string())?;
        state.cancel = Some(cancel.clone());
        state.generation
    };
    let thread_app = app.clone();
    let thread_inner = inner.clone();
    let thread_cancel = cancel.clone();
    let handle = std::thread::Builder::new().name("builder-live-dev".into()).spawn(move || run_worker(thread_app, thread_inner, session, generation, thread_cancel)).map_err(|e| e.to_string())?;
    inner.lock().map_err(|e| e.to_string())?.worker = Some(handle);
    Ok(())
}

fn starting_snapshot(workspace: &str, branch: &str) -> DevSnapshot {
    DevSnapshot { active: true, phase: "starting".into(), branch: branch.into(), workspace: workspace.into(), operation: "Запрос DEV принят; инициализация изолированной сессии".into(), mode: if std::env::var_os("DBM_DEV_SESSION").is_some() { "dev".into() } else { "stable".into() }, can_return_stable: std::env::var_os("DBM_DEV_SESSION").is_some(), ..DevSnapshot::default() }
}

#[tauri::command]
pub(crate) async fn dev_start(app: tauri::AppHandle, app_state: tauri::State<'_, AppState>, state: tauri::State<'_, DevState>, workspace: String, branch: String) -> Result<DevSnapshot, String> {
    if !valid_branch(&branch) { return Err("Допустимы только develop и feature/<имя>".into()); }
    let job = app_state.0.lock().map_err(|e| e.to_string())?;
    if job.running || job.updating || launched_app_running()? { return Err("Завершите Stable-сборку, обновление или запущенное приложение перед DEV".into()); }
    let inner = state.inner.clone();
    let previous = retire_worker(&inner);
    let cancel = Arc::new(AtomicBool::new(false));
    let generation = {
        let mut current = inner.lock().map_err(|e| e.to_string())?;
        current.generation = current.generation.wrapping_add(1);
        current.session = None;
        current.snapshot = starting_snapshot(&workspace, &branch);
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
            Session::create(&workspace, &branch, dev_root)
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
                run_worker(thread_app, thread_inner, session, generation, thread_cancel);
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
pub(crate) fn dev_status(app: tauri::AppHandle, state: tauri::State<'_, DevState>) -> Result<DevSnapshot, String> {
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
        spawn_worker(&app, &inner, session)?;
    }
    let snapshot = inner.lock().map_err(|e| e.to_string())?.snapshot.clone();
    Ok(snapshot)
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

#[tauri::command]
pub(crate) fn dev_frontend_asset(state: tauri::State<'_, DevState>, asset: String) -> Result<String, String> {
    if asset != "style.css" { return Err("Builder DEV применяет только style.css; JS/HTML hot reload без Core не реализован".into()); }
    let state = state.inner.lock().map_err(|e| e.to_string())?;
    let session = state.session.as_ref().ok_or("DEV-сессия не активна")?;
    if !session.native_dev { return Err("CSS из DEV применяется только внутри изолированного DEV-процесса".into()); }
    if session.phase != "ready" || session.classification != "frontend-css" { return Err("Текущая ревизия не является CSS-only обновлением".into()); }
    let sha = session.current_sha.as_ref().ok_or("Нет SHA frontend")?;
    let workspace = session.workspace(sha);
    clean_worktree(session, &workspace, sha)?;
    let revision = Revision { sha: sha.clone(), previous: None, workspace, commit_date: String::new(), version: None, changed_paths: vec![] };
    verify_frontend(session, &revision)?;
    Ok(std::fs::read_to_string(session.workspace(sha).join("portable-next/ui/style.css")).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        std::fs::write(root.join("portable-next/tauri.conf.json"), "{\"version\":\"1.0.0\"}").unwrap();
        std::fs::write(root.join(".gitignore"), "*.tmp\n").unwrap();
        std::fs::write(root.join("tracked.txt"), "base\n").unwrap();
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
            native_dev: false,
            events: vec![],
        }
    }

    #[derive(Default)]
    struct FixtureApp {
        exits: Mutex<Vec<i32>>,
        events: Mutex<Vec<String>>,
    }

    impl DevApp for FixtureApp {
        fn emit_dev(&self, event: DevEvent) {
            self.events.lock().unwrap().push(event.kind);
        }

        fn exit_app(&self, code: i32) {
            self.exits.lock().unwrap().push(code);
        }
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
    fn branches_and_builder_only_origin_are_allowlisted() {
        for branch in ["develop", "feature/voice", "feature/agent-2/live_dev"] { assert!(valid_branch(branch), "{branch}"); }
        for branch in ["main", "stable", "release/x", "feature/../main", "feature/.hidden", "feature/x.lock", "feature/x..y"] { assert!(!valid_branch(branch), "{branch}"); }
        assert_eq!(builder_origin("git@github.com:dreamkinRU/drmBuildManager.git").as_deref(), Some("https://github.com/dreamkinRU/drmBuildManager.git"));
        assert_eq!(builder_origin("https://github.com/dreamkinRU/drmLLMstudio.git"), None);
        assert_eq!(builder_origin("https://example.com/dreamkinRU/drmBuildManager.git"), None);
    }

    #[test]
    fn classification_avoids_unnecessary_core_builds() {
        assert_eq!(classify(&[], false), "none");
        assert_eq!(classify(&strings(&["portable-next/ui/style.css"]), false), "frontend-css");
        assert_eq!(classify(&strings(&["portable-next/ui/style.css", "docs/DEV_LIVE.md"]), false), "frontend-css");
        assert_eq!(classify(&strings(&["portable-next/ui/app.js"]), false), "frontend-core");
        assert_eq!(classify(&strings(&["portable-next/src/main.rs"]), false), "core");
        assert_eq!(classify(&strings(&["docs/DEV_LIVE.md", "tests/dev/test_live.py"]), false), "metadata");
        assert_eq!(classify(&strings(&[".github/workflows/portable-next.yml"]), false), "ci");
        assert_eq!(classify(&strings(&["unknown/binary.bin"]), false), "full");
        assert_eq!(classify(&strings(&["portable-next/ui/style.css"]), true), "full");
        assert!(!actions_for("frontend-css", false).iter().any(|action| action.contains("cargo")));
        let frontend_actions = actions_for("frontend-core", true).join("\n");
        assert!(frontend_actions.contains("Core-сборка и restart"), "{frontend_actions}");
        assert!(frontend_actions.contains("hot reload без Core не входит в пакет"), "{frontend_actions}");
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

        let valid_path = session.logs().join("dev-health-restart-valid.ready");
        let spawn_path = valid_path.clone();
        let spawn_candidate = candidate.clone();
        restart_dev_with_spawn(&app, &inner, &mut session, 0, &cancel, move |_| {
            assert!(spawn_candidate.is_file());
            Ok((health_child("valid", &spawn_path), spawn_path.clone()))
        }).unwrap();
        assert_eq!(session.phase, "ready");
        assert_eq!(session.running_sha.as_deref(), Some(revision.sha.as_str()));
        assert_eq!(*app.exits.lock().unwrap(), vec![0]);
        assert!(valid_path.is_file());
        assert_eq!(std::fs::read(&previous).unwrap(), b"previous-good");
        std::fs::remove_file(&valid_path).unwrap();

        let wrong_path = session.logs().join("dev-health-restart-wrong.ready");
        let spawn_path = wrong_path.clone();
        let error = restart_dev_with_spawn(&app, &inner, &mut session, 0, &cancel, move |_| {
            Ok((health_child("wrong", &spawn_path), spawn_path.clone()))
        }).unwrap_err();
        assert!(error.contains("принадлежит другому"), "{error}");
        assert_eq!(session.phase, "ready");
        assert_eq!(session.running_sha.as_deref(), Some(revision.sha.as_str()));
        assert!(session.recovery.as_deref().is_some_and(|value| value.contains("принадлежит другому")));
        assert_eq!(*app.exits.lock().unwrap(), vec![0]);
        assert!(app.events.lock().unwrap().iter().any(|kind| kind == "recovery"));
        assert!(!wrong_path.exists());
        assert_eq!(std::fs::read(&candidate).unwrap(), b"candidate");
        assert_eq!(std::fs::read(&previous).unwrap(), b"previous-good");
        assert_eq!(std::fs::read(session.stable_config.join("settings.json")).unwrap(), b"stable-owner");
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
    fn core_cache_rejects_tampering() {
        let root = std::env::temp_dir().join(format!("dbm-dev-cache-{}-{}", std::process::id(), nonce()));
        let session = Session {
            schema_version: 1, id: "0123456789abcdef".into(), project: "drmBuildManager".into(), origin: "https://github.com/dreamkinRU/drmBuildManager.git".into(), branch: "develop".into(), root: root.clone(), stable_exe: root.join("stable.exe"), stable_config: root.clone(), tracked_sha: None, current_sha: None, last_good_sha: None, running_sha: None, last_good_key: None, phase: "ready".into(), commit_date: String::new(), version: None, classification: "core".into(), actions: vec![], changed_paths: vec![], cache_hit: false, last_duration_ms: None, operation: String::new(), recovery: None, native_dev: false, events: vec![],
        };
        let key = "a".repeat(64);
        let (receipt_path, executable) = verified_paths(&session, &key).unwrap();
        std::fs::create_dir_all(receipt_path.parent().unwrap()).unwrap();
        std::fs::write(&executable, b"first").unwrap();
        let receipt = CoreReceipt { schema_version: 1, key: key.clone(), source_sha: "b".repeat(40), tree_sha: "c".repeat(40), executable_sha256: file_sha256(&executable).unwrap(), executable: format!("drmbuildmanager{}", std::env::consts::EXE_SUFFIX), created_at: now(), duration_ms: 1 };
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
            schema_version: 1, id: "0123456789abcdef".into(), project: "drmBuildManager".into(), origin: "https://github.com/dreamkinRU/drmBuildManager.git".into(), branch: "develop".into(), root: root.clone(), stable_exe: root.join("stable.exe"), stable_config: root.clone(), tracked_sha: None, current_sha: None, last_good_sha: None, running_sha: None, last_good_key: None, phase: "ready".into(), commit_date: String::new(), version: None, classification: "none".into(), actions: vec![], changed_paths: vec![], cache_hit: false, last_duration_ms: None, operation: String::new(), recovery: None, native_dev: false, events: vec![],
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
            schema_version: 1, id: "0123456789abcdef".into(), project: "drmBuildManager".into(), origin: "https://github.com/dreamkinRU/drmBuildManager.git".into(), branch: "develop".into(), root: root.clone(), stable_exe: root.join("stable.exe"), stable_config: root.clone(), tracked_sha: Some(pending.clone()), current_sha: Some(pending.clone()), last_good_sha: Some(old.clone()), running_sha: Some(old.clone()), last_good_key: Some("c".repeat(64)), phase: "building".into(), commit_date: String::new(), version: None, classification: "core".into(), actions: vec![], changed_paths: vec![], cache_hit: false, last_duration_ms: None, operation: String::new(), recovery: None, native_dev: true, events: vec![],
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
}
