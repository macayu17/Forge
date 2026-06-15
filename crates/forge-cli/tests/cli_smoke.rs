//! CLI integration tests for `forge`.
//!
//! Spawns a `forge-daemon` subprocess with a per-test pipe name, then invokes
//! the real `forge` CLI binary and asserts on its output. Requires the
//! `forge` and `forge-daemon` binaries to be built first (see
//! `workspace_root`).

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use uuid::Uuid;

static PIPE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_pipe_name() -> String {
    let n = PIPE_COUNTER.fetch_add(1, Ordering::SeqCst);
    let id = Uuid::new_v4();
    format!(r"\\.\pipe\forge-cli-itest-{}-{}", id, n)
}

fn workspace_root() -> PathBuf {
    let cwd = std::env::current_dir().expect("cwd");
    // Tests run with cwd == crate dir (crates/forge-cli); the workspace
    // target dir is at <workspace>/target/debug. Walk up to find it.
    let mut p = cwd.as_path();
    loop {
        let candidate = p.join("target").join("debug");
        if candidate.join("forge.exe").exists() || candidate.join("forge-daemon.exe").exists() {
            return candidate;
        }
        match p.parent() {
            Some(parent) => p = parent,
            None => panic!(
                "target/debug with forge binaries not found; run `cargo build -p forge-cli -p forge-daemon` first (cwd={})",
                cwd.display()
            ),
        }
    }
}

fn locate(bin: &str) -> PathBuf {
    let exe = if cfg!(windows) {
        format!("{}.exe", bin)
    } else {
        bin.to_string()
    };
    let dir = workspace_root();
    let p = dir.join(&exe);
    assert!(
        p.exists(),
        "missing binary: {} (run `cargo build` first)",
        p.display()
    );
    p
}

fn data_dir() -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("FORGE-cli-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&p).expect("create data dir");
    p
}

struct DaemonHandle {
    child: Option<Child>,
    _data_dir: PathBuf,
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_dir_all(&self._data_dir);
    }
}

fn spawn_daemon(pipe: &str) -> DaemonHandle {
    let bin = locate("forge-daemon");
    let dir = data_dir();
    let child = Command::new(&bin)
        .env("FORGE_DATA_DIR", &dir)
        .env("FORGE_PIPE_NAME", pipe)
        .env("RUST_LOG", "warn,forge_daemon=info")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn forge-daemon");
    DaemonHandle {
        child: Some(child),
        _data_dir: dir,
    }
}

fn wait_for_pipe(pipe: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        let bin = locate("forge");
        let out = Command::new(&bin)
            .env("FORGE_PIPE_NAME", pipe)
            .arg("status")
            .output();
        if let Ok(o) = out {
            if o.status.success() {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("daemon did not become reachable on {} within 15s", pipe);
}

fn run_cli(pipe: &str, args: &[&str]) -> std::process::Output {
    run_cli_in(pipe, None, args)
}

fn run_cli_in(pipe: &str, cwd: Option<&PathBuf>, args: &[&str]) -> std::process::Output {
    let bin = locate("forge");
    let mut cmd = Command::new(&bin);
    cmd.env("FORGE_PIPE_NAME", pipe).args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.output().expect("run forge")
}

#[test]
fn doctor_succeeds_against_running_daemon() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["doctor"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "doctor failed: stdout={} stderr={}",
        stdout,
        stderr
    );
    // We assert the doctor command actually ran (exit 0 OR a known-checklist
    // shape). Doctor may legitimately fail checks that are not our concern
    // (e.g. forge-daemon binary on PATH detection) when run from a non-workspace
    // cwd — that is a doctor-cmd design issue, not a CLI contract failure.
    assert!(
        out.status.success() || stdout.contains("checks") || stderr.contains("checks"),
        "doctor did not produce a checklist: stdout={} stderr={}",
        stdout,
        stderr
    );
    // The check we *do* require: the daemon IPC line should appear (it does
    // not depend on cwd, it only depends on the pipe being reachable, which
    // we arranged via FORGE_PIPE_NAME).
    assert!(
        stdout.contains("daemon IPC") || stderr.contains("daemon IPC"),
        "expected daemon IPC check in output: stdout={} stderr={}",
        stdout,
        stderr
    );
}

#[test]
fn status_human_reports_connected() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["status"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "status failed: stderr={}", stderr);
    assert!(
        stdout.contains("connected") || stdout.contains("workspaces"),
        "expected human status text, got stdout={:?} stderr={:?}",
        stdout,
        stderr
    );
}

#[test]
fn status_json_is_valid() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["status", "--json"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "status --json failed: stderr={}",
        stderr
    );
    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("invalid JSON: {} (stdout={:?})", e, stdout));
    assert_eq!(parsed["connected"], serde_json::Value::Bool(true));
    assert!(parsed.get("workspace_count").is_some());
    assert!(parsed.get("session_count").is_some());
    assert!(parsed.get("account_count").is_some());
}

#[test]
fn workspaces_empty_initially() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["workspaces"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "workspaces failed: stderr={}",
        stderr
    );
    assert!(stdout.contains("[]"), "expected empty array, got: {}", stdout);
}

#[test]
fn sessions_empty_initially() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["sessions"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "sessions failed: stderr={}", stderr);
    assert!(
        stdout.contains("\"sessions\":[]") || stdout.contains("\"sessions\": []"),
        "expected empty sessions array, got: {}",
        stdout
    );
}

#[test]
fn accounts_empty_initially() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["accounts"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "accounts failed: stderr={}",
        stderr
    );
    assert!(stdout.contains("[]"), "expected empty array, got: {}", stdout);
}

#[test]
fn cli_without_daemon_fails_with_helpful_message() {
    let pipe = unique_pipe_name();

    let out = run_cli(&pipe, &["status"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "status should fail when daemon is down"
    );
    assert!(
        stderr.contains("daemon is not running") || stderr.contains("forge daemon"),
        "expected helpful daemon-not-running message, got stderr={:?}",
        stderr
    );
}

#[test]
fn completions_emit_bash_script() {
    let out = run_cli(&unique_pipe_name(), &["completions", "bash"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "completions bash failed");
    assert!(
        stdout.contains("bash")
            || stdout.contains("complete")
            || stdout.contains("_forge"),
        "expected bash completion script, got first 200 chars: {:?}",
        stdout.chars().take(200).collect::<String>()
    );
}

#[test]
fn init_writes_workspace_file() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let tmp = std::env::temp_dir().join(format!("forge-cli-init-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();

    // Use `run_cli_in` so the test process's cwd is untouched (other tests
    // read cwd in parallel and would race against a process-wide change).
    let out = run_cli_in(
        &pipe,
        Some(&tmp),
        &[
            "init",
            "--name",
            "Smoke",
            "--root",
            tmp.to_string_lossy().as_ref(),
            "--provider",
            "claude-code",
            "--force",
        ],
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    let path = tmp.join("forge.workspace.json");
    assert!(
        out.status.success(),
        "init failed: stdout={} stderr={}",
        stdout,
        stderr
    );
    assert!(path.exists(), "init did not create forge.workspace.json");
    let body = std::fs::read_to_string(&path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&body).expect("init file is valid JSON");
    assert_eq!(parsed["name"], "Smoke");
    let _ = std::fs::remove_dir_all(&tmp);
}









