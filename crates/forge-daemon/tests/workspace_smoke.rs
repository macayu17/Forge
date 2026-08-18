//! Tests for the `WorkspaceManager` surface: create, list, get, update, and
//! the active-session guard on delete. Uses a real on-disk SQLite in a temp
//! dir and a no-op event channel.

use std::path::PathBuf;
use std::sync::Arc;

use forge_daemon::db::Database;
use forge_daemon::workspace::WorkspaceManager;
use forge_shared::ipc::IpcEvent;
use forge_shared::types::provider::ProviderType;
use forge_shared::types::session::SessionState;
use forge_shared::types::workspace::CreateWorkspacePayload;
use tokio::sync::broadcast;
use uuid::Uuid;

async fn fresh() -> (
    WorkspaceManager,
    Database,
    broadcast::Sender<IpcEvent>,
    PathBuf,
) {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-wsmgr-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db_arc = Arc::new(Database::new(&dir).await.unwrap());
    let (tx, _rx) = broadcast::channel(16);
    let mgr = WorkspaceManager::new(Arc::clone(&db_arc), tx.clone());
    // Re-open the same data dir to give tests a second db handle for direct
    // session/row inspection. Safe because both handles share the same file.
    let db2 = Database::new(&dir).await.unwrap();
    (mgr, db2, tx, dir)
}

fn payload(name: &str, root: &str) -> CreateWorkspacePayload {
    CreateWorkspacePayload {
        name: name.to_string(),
        root_directory: root.to_string(),
        icon: Some("\u{1F4C1}".to_string()),
        color: Some("#abcdef".to_string()),
        tags: Some(vec!["t1".to_string()]),
        description: Some(name.to_string()),
        default_provider: Some(ProviderType::ClaudeCode),
        default_account_id: None,
    }
}

#[tokio::test]
async fn create_then_get_roundtrips() {
    let (mgr, _db, _tx, dir) = fresh().await;
    let p = payload("alpha", "F:/dev/alpha");
    let ws = mgr.create_workspace(p).await.expect("create");
    assert_eq!(ws.name, "alpha");
    assert_eq!(ws.root_directory, "F:/dev/alpha");
    assert_eq!(ws.default_provider, Some(ProviderType::ClaudeCode));
    assert!(!ws.archived);
    assert!(ws.created_at <= ws.updated_at);

    let got = mgr
        .get_workspace(ws.id)
        .await
        .expect("get")
        .expect("present");
    assert_eq!(got.id, ws.id);
    assert_eq!(got.name, "alpha");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn list_returns_all_workspaces() {
    let (mgr, _db, _tx, dir) = fresh().await;
    for n in ["a", "b", "c"] {
        mgr.create_workspace(payload(n, &format!("F:/dev/{}", n)))
            .await
            .unwrap();
    }
    let all = mgr.list_workspaces().await.unwrap();
    let names: std::collections::HashSet<_> = all.iter().map(|w| w.name.clone()).collect();
    assert_eq!(names.len(), 3);
    assert!(names.contains("a"));
    assert!(names.contains("b"));
    assert!(names.contains("c"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn update_overwrites_mutable_fields_and_preserves_id() {
    let (mgr, _db, _tx, dir) = fresh().await;
    let ws = mgr
        .create_workspace(payload("before", "F:/dev/before"))
        .await
        .unwrap();
    let id = ws.id;
    let mut p = payload("after", "F:/dev/after");
    p.color = Some("#000000".to_string());
    p.description = Some("updated".to_string());
    p.tags = Some(vec!["u1".to_string(), "u2".to_string()]);
    let updated = mgr.update_workspace(id, p).await.expect("update");
    assert_eq!(updated.id, id);
    assert_eq!(updated.name, "after");
    assert_eq!(updated.root_directory, "F:/dev/after");
    assert_eq!(updated.color.as_deref(), Some("#000000"));
    assert_eq!(updated.description.as_deref(), Some("updated"));
    assert_eq!(updated.tags, vec!["u1".to_string(), "u2".to_string()]);
    assert!(updated.updated_at >= ws.updated_at);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn update_unknown_id_errors() {
    let (mgr, _db, _tx, dir) = fresh().await;
    let res = mgr
        .update_workspace(Uuid::new_v4(), payload("nope", "F:/dev/nope"))
        .await;
    assert!(res.is_err(), "expected error for unknown workspace id");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_empty_workspace_succeeds() {
    let (mgr, _db, _tx, dir) = fresh().await;
    let ws = mgr
        .create_workspace(payload("goner", "F:/dev/goner"))
        .await
        .unwrap();
    mgr.delete_workspace(ws.id, false).await.expect("delete");
    assert!(mgr.get_workspace(ws.id).await.unwrap().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_unknown_id_is_a_no_op_not_an_error() {
    // agents.md says: deletion must check for active sessions and refuse.
    // If there are no sessions at all, the check passes (no row matches),
    // and the delete completes silently. The current implementation only
    // checks active sessions, so deleting a non-existent id is a no-op.
    let (mgr, _db, _tx, dir) = fresh().await;
    mgr.delete_workspace(Uuid::new_v4(), false)
        .await
        .expect("delete unknown id should not error");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_with_no_running_sessions_succeeds() {
    let (mgr, _db, _tx, dir) = fresh().await;
    let ws = mgr
        .create_workspace(payload("mix", "F:/dev/mix"))
        .await
        .unwrap();
    // (we have no sessions in the in-memory manager; this is just to lock
    // in the contract that delete is allowed when nothing is running.)
    mgr.delete_workspace(ws.id, false).await.expect("delete");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_workspace_emits_event_on_create() {
    // create_workspace broadcasts WorkspaceUpdated; we listen on a fresh
    // subscriber to verify.
    let (mgr, _db, tx, dir) = fresh().await;
    let mut rx = tx.subscribe();
    let ws = mgr
        .create_workspace(payload("evt", "F:/dev/evt"))
        .await
        .unwrap();
    let evt = rx.recv().await.expect("event");
    match evt {
        IpcEvent::WorkspaceUpdated { workspace_id } => assert_eq!(workspace_id, ws.id),
        other => panic!("expected WorkspaceUpdated, got {:?}", other),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn session_state_table_does_not_block_deletion_when_no_running_sessions() {
    // The active-session guard only refuses if a session row is *Running*.
    // A Stopped or Idle session should not block deletion.
    let (mgr, db, _tx, dir) = fresh().await;
    let ws = mgr
        .create_workspace(payload("with-stopped", "F:/dev/with-stopped"))
        .await
        .unwrap();
    let s = forge_shared::types::session::SessionConfig {
        id: Uuid::new_v4(),
        workspace_id: ws.id,
        name: "s".to_string(),
        provider: ProviderType::ClaudeCode,
        account_id: None,
        command: "claude".to_string(),
        args: vec![],
        working_directory: ".".to_string(),
        git_worktree: None,
        pinned: false,
        created_at: chrono::Utc::now(),
        last_active_at: None,
    };
    db.insert_session(&s).await.unwrap();
    db.upsert_session_state(&SessionState {
        session_id: s.id,
        status: forge_shared::types::session::SessionStatus::Stopped,
        pid: None,
        pty_id: None,
        scrollback_size: 0,
        last_exit_code: None,
        token_usage: None,
    })
    .await
    .unwrap();
    mgr.delete_workspace(ws.id, false)
        .await
        .expect("delete with stopped session");
    let _ = std::fs::remove_dir_all(&dir);
}
