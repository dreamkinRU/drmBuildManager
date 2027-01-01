//! Локальное состояние и обезличенные метрики отдельной сессии Builder DEV.
use crate::{build_graph, write_json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const LIMIT: u64 = 4 * 1024 * 1024;
static IO: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = dir.join(name);
    if path.is_symlink() { return Err("Ссылка вместо файла DEV".into()); }
    Ok(path)
}

pub(crate) fn directory(root: &Path) -> Result<PathBuf, String> {
    let dir = root.join("data");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let canonical = dir.canonicalize().map_err(|e| e.to_string())?;
    if canonical.parent() != Some(root.canonicalize().map_err(|e| e.to_string())?.as_path())
        || canonical.file_name() != dir.file_name() {
        return Err("Каталог данных вне сессии DEV".into());
    }
    Ok(canonical)
}

fn load(dir: &Path, name: &str, owner: &str) -> Option<Value> {
    let path = file(dir, name).ok()?;
    if path.metadata().ok()?.len() > LIMIT { return None; }
    let item: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let payload = item["payload"].as_str()?;
    if item["digest"] != build_graph::digest(payload.as_bytes()) { return None; }
    let data: Value = serde_json::from_str(payload).ok()?;
    if data["version"] != 1 || data["owner"] != owner { return None; }
    Some(data["value"].clone())
}

fn save(dir: &Path, name: &str, owner: &str, value: &Value) -> Result<(), String> {
    let payload = json!({"version":1,"owner":owner,"value":value}).to_string();
    let envelope = json!({"digest":build_graph::digest(payload.as_bytes()),"payload":payload});
    if envelope.to_string().len() as u64 > LIMIT - 1024 { return Err("Слишком большой снимок DEV".into()); }
    write_json(&file(dir, name)?, &envelope)
}

pub(crate) fn checkpoint(dir: &Path, owner: &str, value: &Value) -> Result<(), String> {
    let _guard = IO.lock().map_err(|e| e.to_string())?;
    if value["ui"]["schema"] != 1 { return Err("Неверная версия интерфейса DEV".into()); }
    if let Some(old) = load(dir, "dev-ui.json", owner) {
        save(dir, "dev-ui.backup.json", owner, &old)?;
    }
    save(dir, "dev-ui.json", owner, value)
}

pub(crate) fn restore(dir: &Path, owner: &str) -> Result<Value, String> {
    let _guard = IO.lock().map_err(|e| e.to_string())?;
    for (name, status) in [("dev-ui.json","restored"),("dev-ui.backup.json","backup")] {
        if let Some(mut item) = load(dir, name, owner) {
            if item["ui"]["schema"] == 1 {
                item["status"] = json!(status);
                return Ok(item);
            }
        }
    }
    let status = if dir.join("dev-ui.json").exists() { "invalid" } else { "empty" };
    Ok(json!({"status":status}))
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all="camelCase")]
pub(crate) struct Update {
    sha: String,
    timestamp: u64,
    stages: Vec<crate::dev_performance::StageMetric>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    cargo: Option<CargoCounts>,
}

#[derive(Serialize,Deserialize,Clone,Debug,Default)]
#[serde(rename_all="camelCase")]
pub(crate) struct CargoCounts {
    #[serde(default)]
    queue_polls: u32,
    #[serde(default)]
    queued_revisions: u32,
    #[serde(default)]
    coalesced_revisions: u32,
    compiled: u32,
    warning_lines: u32,
    error_lines: u32,
}
impl CargoCounts {
    pub(crate) fn set_queue(&mut self, polls:u32, accepted:u32) {
        self.queue_polls=polls;
        self.queued_revisions=accepted;
        self.coalesced_revisions=accepted.saturating_sub(1);
    }

    pub(crate) fn observe(&mut self, line:&str) {
        if line.starts_with("Compiling ") { self.compiled+=1; }
        if line.starts_with("warning:") || line.starts_with("warning[") { self.warning_lines+=1; }
        if line.starts_with("error:") || line.starts_with("error[") { self.error_lines+=1; }
    }
}

