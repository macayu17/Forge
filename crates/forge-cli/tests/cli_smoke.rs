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
    if cfg!(windows) {
        format!(r"\\.\pipe\forge-cli-itest-{}-{}", id, n)
    } else {
        let path = std::env::temp_dir().join(format!("forge-cli-itest-{}-{}.sock", id, n));
        path.to_string_lossy().into_owned()
    }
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
        if let Ok(o) = out
            && o.status.success()
        {
            return;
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

    let out = run_cli(&pipe, &["--json", "workspace", "list"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "workspaces failed: stderr={}", stderr);
    assert!(
        stdout.contains("[]"),
        "expected empty array, got: {}",
        stdout
    );
}

#[test]
fn sessions_empty_initially() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["--json", "sessions"]);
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

    let out = run_cli(&pipe, &["--json", "accounts"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "accounts failed: stderr={}", stderr);
    assert!(
        stdout.contains("[]"),
        "expected empty array, got: {}",
        stdout
    );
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
        stdout.contains("bash") || stdout.contains("complete") || stdout.contains("_forge"),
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

#[test]
fn snapshot_create_list_get_delete_round_trip_via_cli() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    // Seed a workspace on the daemon so we have something to snapshot.
    let create = run_cli(
        &pipe,
        &[
            "--json",
            "workspace",
            "create",
            "CLI-Snap-WS",
            "--root",
            "F:/dev/CLI-Snap-WS",
            "--provider",
            "claude-code",
        ],
    );
    let stdout = String::from_utf8_lossy(&create.stdout).to_string();
    let stderr = String::from_utf8_lossy(&create.stderr).to_string();
    assert!(
        create.status.success(),
        "workspace create failed: stdout={} stderr={}",
        stdout,
        stderr
    );
    // Extract the workspace id from the JSON output.
    let ws_json: serde_json::Value =
        serde_json::from_str(&stdout).expect("workspace create should emit valid JSON");
    let ws_id = ws_json["id"]
        .as_str()
        .expect("workspace create JSON should include id")
        .to_string();

    // Initially: no snapshots.
    let list = run_cli(&pipe, &["--json", "snapshot", "list", &ws_id]);
    let list_out = String::from_utf8_lossy(&list.stdout).to_string();
    let list_err = String::from_utf8_lossy(&list.stderr).to_string();
    assert!(list.status.success(), "snapshot list failed: {}", list_err);
    assert!(
        list_out.contains("\"snapshots\":[]") || list_out.contains("\"snapshots\": []"),
        "expected empty snapshots array, got: {}",
        list_out
    );

    // Create three snapshots with distinct names.
    let mut ids: Vec<String> = Vec::new();
    for name in ["alpha", "beta", "gamma"] {
        let out = run_cli(
            &pipe,
            &[
                "--json",
                "snapshot",
                "create",
                &ws_id,
                name,
                "--notes",
                &format!("notes for {}", name),
            ],
        );
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(
            out.status.success(),
            "snapshot create({}) failed: stdout={} stderr={}",
            name,
            stdout,
            stderr
        );
        let snap: serde_json::Value =
            serde_json::from_str(&stdout).expect("snapshot create should emit JSON");
        let id = snap["id"]
            .as_str()
            .expect("snapshot create JSON should include id")
            .to_string();
        assert_eq!(snap["name"], name);
        assert_eq!(snap["workspace_id"], ws_id.as_str());
        assert_eq!(snap["notes"], format!("notes for {}", name));
        ids.push(id);
    }
    assert_eq!(ids.len(), 3);

    // List should now return all three.
    let list = run_cli(&pipe, &["--json", "snapshot", "list", &ws_id]);
    let list_out = String::from_utf8_lossy(&list.stdout).to_string();
    let list_err = String::from_utf8_lossy(&list.stderr).to_string();
    assert!(list.status.success(), "snapshot list failed: {}", list_err);
    let listed: serde_json::Value =
        serde_json::from_str(&list_out).expect("snapshot list JSON should be valid");
    let arr = listed["snapshots"]
        .as_array()
        .expect("snapshots should be an array");
    assert_eq!(arr.len(), 3, "expected 3 snapshots, got: {}", list_out);
    for id in &ids {
        let present = arr.iter().any(|s| s["id"].as_str() == Some(id.as_str()));
        assert!(
            present,
            "snapshot id {} missing from list: {}",
            id, list_out
        );
    }

    // Get one snapshot by id.
    let one_id = ids[0].clone();
    let get = run_cli(&pipe, &["--json", "snapshot", "get", &one_id]);
    let get_out = String::from_utf8_lossy(&get.stdout).to_string();
    let get_err = String::from_utf8_lossy(&get.stderr).to_string();
    assert!(get.status.success(), "snapshot get failed: {}", get_err);
    let got: serde_json::Value =
        serde_json::from_str(&get_out).expect("snapshot get should emit JSON");
    assert_eq!(got["id"], one_id.as_str());
    assert_eq!(got["workspace_id"], ws_id.as_str());

    // Get a missing id should return Error (non-zero exit).
    let missing = Uuid::new_v4().to_string();
    let get_missing = run_cli(&pipe, &["--json", "snapshot", "get", &missing]);
    assert!(
        !get_missing.status.success(),
        "snapshot get on unknown id should fail, stdout={:?}",
        String::from_utf8_lossy(&get_missing.stdout)
    );

    // Delete one snapshot and confirm list shrinks.
    let del = run_cli(&pipe, &["--json", "snapshot", "delete", &one_id]);
    let del_out = String::from_utf8_lossy(&del.stdout).to_string();
    let del_err = String::from_utf8_lossy(&del.stderr).to_string();
    assert!(del.status.success(), "snapshot delete failed: {}", del_err);
    assert!(del_out.contains("deleted"));

    let list = run_cli(&pipe, &["--json", "snapshot", "list", &ws_id]);
    let list_out = String::from_utf8_lossy(&list.stdout).to_string();
    let listed: serde_json::Value =
        serde_json::from_str(&list_out).expect("snapshot list JSON should be valid");
    let arr = listed["snapshots"].as_array().unwrap();
    assert_eq!(arr.len(), 2, "after delete should be 2, got: {}", list_out);
    assert!(
        !arr.iter()
            .any(|s| s["id"].as_str() == Some(one_id.as_str())),
        "deleted snapshot must not appear"
    );
}

