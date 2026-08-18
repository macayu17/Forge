//! Tests for the SQLite database layer: workspace + session + account
//! roundtrips, plus migration idempotency. These tests use a real on-disk
//! SQLite file in a temp dir (sqlx requires a real file under tokio).

use chrono::Utc;
use forge_daemon::db::Database;
use forge_shared::types::provider::ProviderType;
use forge_shared::types::session::{SessionConfig, SessionState, SessionStatus};
use forge_shared::types::workspace::WorkspaceConfig;
use std::path::PathBuf;
use uuid::Uuid;

async fn fresh_db() -> (Database, PathBuf) {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-db-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Database::new(&dir).await.expect("open db");
    (db, dir)
}

fn make_workspace(name: &str) -> WorkspaceConfig {
    WorkspaceConfig {
        id: Uuid::new_v4(),
        name: name.to_string(),
        root_directory: format!("F:/dev/{}", name),
        icon: Some("\u{1F4C1}".to_string()),
        color: Some("#abcdef".to_string()),
        tags: vec!["alpha".to_string(), "beta".to_string()],
        description: Some("test workspace".to_string()),
        default_provider: Some(ProviderType::ClaudeCode),
        default_account_id: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        last_opened_at: Some(Utc::now()),
        archived: false,
    }
}

fn make_session(workspace_id: Uuid) -> SessionConfig {
    SessionConfig {
        id: Uuid::new_v4(),
        workspace_id,
        name: "session-1".to_string(),
        provider: ProviderType::ClaudeCode,
        account_id: None,
        command: "claude".to_string(),
        args: vec!["--flag".to_string(), "value".to_string()],
        working_directory: ".".to_string(),
        git_worktree: None,
        pinned: true,
        created_at: Utc::now(),
        last_active_at: Some(Utc::now()),
    }
}

