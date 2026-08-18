//! Snapshot e2e: prove that snapshot metadata flows through the real
//! daemon IPC, and that list/get/delete round-trip correctly.
//!
//! Snapshot creation is metadata-only at the daemon level (the GUI is
//! responsible for creating the on-disk artifact), so the test only
//! covers the metadata side.

#[path = "common/mod.rs"]
mod common;

use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use forge_shared::types::snapshot::{CreateSnapshotPayload, SnapshotType};
use forge_shared::types::workspace::CreateWorkspacePayload;
use std::collections::HashSet;
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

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

async fn create_workspace(pipe: &str, name: &str) -> Uuid {
    let resp = common::call(pipe, IpcRequest::CreateWorkspace(ws_payload(name))).await;
    match resp {
        IpcResponse::Workspace(ws) => ws.id,
        other => panic!("CreateWorkspace: {:?}", other),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn snapshot_create_list_get_delete_round_trip() {
    let pipe = common::unique_pipe_name();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let ws_id = create_workspace(&pipe, "Snap-WS").await;

    // Initially: no snapshots.
    let listed = common::call(
        &pipe,
        IpcRequest::ListSnapshots {
            workspace_id: ws_id,
        },
    )
    .await;
    let initial = match listed {
        IpcResponse::Snapshots(s) => s,
        other => panic!("ListSnapshots: {:?}", other),
    };
    assert!(
        initial.is_empty(),
        "workspace should start with no snapshots"
    );

    // Create three snapshots with distinct names.
    let mut ids = HashSet::new();
    for name in ["alpha", "beta", "gamma"] {
        let resp = common::call(
            &pipe,
            IpcRequest::CreateSnapshot(CreateSnapshotPayload {
                workspace_id: ws_id,
                name: name.to_string(),
                notes: format!("notes for {}", name),
                snapshot_type: SnapshotType::GitStash,
            }),
        )
        .await;
        let snap = match resp {
            IpcResponse::Snapshot(s) => s,
            other => panic!("CreateSnapshot({}): {:?}", name, other),
        };
        assert_eq!(snap.name, name);
        assert_eq!(snap.notes, format!("notes for {}", name));
        assert_eq!(snap.workspace_id, ws_id);
        assert!(matches!(snap.snapshot_type, SnapshotType::GitStash));
        assert!(ids.insert(snap.id), "snapshot id must be unique");
    }

    // List should now return all three, most-recent first.
    let listed = common::call(
        &pipe,
        IpcRequest::ListSnapshots {
            workspace_id: ws_id,
        },
    )
    .await;
    let snaps = match listed {
        IpcResponse::Snapshots(s) => s,
        other => panic!("ListSnapshots: {:?}", other),
    };
    assert_eq!(
        snaps.len(),
        3,
        "should have three snapshots, got: {:?}",
        snaps
    );

    let listed_ids: HashSet<Uuid> = snaps.iter().map(|s| s.id).collect();
    assert_eq!(listed_ids, ids, "list should include all created snapshots");

    // Get one by id and verify fields.
    let one_id = *ids.iter().next().expect("at least one id");
    let resp = common::call(
        &pipe,
        IpcRequest::GetSnapshot {
            snapshot_id: one_id,
        },
    )
    .await;
    match resp {
        IpcResponse::Snapshot(s) => {
            assert_eq!(s.id, one_id);
            assert_eq!(s.workspace_id, ws_id);
        }
        other => panic!("GetSnapshot: {:?}", other),
    }

    // Get a missing id should return Error (not Snapshot).
    let resp = common::call(
        &pipe,
        IpcRequest::GetSnapshot {
            snapshot_id: Uuid::new_v4(),
        },
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "GetSnapshot for unknown id should return Error, got: {:?}",
        resp
    );

    // Delete one snapshot and confirm list shrinks.
    let resp = common::call(
        &pipe,
        IpcRequest::DeleteSnapshot {
            snapshot_id: one_id,
        },
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Success),
        "DeleteSnapshot: {:?}",
        resp
    );

    let listed = common::call(
        &pipe,
        IpcRequest::ListSnapshots {
            workspace_id: ws_id,
        },
    )
    .await;
    let snaps = match listed {
        IpcResponse::Snapshots(s) => s,
        other => panic!("ListSnapshots: {:?}", other),
    };
    assert_eq!(
        snaps.len(),
        2,
        "after delete there should be two snapshots, got: {:?}",
        snaps
    );
    assert!(
        !snaps.iter().any(|s| s.id == one_id),
        "deleted snapshot must not appear in list"
    );

    // Get after delete: Error.
    let resp = common::call(
        &pipe,
        IpcRequest::GetSnapshot {
            snapshot_id: one_id,
        },
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "GetSnapshot after delete should return Error, got: {:?}",
        resp
    );

    // Delete unknown id is a no-op success (matches other delete patterns).
    let resp = common::call(
        &pipe,
        IpcRequest::DeleteSnapshot {
            snapshot_id: Uuid::new_v4(),
        },
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "DeleteSnapshot for unknown id should return Error (not found), got: {:?}",
        resp
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn snapshot_create_for_unknown_workspace_errors() {
    let pipe = common::unique_pipe_name();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let resp = common::call(
        &pipe,
        IpcRequest::CreateSnapshot(CreateSnapshotPayload {
            workspace_id: Uuid::new_v4(),
            name: "orphan".into(),
            notes: String::new(),
            snapshot_type: SnapshotType::GitStash,
        }),
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "CreateSnapshot for unknown workspace should return Error, got: {:?}",
        resp
    );
}

// --- Git artifact snapshots (direct SnapshotManager, no IPC) ---

fn git_available() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn run_git_in(dir: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn init_snapshot_repo() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("FORGE-snap-repo-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    run_git_in(&dir, &["init", "-q"]);
    run_git_in(&dir, &["config", "user.email", "forge-test@example.com"]);
    run_git_in(&dir, &["config", "user.name", "forge-test"]);
    std::fs::write(dir.join("main.txt"), "base\n").unwrap();
    run_git_in(&dir, &["add", "."]);
    run_git_in(&dir, &["commit", "-q", "-m", "base"]);
    dir
}

#[tokio::test]
async fn git_snapshot_captures_and_restores_dirty_tree() {
    if !git_available() {
        eprintln!("git not available; skipping git snapshot test");
        return;
    }
    use forge_daemon::db::Database;
    use forge_daemon::snapshot::SnapshotManager;
    use std::sync::Arc;

    let repo = init_snapshot_repo();
    let data = std::env::temp_dir().join(format!("FORGE-snap-data-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&data).unwrap();
    let db = Arc::new(Database::new(&data).await.unwrap());
    let (tx, _rx) = tokio::sync::broadcast::channel(16);
    let mgr = SnapshotManager::new(Arc::clone(&db), tx, data.join("snapshots"));

    let wsmgr = forge_daemon::workspace::WorkspaceManager::new(
        Arc::clone(&db),
        tokio::sync::broadcast::channel(4).0,
    );
    let ws = wsmgr
        .create_workspace(CreateWorkspacePayload {
            name: "snap-git".into(),
            root_directory: repo.to_string_lossy().to_string(),
            icon: None,
            color: None,
            tags: None,
            description: None,
            default_provider: None,
            default_account_id: None,
        })
        .await
        .unwrap();

    // Dirty the tree, snapshot it, dirty it differently, restore.
    std::fs::write(repo.join("main.txt"), "snapshot state\n").unwrap();
    let snap = mgr
        .create_snapshot(
            CreateSnapshotPayload {
                workspace_id: ws.id,
                name: "before-refactor".into(),
                notes: "".into(),
                snapshot_type: SnapshotType::GitStash,
            },
            None,
        )
        .await
        .expect("create snapshot");
    let path = snap.snapshot_path.clone().expect("artifact path");
    assert!(
        path.starts_with("stash:"),
        "dirty tree -> stash ref, got {}",
        path
    );

    std::fs::write(repo.join("main.txt"), "broken state\n").unwrap();
    mgr.restore_snapshot(snap.id).await.expect("restore");
    let content = std::fs::read_to_string(repo.join("main.txt")).unwrap();
    assert_eq!(content, "snapshot state\n");

    let _ = std::fs::remove_dir_all(&repo);
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn git_snapshot_of_clean_tree_restores_head() {
    if !git_available() {
        eprintln!("git not available; skipping git snapshot test");
        return;
    }
    use forge_daemon::db::Database;
    use forge_daemon::snapshot::SnapshotManager;
    use std::sync::Arc;

    let repo = init_snapshot_repo();
    let data = std::env::temp_dir().join(format!("FORGE-snap-data-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&data).unwrap();
    let db = Arc::new(Database::new(&data).await.unwrap());
    let (tx, _rx) = tokio::sync::broadcast::channel(16);
    let mgr = SnapshotManager::new(Arc::clone(&db), tx, data.join("snapshots"));
    let wsmgr = forge_daemon::workspace::WorkspaceManager::new(
        Arc::clone(&db),
        tokio::sync::broadcast::channel(4).0,
    );
    let ws = wsmgr
        .create_workspace(CreateWorkspacePayload {
            name: "snap-clean".into(),
            root_directory: repo.to_string_lossy().to_string(),
            icon: None,
            color: None,
            tags: None,
            description: None,
            default_provider: None,
            default_account_id: None,
        })
        .await
        .unwrap();

    // Clean tree -> head: artifact.
    let snap = mgr
        .create_snapshot(
            CreateSnapshotPayload {
                workspace_id: ws.id,
                name: "clean-point".into(),
                notes: "".into(),
                snapshot_type: SnapshotType::GitStash,
            },
            None,
        )
        .await
        .expect("create snapshot");
    let path = snap.snapshot_path.clone().expect("artifact path");
    assert!(
        path.starts_with("head:"),
        "clean tree -> head ref, got {}",
        path
    );

    // Dirty the tree, restore -> back to committed content.
    std::fs::write(repo.join("main.txt"), "scratch\n").unwrap();
    mgr.restore_snapshot(snap.id).await.expect("restore");
    let content = std::fs::read_to_string(repo.join("main.txt")).unwrap();
    assert_eq!(content, "base\n");

    let _ = std::fs::remove_dir_all(&repo);
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn restore_metadata_only_snapshot_errors() {
    use forge_daemon::db::Database;
    use forge_daemon::snapshot::SnapshotManager;
    use std::sync::Arc;

    let data = std::env::temp_dir().join(format!("FORGE-snap-data-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&data).unwrap();
    let db = Arc::new(Database::new(&data).await.unwrap());
    let (tx, _rx) = tokio::sync::broadcast::channel(16);
    let mgr = SnapshotManager::new(Arc::clone(&db), tx, data.join("snapshots"));
    let wsmgr = forge_daemon::workspace::WorkspaceManager::new(
        Arc::clone(&db),
        tokio::sync::broadcast::channel(4).0,
    );
    // Root is not a git repo -> GitStash degrades to metadata-only.
    let plain = std::env::temp_dir().join(format!("FORGE-snap-plain-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&plain).unwrap();
    let ws = wsmgr
        .create_workspace(CreateWorkspacePayload {
            name: "snap-meta".into(),
            root_directory: plain.to_string_lossy().to_string(),
            icon: None,
            color: None,
            tags: None,
            description: None,
            default_provider: None,
            default_account_id: None,
        })
        .await
        .unwrap();

    let snap = mgr
        .create_snapshot(
            CreateSnapshotPayload {
                workspace_id: ws.id,
                name: "no-artifact".into(),
                notes: "".into(),
                snapshot_type: SnapshotType::GitStash,
            },
            None,
        )
        .await
        .expect("create snapshot");
    assert!(
        snap.snapshot_path.is_none(),
        "non-git root -> metadata only"
    );

    let res = mgr.restore_snapshot(snap.id).await;
    assert!(
        res.is_err(),
        "restoring a metadata-only snapshot must error"
    );

    let _ = std::fs::remove_dir_all(&plain);
    let _ = std::fs::remove_dir_all(&data);
}