#[test]
fn snapshot_create_for_unknown_workspace_errors_via_cli() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let bogus = Uuid::new_v4().to_string();
    let out = run_cli(
        &pipe,
        &["snapshot", "create", &bogus, "orphan", "--notes", ""],
    );
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        !out.status.success(),
        "snapshot create for unknown workspace should fail, stdout={} stderr={}",
        stdout,
        stderr
    );
    assert!(
        stderr.contains("not found") || stdout.contains("not found"),
        "expected 'not found' error, got stdout={} stderr={}",
        stdout,
        stderr
    );
}

#[test]
fn flush_reports_zero_when_no_active_sessions() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    // No sessions are started, so the flush should report 0.
    let out = run_cli(&pipe, &["--json", "flush"]);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success(),
        "flush should succeed against a clean daemon: stdout={} stderr={}",
        stdout,
        stderr
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("flush --json should emit valid JSON");
    assert_eq!(parsed["flushed"], 0);
}

#[test]
fn health_reports_healthy_against_a_clean_daemon() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    // A freshly-started daemon should report Healthy, zero warnings,
    // zero errors, and a recent timestamp.
    let out = run_cli(&pipe, &["--json", "health"]);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success(),
        "health should succeed against a running daemon: stdout={} stderr={}",
        stdout,
        stderr
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("health --json should emit valid JSON");
    assert_eq!(parsed["status"], "healthy");
    assert_eq!(parsed["warnings"], 0);
    assert_eq!(parsed["errors"], 0);
    assert!(parsed["last_tick_at_ms"].as_i64().unwrap_or(0) > 0);
}

#[test]
fn health_human_output_mentions_status() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["health"]);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success(),
        "health should succeed: stdout={} stderr={}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("healthy") || stdout.contains("degraded") || stdout.contains("unhealthy"),
        "human output should include a status word, got: {}",
        stdout
    );
}

#[test]
fn resources_for_unknown_session_prints_human_message() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let session_id = Uuid::new_v4();
    let out = run_cli(&pipe, &["resources", &session_id.to_string()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "resources subcommand should succeed for unknown session, stderr: {}",
        stderr
    );
    assert!(
        stdout.contains("no resource samples"),
        "expected human hint about no samples, got stdout: {}",
        stdout
    );
}

