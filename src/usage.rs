use serde_json::{json, Value};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Period {
    pub remaining: Option<u8>,
    pub reset: Option<i64>,
}

#[derive(Clone, Default)]
pub struct Usage {
    pub five_hour: Period,
    pub weekly: Period,
    pub status: Option<&'static str>,
}

fn snapshot(result: &Value) -> Usage {
    let limits = result.pointer("/rateLimitsByLimitId/codex")
        .filter(|value| value.is_object())
        .or_else(|| result.get("rateLimits"))
        .unwrap_or(&Value::Null);
    let read = |minutes| {
        ["primary", "secondary"].into_iter().filter_map(|key| limits.get(key))
            .find(|window| window["windowDurationMins"].as_u64() == Some(minutes))
            .map(|window| Period {
                remaining: window["usedPercent"].as_f64()
                    .map(|used| (100.0 - used).clamp(0.0, 100.0).floor() as u8),
                reset: window["resetsAt"].as_i64().filter(|t| *t > 0),
            }).unwrap_or_default()
    };
    Usage { five_hour: read(300), weekly: read(10080), status: None }
}

fn codex_path() -> Option<PathBuf> {
    if let Some(path) = env::var_os("CODEX_EXE").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let package = match env::consts::ARCH {
        "x86_64" => ("codex-win32-x64", "x86_64-pc-windows-msvc"),
        "aarch64" => ("codex-win32-arm64", "aarch64-pc-windows-msvc"),
        _ => return None,
    };
    for folder in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        let executable = folder.join("codex.exe");
        if executable.is_file() {
            return Some(executable);
        }
        let npm = folder.join("node_modules/@openai/codex");
        let candidates = [
            npm.join("node_modules/@openai").join(package.0).join("vendor"),
            folder.join("node_modules/@openai").join(package.0).join("vendor"),
            npm.join("vendor"),
        ];
        for vendor in candidates {
            let executable = vendor.join(package.1).join("bin/codex.exe");
            if executable.is_file() {
                return Some(executable);
            }
        }
    }
    None
}

pub fn run(updates: Sender<Usage>) {
    loop {
        let failure = match codex_path() {
            Some(path) => poll(path, &updates).err(),
            None => Some("Codex CLI was not found. Check PATH or CODEX_EXE."),
        };
        let Some(status) = failure else { return };
        if updates.send(Usage { status: Some(status), ..Usage::default() }).is_err() {
            return;
        }
        thread::sleep(Duration::from_secs(30));
    }
}

fn poll(path: PathBuf, updates: &Sender<Usage>) -> Result<(), &'static str> {
    const SERVER_ERROR: &str = "Codex App Server did not respond.";
    let mut command = Command::new(path);
    command.args(["app-server", "--listen", "stdio://"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(0x08000000);
    if let Some(profile) = env::var_os("USERPROFILE").filter(|path| fs::metadata(path).is_ok()) {
        command.current_dir(profile);
    }
    let mut child = command.spawn().map_err(|_| SERVER_ERROR)?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (lines, messages) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str::<Value>(&line) {
                if lines.send(message).is_err() { break; }
            }
        }
    });
    let result = (|| {
        let mut send = |message: Value| writeln!(input, "{message}").map_err(|_| SERVER_ERROR);
        let response = |id| {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            loop {
                let message = messages.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .map_err(|_| SERVER_ERROR)?;
                if message["id"].as_u64() == Some(id) {
                    return message.get("result").cloned()
                        .ok_or("Usage is unavailable. Check your ChatGPT sign-in in Codex CLI.");
                }
            }
        };
        send(json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"codex_taskbar","version":env!("CARGO_PKG_VERSION")}}}))?;
        response(1)?;
        send(json!({"method":"initialized"}))?;
        for id in 2u64.. {
            send(json!({"id":id,"method":"account/rateLimits/read"}))?;
            if updates.send(snapshot(&response(id)?)).is_err() { return Ok(()); }
            thread::sleep(Duration::from_secs(60));
        }
        Ok(())
    })();
    let _ = child.kill();
    let _ = child.wait();
    drop(messages);
    let _ = reader.join();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_periods_by_duration_and_prefers_codex_limits() {
        let usage = snapshot(&json!({
            "rateLimits": {"primary":{"usedPercent":100,"windowDurationMins":300}},
            "rateLimitsByLimitId":{"codex":{
                "primary":{"usedPercent":58,"windowDurationMins":10080,"resetsAt":500},
                "secondary":{"usedPercent":32,"windowDurationMins":300}
            }}
        }));
        assert_eq!(usage.five_hour.remaining, Some(68));
        assert_eq!(usage.weekly.remaining, Some(42));
        assert_eq!(usage.weekly.reset, Some(500));
        assert_eq!(usage.five_hour.reset, None);
    }

    #[test]
    fn does_not_guess_missing_periods() {
        let usage = snapshot(&json!({"rateLimits":{"primary":{"usedPercent":24,"windowDurationMins":60}}}));
        assert_eq!(usage.five_hour.remaining, None);
        assert_eq!(usage.weekly.remaining, None);
    }
}
