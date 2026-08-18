//! Tests for the `SessionManager` create / list / get / rename / stop path.
//! These tests use an in-process fake credential store and a real on-disk
//! SQLite, so they exercise the full manager surface (including db writes)
//! without ever spawning a real PTY.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use chrono::Utc;
use forge_daemon::account::AccountManager;
use forge_daemon::account::credential_store::CredentialStore;
use forge_daemon::db::Database;
use forge_daemon::pty::PtyManager;
use forge_daemon::session::SessionManager;
use forge_daemon::workspace::WorkspaceManager;
use forge_shared::ipc::IpcEvent;
use forge_shared::types::provider::ProviderType;
use forge_shared::types::session::{CreateSessionPayload, SessionStatus};
use forge_shared::types::workspace::CreateWorkspacePayload;
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Default)]
struct FakeCredentialStore {
    inner: Mutex<HashMap<(String, String), String>>,
}

impl CredentialStore for FakeCredentialStore {
    fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
        self.inner
            .lock()
            .unwrap()
            .insert((s.to_string(), a.to_string()), v.to_string());
        Ok(())
    }
    fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .get(&(s.to_string(), a.to_string()))
            .cloned())
    }
    fn delete(&self, s: &str, a: &str) -> Result<()> {
        self.inner
            .lock()
            .unwrap()
            .remove(&(s.to_string(), a.to_string()));
        Ok(())
    }
}

async fn fresh() -> (
    SessionManager,
    WorkspaceManager,
    Database,
    PathBuf,
    broadcast::Sender<IpcEvent>,
) {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-smgr-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let (tx, _rx) = broadcast::channel(64);
    let pty_manager = Arc::new(PtyManager::new());

    struct SharedStore(Arc<FakeCredentialStore>);
    impl CredentialStore for SharedStore {
        fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
            self.0.set(s, a, v)
        }
        fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
            self.0.get(s, a)
        }
        fn delete(&self, s: &str, a: &str) -> Result<()> {
            self.0.delete(s, a)
        }
    }
    let fake = Arc::new(FakeCredentialStore::default());
    let account_manager = Arc::new(AccountManager::new(
        Arc::clone(&db),
        Box::new(SharedStore(Arc::clone(&fake))),
    ));

    let mgr = SessionManager::new(
        Arc::clone(&db),
        pty_manager,
        account_manager,
        tx.clone(),
        std::env::temp_dir().join(format!("forge-smoke-{}", Uuid::new_v4())),
    );
    let wsmgr = WorkspaceManager::new(Arc::clone(&db), tx.clone());
    let db2 = Database::new(&dir).await.unwrap();
    (mgr, wsmgr, db2, dir, tx)
}

fn ws_payload(name: &str) -> CreateWorkspacePayload {
    CreateWorkspacePayload {
        name: name.to_string(),
        root_directory: format!("F:/dev/{}", name),
        icon: None,
        color: None,
        tags: None,
        description: None,
        default_provider: Some(ProviderType::ClaudeCode),
        default_account_id: None,
    }
}

fn session_payload(workspace_id: Uuid, name: &str) -> CreateSessionPayload {
    CreateSessionPayload {
        workspace_id,
        name: name.to_string(),
        provider: ProviderType::ClaudeCode,
        account_id: None,
        command: None,
        args: Some(vec!["--flag".to_string()]),
        working_directory: None,
        git_worktree: None,
        pinned: Some(false),
    }
}