#[test]
fn resources_json_output_is_valid_json() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let session_id = Uuid::new_v4();
    let out = run_cli(&pipe, &["resources", &session_id.to_string(), "--json"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "resources --json should succeed for unknown session, stderr: {}",
        stderr
    );
    // The CLI emits the value through Renderer::Json. The shape is
    // either a bare `[]` (when the human renderer is bypassed) or an
    // object containing a `ResourceSnapshots` key. Both round-trip
    // through serde_json.
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout should be valid JSON in --json mode");
    let arr = parsed
        .as_array()
        .or_else(|| parsed.get("ResourceSnapshots").and_then(|v| v.as_array()));
    assert!(
        arr.is_some(),
        "expected a JSON array or a ResourceSnapshots object, got: {}",
        stdout
    );
    assert!(
        arr.unwrap().is_empty(),
        "expected zero samples for unknown session, got: {}",
        stdout
    );
}

#[test]
fn daemon_ping_succeeds_against_running_daemon() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["daemon", "ping"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "daemon ping failed: stdout={} stderr={}",
        stdout,
        stderr
    );
    // Human mode prints the start time in ms. JSON mode prints
    // an object with `started_at_ms`.
    assert!(
        stdout.contains("started at") || stdout.contains("started_at_ms"),
        "expected ping result, got stdout={:?} stderr={:?}",
        stdout,
        stderr
    );
}

#[test]
fn daemon_ping_json_is_valid() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    let out = run_cli(&pipe, &["daemon", "ping", "--json"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "daemon ping --json failed: stderr={}",
        stderr
    );
    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("invalid JSON: {}: stdout={}", e, stdout));
    assert_eq!(parsed["alive"], serde_json::Value::Bool(true));
    assert!(
        parsed["started_at_ms"].as_u64().unwrap_or(0) > 0,
        "expected started_at_ms > 0, got: {}",
        stdout
    );
}

#[test]
fn daemon_stop_cleanly_shuts_down_via_ipc() {
    // The CLI is the real `forge` binary; `daemon stop` should
    // issue `IpcRequest::DaemonShutdown`, the daemon should
    // reply Success and exit, and a follow-up `daemon ping`
    // should fail because the daemon is gone.
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe);

    // Sanity: ping works before stop.
    let pre = run_cli(&pipe, &["daemon", "ping"]);
    assert!(
        pre.status.success(),
        "pre-stop ping should succeed: stderr={}",
        String::from_utf8_lossy(&pre.stderr)
    );

    // Stop.
    let stop = run_cli(&pipe, &["daemon", "stop"]);
    let stdout = String::from_utf8_lossy(&stop.stdout);
    let stderr = String::from_utf8_lossy(&stop.stderr);
    eprintln!(
        "daemon stop: stdout={:?} stderr={:?} status={:?}",
        stdout,
        stderr,
        stop.status.code()
    );
    assert!(
        stop.status.success(),
        "daemon stop should succeed: stdout={} stderr={}",
        stdout,
        stderr
    );
    // The clean path returns `via: ipc`; the forced fallback
    // returns `via: forced`. We want the clean path here.
    assert!(
        stdout.contains("ipc") || !stdout.contains("forced"),
        "expected clean IPC shutdown, got stdout={} stderr={}",
        stdout,
        stderr
    );

    // The daemon is gone; a follow-up `forge status` against
    // the same pipe should fail. (We use `status` because
    // it is a more universal \"is it up?\" check.)
    let mut found_failure = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let probe = run_cli(&pipe, &["status"]);
        if !probe.status.success() {
            found_failure = true;
            eprintln!(
                "daemon unreachable after status probe: stdout={:?} stderr={:?}",
                String::from_utf8_lossy(&probe.stdout),
                String::from_utf8_lossy(&probe.stderr)
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if !found_failure {
        // Diagnostic: re-probe to see the most recent status output.
        let probe = run_cli(&pipe, &["status"]);
        eprintln!(
            "status after 5s wait: status={:?} stdout={:?} stderr={:?}",
            probe.status.code(),
            String::from_utf8_lossy(&probe.stdout),
            String::from_utf8_lossy(&probe.stderr)
        );
    }
    assert!(
        found_failure,
        "expected the daemon to be unreachable within 5s after clean shutdown"
    );
}