// Граница экспорта. Никаких сообщений компилятора, путей, введённых данных или имён веток.
fn allowed(m: &crate::dev_performance::StageMetric) -> bool {
    matches!(m.stage.as_str(), "git.revision"|"git.poll"|"git.queue"|"inputs.identity"|"frontend.verify"|
        "cache.lookup"|"cache.existing"|"cargo.build"|"cargo.warm"|"cargo.cold"|
        "candidate.publish"|"revision.total"|"restart.gate"|"ui.restore"|"ui.css"|"ui.bundle"|"ui.backup"|"ui.empty"|"ui.invalid")
        && matches!(m.status.as_str(),"ok"|"error"|"superseded"|"deferred")
}
fn valid(sha: &str) -> bool {
    sha.len()==40 && sha.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn history(dir: &Path) -> Vec<Update> {
    let mut rows: Vec<Update> = load(dir,"dev-performance.json","metrics")
        .and_then(|v|serde_json::from_value(v).ok()).unwrap_or_default();
    rows.retain(|row|valid(&row.sha) && row.stages.iter().all(|s|s.sha==row.sha && allowed(s)));
    rows.truncate(100);
    rows
}
pub(crate) fn read(dir: &Path) -> Result<Vec<Update>,String> {
    let _guard = IO.lock().map_err(|e|e.to_string())?;
    Ok(history(dir))
}

pub(crate) fn append(dir: &Path, timestamp:u64, metric:crate::dev_performance::StageMetric) -> Result<(),String> {
    append_sample(dir,timestamp,metric,None)
}

pub(crate) fn append_sample(dir:&Path,timestamp:u64,metric:crate::dev_performance::StageMetric,counts:Option<CargoCounts>)->Result<(),String>{
    if !valid(&metric.sha) || !allowed(&metric) { return Err("Некорректная метрика DEV".into()); }
    let _guard = IO.lock().map_err(|e|e.to_string())?;
    let mut rows = history(dir);
    let pos = rows.iter().position(|row|row.sha==metric.sha);
    let index = match pos {
        Some(i) => i,
        None => {
            rows.insert(0, Update {sha:metric.sha.clone(),timestamp,stages:vec![],cargo:None});
            0
        }
    };
    if counts.is_some(){rows[index].cargo=counts;}
    let stages = &mut rows[index].stages;
    // Повторный запуск того же EXE не заменяет фактическое время исходной сборки.
    if stages.iter().any(|m|m.stage=="revision.total") &&
        matches!(metric.stage.as_str(),"revision.total"|"frontend.verify"|"inputs.identity"|"git.revision") &&
        metric.status=="ok" { return Ok(()); }
    stages.retain(|m| m.stage!=metric.stage);
    stages.push(metric);
    rows.truncate(100);
    save(dir,"dev-performance.json","metrics",&json!(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp() -> PathBuf {
        let root=std::env::temp_dir().join(format!("dbm-archive-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        directory(&root).unwrap()
    }
    #[test]
    fn restart_from_another_process() {
        if let Some(dir)=std::env::var_os("DBM_TEST_ARCHIVE_READER") {
            let item=restore(Path::new(&dir),"test").unwrap();
            assert_eq!(item["ui"]["selectedProfile"],"fixture");
            assert_eq!(item["geometry"]["x"],-940);
            assert_eq!(read(Path::new(&dir)).unwrap()[0].stages[0].duration_ms,1234);
            return;
        }
        let d=temp();
        checkpoint(&d,"test",&json!({"ui":{"schema":1,"selectedProfile":"fixture"},"geometry":{"x":-940}})).unwrap();
        append(&d,10,crate::dev_performance::StageMetric{stage:"cargo.warm".into(),status:"ok".into(),sha:"a".repeat(40),duration_ms:1234,cache_hit:None,network_ms:None,local_ms:None}).unwrap();
        let status=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","dev_archive::tests::restart_from_another_process"])
            .env("DBM_TEST_ARCHIVE_READER",&d).status().unwrap();
        assert!(status.success());
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }
    #[test]
    fn backup_and_session_boundary() {
        let d=temp();
        let a=json!({"ui":{"schema":1,"draft":"private"}});
        checkpoint(&d,"a",&a).unwrap();
        assert_eq!(restore(&d,"a").unwrap()["ui"],a["ui"]);
        assert!(restore(&d,"b").unwrap()["ui"].is_null());
        checkpoint(&d,"a",&json!({"ui":{"schema":1}})).unwrap();
        std::fs::write(d.join("dev-ui.json"),"invalid").unwrap();
        assert_eq!(restore(&d,"a").unwrap()["status"],"backup");
        assert_eq!(restore(&d,"a").unwrap()["ui"],a["ui"]);
        assert!(read(&d).unwrap().is_empty());
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }
    #[test]
    fn only_diagnostic_counts_survive() {
        let mut counts=CargoCounts::default();
        for line in ["Compiling private-package","warning: my-secret","error[E0401]: private-path"] {counts.observe(line);}
        counts.set_queue(5,2);
        assert_eq!(json!(counts),json!({"compiled":1,"warningLines":1,"errorLines":1,
            "queuePolls":5,"queuedRevisions":2,"coalescedRevisions":1}));
    }
    #[test]
    fn old_counts_and_single_offer_have_no_replacements() {
        let mut counts: CargoCounts=serde_json::from_value(json!({"compiled":1,"warningLines":0,"errorLines":0})).unwrap();
        assert_eq!(counts.queue_polls,0);
        counts.set_queue(3,1);
        assert_eq!(counts.coalesced_revisions,0);
        counts.set_queue(3,0);
        assert_eq!(counts.coalesced_revisions,0);
    }
    #[test]
    fn git_poll_breakdown_preserves_original_revision() {
        let d=temp();
        let sha="a".repeat(40);
        let metric=|stage:&str,duration_ms:u64,network_ms:u64,local_ms:u64|crate::dev_performance::StageMetric{
            stage:stage.into(),status:"ok".into(),sha:sha.clone(),duration_ms,cache_hit:None,
            network_ms:Some(network_ms),local_ms:Some(local_ms),
        };
        append(&d,1,metric("git.revision",100,70,30)).unwrap();
        append(&d,2,metric("revision.total",120,70,50)).unwrap();
        append(&d,3,metric("git.poll",20,15,5)).unwrap();
        append(&d,4,metric("git.poll",25,20,5)).unwrap();
        let rows=read(&d).unwrap();
        let stages=&rows[0].stages;
        assert_eq!(stages.iter().find(|m|m.stage=="git.revision").unwrap().duration_ms,100);
        let poll=stages.iter().find(|m|m.stage=="git.poll").unwrap();
        assert_eq!(poll.duration_ms,25);
        assert_eq!(poll.network_ms,Some(20));
        assert_eq!(poll.local_ms,Some(5));
        assert_eq!(stages.iter().filter(|m|m.stage=="git.poll").count(),1);
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }
    #[test]
    fn bounded_and_filtered() {
        let d=temp();
        let mut m=crate::dev_performance::StageMetric{stage:"cargo.warm".into(),status:"ok".into(),sha:String::new(),duration_ms:25,cache_hit:None,network_ms:None,local_ms:None};
        for n in 0..102 {
            m.sha=format!("{n:040x}");
            append(&d,n,m.clone()).unwrap();
        }
        m.stage="restart.gate".into();
        append(&d,103,m.clone()).unwrap();
        m.status="token=secret".into();
        assert!(append(&d,104,m).is_err());
        let rows=read(&d).unwrap();
        assert_eq!(rows.len(),100);
        assert_eq!(rows[0].stages.len(),2);
        assert_eq!(rows[99].timestamp,2);
        assert!(!json!(rows).to_string().contains("secret"));
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }
}