#[tokio::test]
async fn create_session_persists_and_returns_config() {
    let (sm, wsmgr, _db, dir, _tx) = fresh().await;
    let ws = wsmgr.create_workspace(ws_payload("alpha")).await.unwrap();
    let cfg = sm
        .create_session(session_payload(ws.id, "first"))
        .await
        .expect("create");
    assert_eq!(cfg.workspace_id, ws.id);
    assert_eq!(cfg.name, "first");
    assert_eq!(cfg.provider, ProviderType::ClaudeCode);
    // Default command comes from the provider (claude).
    assert_eq!(cfg.command, "claude");
    assert_eq!(cfg.args, vec!["--flag".to_string()]);
    assert!(!cfg.pinned);

    // It now exists in the db too.
    let from_db = _db.get_session(cfg.id).await.unwrap().expect("present");
    assert_eq!(from_db.id, cfg.id);
    assert_eq!(from_db.workspace_id, ws.id);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn create_session_unknown_workspace_errors() {
    let (sm, _wsmgr, _db, dir, _tx) = fresh().await;
    let res = sm
        .create_session(session_payload(Uuid::new_v4(), "ghost"))
        .await;
    assert!(res.is_err(), "expected error for unknown workspace");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn create_session_initial_state_is_stopped() {
    let (sm, wsmgr, _db, dir, _tx) = fresh().await;
    let ws = wsmgr.create_workspace(ws_payload("w")).await.unwrap();
    let cfg = sm
        .create_session(session_payload(ws.id, "s"))
        .await
        .unwrap();
    let st = sm.get_session_state(cfg.id).await.expect("state");
    assert_eq!(st.session_id, cfg.id);
    assert_eq!(st.status, SessionStatus::Stopped);
    assert!(st.pid.is_none());
    assert!(st.pty_id.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn list_sessions_filters_by_workspace() {
    let (sm, wsmgr, _db, dir, _tx) = fresh().await;
    let ws_a = wsmgr.create_workspace(ws_payload("a")).await.unwrap();
    let ws_b = wsmgr.create_workspace(ws_payload("b")).await.unwrap();
    sm.create_session(session_payload(ws_a.id, "a1"))
        .await
        .unwrap();
    sm.create_session(session_payload(ws_a.id, "a2"))
        .await
        .unwrap();
    sm.create_session(session_payload(ws_b.id, "b1"))
        .await
        .unwrap();

    let a = sm.list_sessions(ws_a.id).await;
    let b = sm.list_sessions(ws_b.id).await;
    let other = sm.list_sessions(Uuid::new_v4()).await;

    let a_names: std::collections::HashSet<_> = a.iter().map(|s| s.name.clone()).collect();
    let b_names: std::collections::HashSet<_> = b.iter().map(|s| s.name.clone()).collect();
    assert_eq!(a.len(), 2);
    assert_eq!(b.len(), 1);
    assert!(a_names.contains("a1"));
    assert!(a_names.contains("a2"));
    assert!(b_names.contains("b1"));
    assert!(other.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rename_session_updates_name_in_db_and_memory() {
    let (sm, wsmgr, db, dir, _tx) = fresh().await;
    let ws = wsmgr.create_workspace(ws_payload("w")).await.unwrap();
    let cfg = sm
        .create_session(session_payload(ws.id, "old"))
        .await
        .unwrap();
    sm.rename_session(cfg.id, "new".to_string())
        .await
        .expect("rename");
    let from_db = db.get_session(cfg.id).await.unwrap().expect("present");
    assert_eq!(from_db.name, "new");
    // In-memory state should also reflect the rename via the next state read.
    let in_list = sm.list_sessions(ws.id).await;
    assert!(in_list.iter().any(|s| s.name == "new" && s.id == cfg.id));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rename_unknown_session_is_a_no_op() {
    // Documented behavior: rename of an unknown session id is a silent
    // no-op. We do not surface an error because the rename RPC comes from
    // a UI that may have a stale id; an Ok(()) lets the client move on.
    let (sm, _wsmgr, _db, dir, _tx) = fresh().await;
    let res = sm.rename_session(Uuid::new_v4(), "x".to_string()).await;
    assert!(res.is_ok(), "rename of unknown id should be a silent no-op");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_session_removes_db_row_state_and_memory() {
    let (sm, wsmgr, db, dir, _tx) = fresh().await;
    let ws = wsmgr.create_workspace(ws_payload("w")).await.unwrap();
    let cfg = sm
        .create_session(session_payload(ws.id, "doomed"))
        .await
        .unwrap();

    sm.delete_session(cfg.id).await.expect("delete");

    assert!(db.get_session(cfg.id).await.unwrap().is_none());
    assert!(
        db.get_session_state(cfg.id).await.unwrap().is_none(),
        "session_states row should cascade on delete"
    );
    assert!(sm.get_session_state(cfg.id).await.is_none());
    assert!(sm.list_sessions(ws.id).await.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_unknown_session_errors() {
    let (sm, _wsmgr, _db, dir, _tx) = fresh().await;
    let res = sm.delete_session(Uuid::new_v4()).await;
    assert!(res.is_err(), "deleting an unknown session should error");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn remove_workspace_sessions_clears_in_memory_entries() {
    let (sm, wsmgr, _db, dir, _tx) = fresh().await;
    let ws_a = wsmgr.create_workspace(ws_payload("a")).await.unwrap();
    let ws_b = wsmgr.create_workspace(ws_payload("b")).await.unwrap();
    sm.create_session(session_payload(ws_a.id, "a1"))
        .await
        .unwrap();
    let keep = sm
        .create_session(session_payload(ws_b.id, "b1"))
        .await
        .unwrap();

    sm.remove_workspace_sessions(ws_a.id).await;

    assert!(sm.list_sessions(ws_a.id).await.is_empty());
    let b = sm.list_sessions(ws_b.id).await;
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].id, keep.id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn get_session_state_unknown_returns_none() {
    let (sm, _wsmgr, _db, dir, _tx) = fresh().await;
    let res = sm.get_session_state(Uuid::new_v4()).await;
    assert!(res.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn create_session_emits_status_changed_event() {
    let (sm, wsmgr, _db, dir, tx) = fresh().await;
    let mut rx = tx.subscribe();
    let ws = wsmgr.create_workspace(ws_payload("w")).await.unwrap();
    let cfg = sm
        .create_session(session_payload(ws.id, "s"))
        .await
        .unwrap();
    // Drain the workspace-created event.
    let _ = rx.recv().await;
    let evt = rx.recv().await.expect("session event");
    match evt {
        IpcEvent::SessionStatusChanged { session_id, status } => {
            assert_eq!(session_id, cfg.id);
            assert_eq!(status, SessionStatus::Stopped);
        }
        other => panic!("expected SessionStatusChanged, got {:?}", other),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn custom_command_and_working_directory_override() {
    let (sm, wsmgr, _db, dir, _tx) = fresh().await;
    let ws = wsmgr.create_workspace(ws_payload("w")).await.unwrap();
    let mut p = session_payload(ws.id, "s");
    p.command = Some("my-agent".to_string());
    p.working_directory = Some("F:/custom".to_string());
    p.pinned = Some(true);
    let cfg = sm.create_session(p).await.unwrap();
    assert_eq!(cfg.command, "my-agent");
    assert_eq!(cfg.working_directory, "F:/custom");
    assert!(cfg.pinned);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn load_from_db_recovers_existing_sessions_as_stopped() {
    // Simulate a daemon restart: write a session + state into the db, then
    // open a fresh SessionManager and call load_from_db. Previously-Running
    // sessions should come back as Stopped (Phase 5.6 contract).
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-smgr-loaditest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let wsmgr = WorkspaceManager::new(Arc::clone(&db), broadcast::channel(1).0);
    let ws = wsmgr.create_workspace(ws_payload("w")).await.unwrap();

    let s = forge_shared::types::session::SessionConfig {
        id: Uuid::new_v4(),
        workspace_id: ws.id,
        name: "leftover".to_string(),
        provider: ProviderType::ClaudeCode,
        account_id: None,
        command: "claude".to_string(),
        args: vec![],
        working_directory: ".".to_string(),
        git_worktree: None,
        pinned: false,
        created_at: Utc::now(),
        last_active_at: None,
    };
    db.insert_session(&s).await.unwrap();
    db.upsert_session_state(&forge_shared::types::session::SessionState {
        session_id: s.id,
        status: SessionStatus::Running,
        pid: Some(99999),
        pty_id: Some("pty-x".to_string()),
        scrollback_size: 0,
        last_exit_code: None,
        token_usage: None,
    })
    .await
    .unwrap();

    // Fresh SessionManager that loads from the same db.
    struct EmptyStore;
    impl CredentialStore for EmptyStore {
        fn set(&self, _: &str, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
        fn get(&self, _: &str, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
        fn delete(&self, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
    }
    let (tx, _rx) = broadcast::channel(16);
    let pty = Arc::new(PtyManager::new());
    let amgr = Arc::new(AccountManager::new(Arc::clone(&db), Box::new(EmptyStore)));
    let sm = SessionManager::new(
        Arc::clone(&db),
        pty,
        amgr,
        tx,
        std::env::temp_dir().join(format!("forge-smoke-{}", Uuid::new_v4())),
    );
    sm.load_from_db().await.expect("load_from_db");

    // Running → Stopped transition should have happened.
    let st = sm.get_session_state(s.id).await.expect("state after load");
    assert_eq!(
        st.status,
        SessionStatus::Stopped,
        "session should be marked Stopped after daemon restart"
    );
    assert!(st.pid.is_none(), "pid should be cleared on restart");
    assert!(st.pty_id.is_none(), "pty_id should be cleared on restart");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn flush_active_scrollback_is_a_noop_when_no_active_sessions() {
    // Periodic-flush entry point: with no live sessions, it must
    // return without touching the filesystem or panicking. This
    // covers the early-return path used by the 30s loop in main.rs.
    let (sm, _wsmgr, _db, dir, _tx) = fresh().await;
    sm.flush_active_scrollback().await;
    // The scrollback directory should not have been created either,
    // because the function only creates it when there is at least
    // one active session to flush.
    let scrollback_dir = dir.join("scrollback");
    assert!(
        !scrollback_dir.exists(),
        "scrollback dir must not be created when there are no active sessions"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Set up a throwaway git repo with one committed file. Returns the
/// repo dir, or None when git is unavailable on this machine (the
/// worktree tests are skipped in that case).
fn init_test_repo() -> Option<PathBuf> {
    let ok = std::process::Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("FORGE-wt-repo-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "forge-test@example.com"]);
    git(&["config", "user.name", "forge-test"]);
    std::fs::write(dir.join("README.md"), "hello forge\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);
    Some(dir)
}

#[tokio::test]
async fn worktree_session_creates_and_removes_worktree() {
    let Some(repo) = init_test_repo() else {
        eprintln!("git not available; skipping worktree test");
        return;
    };
    let (sm, wsmgr, _db, dir, _tx) = fresh().await;
    let mut wsp = ws_payload("wt");
    wsp.root_directory = repo.to_string_lossy().to_string();
    let ws = wsmgr.create_workspace(wsp).await.unwrap();

    let mut payload = session_payload(ws.id, "wt-session");
    payload.git_worktree = Some("forge/wt-test".to_string());
    let cfg = sm.create_session(payload).await.expect("create session");

    // The session works out of the worktree, not the repo root.
    let wt_dir = PathBuf::from(&cfg.working_directory);
    assert_ne!(wt_dir, repo, "working dir should be the worktree");
    assert!(wt_dir.exists(), "worktree dir should exist");
    assert!(
        wt_dir.join("README.md").exists(),
        "worktree should contain the committed file"
    );

    // Deleting the session tears the worktree down.
    sm.delete_session(cfg.id).await.expect("delete session");
    assert!(!wt_dir.exists(), "worktree dir should be removed");

    let _ = std::fs::remove_dir_all(&repo);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn worktree_in_non_git_workspace_errors() {
    if init_test_repo().is_none() {
        eprintln!("git not available; skipping worktree test");
        return;
    }
    let (sm, wsmgr, _db, dir, _tx) = fresh().await;
    // Workspace root exists but is not a git repository.
    let plain = std::env::temp_dir().join(format!("FORGE-wt-plain-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&plain).unwrap();
    let mut wsp = ws_payload("plain");
    wsp.root_directory = plain.to_string_lossy().to_string();
    let ws = wsmgr.create_workspace(wsp).await.unwrap();

    let mut payload = session_payload(ws.id, "no-repo");
    payload.git_worktree = Some("some-branch".to_string());
    let res = sm.create_session(payload).await;
    assert!(res.is_err(), "worktree in non-git workspace should error");

    let _ = std::fs::remove_dir_all(&plain);
    let _ = std::fs::remove_dir_all(&dir);
}