#[tokio::test]
async fn migrations_are_idempotent() {
    let (db, dir) = fresh_db().await;
    // Re-running Database::new on the same dir should not error or duplicate.
    let db2 = Database::new(&dir).await.expect("reopen");
    // Smoke: both DBs see the same empty workspace set.
    assert!(db.list_workspaces().await.unwrap().is_empty());
    assert!(db2.list_workspaces().await.unwrap().is_empty());
    // Inserting into one and reading from the other is consistent (same
    // underlying file).
    let ws = make_workspace("idem");
    db.insert_workspace(&ws).await.unwrap();
    let got = db2.get_workspace(ws.id).await.unwrap();
    assert!(got.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn workspace_roundtrip_preserves_fields() {
    let (db, dir) = fresh_db().await;
    let ws = make_workspace("alpha");
    db.insert_workspace(&ws).await.expect("insert");

    let got = db
        .get_workspace(ws.id)
        .await
        .expect("get")
        .expect("present");
    assert_eq!(got.id, ws.id);
    assert_eq!(got.name, ws.name);
    assert_eq!(got.root_directory, ws.root_directory);
    assert_eq!(got.icon, ws.icon);
    assert_eq!(got.color, ws.color);
    assert_eq!(got.tags, ws.tags);
    assert_eq!(got.description, ws.description);
    assert_eq!(got.default_provider, ws.default_provider);
    assert_eq!(got.archived, ws.archived);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn workspace_list_returns_all() {
    let (db, dir) = fresh_db().await;
    let a = make_workspace("a");
    let b = make_workspace("b");
    let c = make_workspace("c");
    db.insert_workspace(&a).await.unwrap();
    db.insert_workspace(&b).await.unwrap();
    db.insert_workspace(&c).await.unwrap();

    let list = db.list_workspaces().await.unwrap();
    assert_eq!(list.len(), 3);
    let names: std::collections::HashSet<_> = list.iter().map(|w| w.name.clone()).collect();
    assert!(names.contains("a"));
    assert!(names.contains("b"));
    assert!(names.contains("c"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn workspace_update_overwrites_and_keeps_id() {
    let (db, dir) = fresh_db().await;
    let mut ws = make_workspace("before");
    db.insert_workspace(&ws).await.unwrap();

    ws.name = "after".to_string();
    ws.color = Some("#000000".to_string());
    ws.tags = vec!["updated".to_string()];
    db.update_workspace(&ws).await.unwrap();

    let got = db.get_workspace(ws.id).await.unwrap().unwrap();
    assert_eq!(got.name, "after");
    assert_eq!(got.color.as_deref(), Some("#000000"));
    assert_eq!(got.tags, vec!["updated".to_string()]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn workspace_delete_removes_row() {
    let (db, dir) = fresh_db().await;
    let ws = make_workspace("goner");
    db.insert_workspace(&ws).await.unwrap();
    assert!(db.get_workspace(ws.id).await.unwrap().is_some());
    db.delete_workspace(ws.id).await.unwrap();
    assert!(db.get_workspace(ws.id).await.unwrap().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn session_roundtrip_preserves_args_and_flags() {
    let (db, dir) = fresh_db().await;
    let ws = make_workspace("ws");
    db.insert_workspace(&ws).await.unwrap();
    let s = make_session(ws.id);
    db.insert_session(&s).await.unwrap();

    let got = db.get_session(s.id).await.unwrap().expect("present");
    assert_eq!(got.id, s.id);
    assert_eq!(got.workspace_id, ws.id);
    assert_eq!(got.name, s.name);
    assert_eq!(got.command, s.command);
    assert_eq!(got.args, s.args);
    assert_eq!(got.pinned, s.pinned);
    assert_eq!(got.provider, s.provider);

    let list = db.list_sessions(ws.id).await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, s.id);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn session_state_upsert_and_read() {
    let (db, dir) = fresh_db().await;
    let ws = make_workspace("ws");
    db.insert_workspace(&ws).await.unwrap();
    let s = make_session(ws.id);
    db.insert_session(&s).await.unwrap();

    let state = SessionState {
        session_id: s.id,
        status: SessionStatus::Running,
        pid: Some(1234),
        pty_id: Some("pty-1".to_string()),
        scrollback_size: 4096,
        last_exit_code: None,
        token_usage: None,
    };
    db.upsert_session_state(&state).await.unwrap();

    let got = db.get_session_state(s.id).await.unwrap().expect("present");
    assert_eq!(got.session_id, s.id);
    assert_eq!(got.status, SessionStatus::Running);
    assert_eq!(got.pid, Some(1234));
    assert_eq!(got.pty_id.as_deref(), Some("pty-1"));
    // The schema does not persist scrollback_size directly; the db layer
    // currently returns 0. The daemon's PTY manager tracks the running
    // scrollback size in-memory; persistence is a Phase 5 concern.
    assert_eq!(got.scrollback_size, 0);

    // Upsert again with new status
    let mut state2 = state.clone();
    state2.status = SessionStatus::Stopped;
    state2.last_exit_code = Some(0);
    db.upsert_session_state(&state2).await.unwrap();

    let got2 = db.get_session_state(s.id).await.unwrap().unwrap();
    assert_eq!(got2.status, SessionStatus::Stopped);
    assert_eq!(got2.last_exit_code, Some(0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn list_session_states_returns_inserted() {
    let (db, dir) = fresh_db().await;
    let ws = make_workspace("ws");
    db.insert_workspace(&ws).await.unwrap();
    let s1 = make_session(ws.id);
    let s2 = make_session(ws.id);
    db.insert_session(&s1).await.unwrap();
    db.insert_session(&s2).await.unwrap();
    db.upsert_session_state(&SessionState {
        session_id: s1.id,
        status: SessionStatus::Running,
        pid: None,
        pty_id: None,
        scrollback_size: 0,
        last_exit_code: None,
        token_usage: None,
    })
    .await
    .unwrap();
    db.upsert_session_state(&SessionState {
        session_id: s2.id,
        status: SessionStatus::Stopped,
        pid: None,
        pty_id: None,
        scrollback_size: 0,
        last_exit_code: Some(1),
        token_usage: None,
    })
    .await
    .unwrap();

    let states = db.list_session_states().await.unwrap();
    let ids: std::collections::HashSet<_> = states.iter().map(|s| s.session_id).collect();
    assert!(ids.contains(&s1.id));
    assert!(ids.contains(&s2.id));

    let _ = std::fs::remove_dir_all(&dir);
}
