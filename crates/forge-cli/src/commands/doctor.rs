//! `forge doctor` — run diagnostic checks against the local machine + daemon.

use crate::output::Renderer;
use anyhow::Result;
use std::process::Command;

#[derive(Debug)]
pub struct Check {
    pub name: String,
    pub status: CheckStatus,
    pub message: String,
}

#[derive(Debug)]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

pub async fn run(renderer: &Renderer) -> Result<()> {
    let mut checks: Vec<Check> = Vec::new();

    // 1. forge-daemon binary reachable
    checks.push(check_daemon_binary());

    // 2. claude / codex CLIs on PATH (warn if missing)
    checks.push(check_provider_binary("claude", "Claude Code"));
    checks.push(check_provider_binary("codex", "Codex CLI"));

    // 3. SQLite dir writable
    checks.push(check_data_dir());

    // 4. Daemon IPC (best-effort, not fatal here)
    checks.push(check_daemon_ipc().await);

    // Render
    let mut failed = 0;
    for c in &checks {
        let tag = match c.status {
            CheckStatus::Ok => "OK  ",
            CheckStatus::Warn => "WARN",
            CheckStatus::Fail => "FAIL",
        };
        renderer.write_human(format!("[{}] {:<24} {}", tag, c.name, c.message))?;
        if matches!(c.status, CheckStatus::Fail) {
            failed += 1;
        }
    }
    renderer.write_human("")?;
    renderer.write(&serde_json::json!({
        "checks": checks.iter().map(|c| serde_json::json!({
            "name": c.name,
            "status": match c.status { CheckStatus::Ok => "ok", CheckStatus::Warn => "warn", CheckStatus::Fail => "fail" },
            "message": c.message,
        })).collect::<Vec<_>>(),
    }))?;
    if failed > 0 {
        Err(anyhow::anyhow!("{} check(s) failed", failed))
    } else {
        Ok(())
    }
}

fn check_daemon_binary() -> Check {
    let name = "forge-daemon binary";
    let path = if cfg!(windows) {
        "forge-daemon.exe"
    } else {
        "forge-daemon"
    };
    let candidates = [
        std::env::current_dir()
            .ok()
            .map(|p| p.join("target").join("debug").join(path)),
        std::env::current_dir()
            .ok()
            .and_then(|p| p.parent().and_then(|q| q.parent().map(|r| r.to_path_buf())))
            .map(|p| p.join("target").join("debug").join(path)),
    ];
    for c in candidates.into_iter().flatten() {
        if c.exists() {
            return Check {
                name: name.to_string(),
                status: CheckStatus::Ok,
                message: format!("found at {}", c.display()),
            };
        }
    }
    Check {
        name: name.to_string(),
        status: CheckStatus::Fail,
        message: "forge-daemon not built; run `cargo build -p forge-daemon`".to_string(),
    }
}

fn check_provider_binary(bin: &str, label: &str) -> Check {
    let where_cmd = if cfg!(windows) { "where" } else { "which" };
    let out = Command::new(where_cmd).arg(bin).output();
    match out {
        Ok(o) if o.status.success() => {
            let path = String::from_utf8_lossy(&o.stdout);
            Check {
                name: format!("{} on PATH", label),
                status: CheckStatus::Ok,
                message: path.lines().next().unwrap_or("").to_string(),
            }
        }
        _ => Check {
            name: format!("{} on PATH", label),
            status: CheckStatus::Warn,
            message: format!("`{}` not found on PATH", bin),
        },
    }
}

fn check_data_dir() -> Check {
    let dir = crate::commands::data_dir();
    match std::fs::create_dir_all(&dir) {
        Ok(_) => Check {
            name: "data dir writable".to_string(),
            status: CheckStatus::Ok,
            message: dir.display().to_string(),
        },
        Err(e) => Check {
            name: "data dir writable".to_string(),
            status: CheckStatus::Fail,
            message: format!("{}: {}", dir.display(), e),
        },
    }
}

async fn check_daemon_ipc() -> Check {
    use forge_shared::ipc::transport::resolve_pipe_name;
    let addr = resolve_pipe_name();
    let res = daemon_ipc_probe(&addr).await;
    match res {
        Ok(_) => Check {
            name: "daemon IPC".to_string(),
            status: CheckStatus::Ok,
            message: format!("address {} reachable", addr),
        },
        Err(_) => Check {
            name: "daemon IPC".to_string(),
            status: CheckStatus::Warn,
            message: format!(
                "address {} not reachable; start the daemon with `forge daemon start`",
                addr
            ),
        },
    }
}

/// Cross-platform probe for whether the daemon IPC address is reachable.
/// Returns `Ok(())` if a connection attempt succeeds, `Err(())` otherwise.
/// Used by `check_daemon_ipc` so the doctor command works on Windows
/// (named pipe), macOS, and Linux (Unix domain socket).
async fn daemon_ipc_probe(addr: &str) -> Result<(), ()> {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        ClientOptions::new().open(addr).map(|_| ()).map_err(|_| ())
    }
    #[cfg(unix)]
    {
        use tokio::net::UnixStream;
        UnixStream::connect(addr).await.map(|_| ()).map_err(|_| ())
    }
}
