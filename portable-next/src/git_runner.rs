use super::*;
// Read-only Git checks and fetches must not block a build behind a hidden credential prompt.
pub(super) const GIT_FETCH_TIMEOUT:Duration=Duration::from_secs(90);
#[cfg(test)]
thread_local! {
    static GIT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
fn count_git_call() {
    GIT_CALLS.with(|calls| calls.set(calls.get() + 1));
}
#[cfg(test)]
pub(super) fn reset_git_call_count() {
    GIT_CALLS.with(|calls| calls.set(0));
}
#[cfg(test)]
pub(super) fn git_call_count() -> usize {
    GIT_CALLS.with(|calls| calls.get())
}
pub(super) fn bounded_git_command(cmd:&mut Command,operation:&str,timeout:Duration,cancel:impl Fn()->bool,progress:impl Fn(u64))->Result<String,String>{
    #[cfg(test)]
    count_git_call();
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut child,job)=process_tree::Job::spawn(cmd).map_err(|e|format!("Git {operation}: {e}"))?;
    let mut stdout=child.stdout.take().ok_or("Git stdout unavailable")?;
    let mut stderr=child.stderr.take().ok_or("Git stderr unavailable")?;
    // Drain both streams concurrently, including large NUL-delimited status lists.
    let out=std::thread::spawn(move||{let mut b=Vec::new();stdout.read_to_end(&mut b).map(|_|b)});
    let err=std::thread::spawn(move||{let mut b=Vec::new();stderr.read_to_end(&mut b).map(|_|b)});
    let started=std::time::Instant::now();
    let mut next_heartbeat=12;
    let result=loop{
        if cancel(){break Err(format!("Git {operation}: остановлено пользователем"))}
        match child.try_wait(){
            Ok(Some(status))=>break Ok(status),
            Err(e)=>break Err(format!("Git {operation}: {e}")),
            Ok(None)=>{}
        }
        let elapsed=started.elapsed();
        if elapsed>=timeout{break Err(format!("Git {operation}: превышено {} с. Проверьте сеть, доступ к репозиторию или состояние рабочей копии.",timeout.as_secs()))}
        if elapsed.as_secs()>=next_heartbeat{progress(elapsed.as_secs());next_heartbeat+=12;}
        wait_process_slice(&child,10);
    };
    // Closing a kill-on-close Job terminates remaining owned helpers as well.
    // Avoid leaving a credential helper or child holding a pipe open on timeout.
    drop(job);
    let _=child.wait();
    let stdout=out.join().map_err(|_|"Git stdout reader panicked")?.map_err(|e|e.to_string())?;
    let stderr=err.join().map_err(|_|"Git stderr reader panicked")?.map_err(|e|e.to_string())?;
    let status=result?;
    if !status.success(){return Err(format!("Git {operation}: {}",String::from_utf8_lossy(&stderr).trim()))}
    decode_git(operation, &stdout)
}
pub(super) fn network_git(path:&Path,args:&[&str],cancel:impl Fn()->bool,progress:impl Fn(u64))->Result<String,String>{
    let mut cmd=Command::new("git");
    cmd.current_dir(external_path(path)).env("GIT_TERMINAL_PROMPT","0").env("GCM_INTERACTIVE","never")
        .args(["-c","maintenance.auto=false","-c","gc.auto=0"]).args(args);
    bounded_git_command(&mut cmd,args.first().copied().unwrap_or("network"),GIT_FETCH_TIMEOUT,cancel,progress)
}
pub(super) fn git(path:&Path,args:&[&str])->Result<String,String> {
    use std::os::windows::process::CommandExt;
    let operation=args.first().copied().unwrap_or("command");
    if operation=="fetch"{return network_git(path,args,||false,|_|{})}
    let mut cmd=Command::new("git");
    cmd.current_dir(external_path(path)).args(args);
    if matches!(operation,"show"|"rev-parse"|"remote"|"status"|"ls-tree"|"ls-files"|"for-each-ref"|"cat-file"|"diff")||(operation=="worktree"&&args.get(1)==Some(&"list")){
        cmd.env("GIT_OPTIONAL_LOCKS","0");
        return bounded_git_command(&mut cmd,operation,Duration::from_secs(60),||false,|_|{});
    }
    // Do not forcibly interrupt working-tree mutations halfway through a transaction.
    #[cfg(test)]
    count_git_call();
    let out=cmd.creation_flags(0x08000000).output().map_err(|e|e.to_string())?;
    if !out.status.success(){return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())}
    decode_git(operation, &out.stdout)
}
#[test]
pub(super) fn git_preflight_reports_timeout_and_cancellation(){
    let mut cmd=Command::new("cmd.exe");
    cmd.args(["/d","/c","ping -n 60 127.0.0.1 >nul"]);
    let start=std::time::Instant::now();
    let err=bounded_git_command(&mut cmd,"fixture",Duration::from_millis(250),||false,|_|{}).unwrap_err();
    assert!(err.contains("превышено"),"{err}");
    assert!(start.elapsed()<Duration::from_secs(10));
    let mut cmd=Command::new("cmd.exe");
    cmd.args(["/d","/c","ping -n 60 127.0.0.1 >nul"]);
    let err=bounded_git_command(&mut cmd,"fixture",Duration::from_secs(60),||true,|_|{}).unwrap_err();
    assert!(err.contains("остановлено"),"{err}");
}
#[test]
pub(super) fn git_preflight_captures_output_and_failure(){
    let mut cmd=Command::new("cmd.exe");
    cmd.args(["/d","/c","echo verified"]);
    assert_eq!(bounded_git_command(&mut cmd,"fixture",Duration::from_secs(10),||false,|_|{}).unwrap(),"verified");
    let mut cmd=Command::new("cmd.exe");
    cmd.args(["/d","/c","echo fixture-error 1>&2 & exit /b 7"]);
    assert!(bounded_git_command(&mut cmd,"fixture",Duration::from_secs(10),||false,|_|{}).unwrap_err().contains("fixture-error"));
}

fn decode_git(operation: &str, data: &[u8]) -> Result<String, String> {
    if matches!(operation, "status" | "diff" | "ls-files") {
        return String::from_utf8(data.to_vec()).map_err(|_| "Git вернул путь вне UTF-8".into());
    }
    Ok(String::from_utf8_lossy(data).trim().to_owned())
}

#[test]
fn machine_records_keep_columns_and_nul() {
    assert_eq!(decode_git("status", b" M a\n").unwrap(), " M a\n");
    assert_eq!(decode_git("ls-files", b" .dbm-vk/user.txt\0").unwrap(), " .dbm-vk/user.txt\0");
    assert!(decode_git("diff", b"\xff\0").is_err());
    assert_eq!(decode_git("rev-parse", b"main\r\n").unwrap(), "main");
}
