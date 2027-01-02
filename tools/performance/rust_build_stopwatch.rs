use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, exit};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn write_record(kind: &str, wrapper_pid: Option<u32>, child_pid: Option<u32>, started: u64, duration_ms: u128, exit_code: i32) {
    let Ok(directory) = env::var("DBM_BENCH_LOG_DIR") else { return };
    let pid = std::process::id();
    let path = PathBuf::from(directory).join(format!("{kind}-{pid}-{started}.json"));
    let wrapper = wrapper_pid.map(|value| value.to_string()).unwrap_or_else(|| "null".into());
    let child = child_pid.map(|value| value.to_string()).unwrap_or_else(|| "null".into());
    let body = format!(
        "{{\"kind\":\"{kind}\",\"pid\":{pid},\"wrapperPid\":{wrapper},\"childPid\":{child},\"startedUnixMs\":{started},\"durationMs\":{duration_ms},\"exitCode\":{exit_code}}}\n"
    );
    if let Err(error) = fs::write(path, body) {
        eprintln!("dbm build stopwatch: {error}");
    }
}

fn main() {
    let linker_mode = env::var_os("DBM_BENCH_RUSTC_WRAPPER_PID").is_some();
    let wrapper_pid = env::var("DBM_BENCH_RUSTC_WRAPPER_PID").ok().and_then(|value| value.parse().ok());
    let started = unix_ms();
    let (program, args, kind): (OsString, Vec<OsString>, &str) = if linker_mode {
        let program = env::var_os("DBM_BENCH_LINKER").expect("DBM_BENCH_LINKER is required");
        (program, env::args_os().skip(1).collect(), "link")
    } else {
        let mut args = env::args_os();
        args.next();
        let program = args.next().expect("rustc executable is required");
        (program, args.collect(), "rustc")
    };
    let mut command = Command::new(program);
    command.args(args);
    if linker_mode {
        command.env_remove("DBM_BENCH_RUSTC_WRAPPER_PID");
    } else {
        command.env("DBM_BENCH_RUSTC_WRAPPER_PID", std::process::id().to_string());
    }
    let instant = Instant::now();
    match command.spawn() {
        Ok(mut child) => {
            let child_pid = child.id();
            match child.wait() {
                Ok(status) => {
                    let code = status.code().unwrap_or(1);
                    write_record(kind, wrapper_pid, Some(child_pid), started, instant.elapsed().as_millis(), code);
                    exit(code);
                }
                Err(error) => {
                    eprintln!("dbm build stopwatch: {error}");
                    write_record(kind, wrapper_pid, Some(child_pid), started, instant.elapsed().as_millis(), 127);
                    exit(127);
                }
            }
        }
        Err(error) => {
            eprintln!("dbm build stopwatch: {error}");
            write_record(kind, wrapper_pid, None, started, instant.elapsed().as_millis(), 127);
            exit(127);
        }
    }
}
