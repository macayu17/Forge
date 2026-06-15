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
    let listed = common::call(&pipe, IpcRequest::ListSnapshots { workspace_id: ws_id }).await;
    let initial = match listed {
        IpcResponse::Snapshots(s) => s,
        other => panic!("ListSnapshots: {:?}", other),
    };
    assert!(initial.is_empty(), "workspace should start with no snapshots");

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
    let listed = common::call(&pipe, IpcRequest::ListSnapshots { workspace_id: ws_id }).await;
    let snaps = match listed {
        IpcResponse::Snapshots(s) => s,
        other => panic!("ListSnapshots: {:?}", other),
    };
    assert_eq!(snaps.len(), 3, "should have three snapshots, got: {:?}", snaps);

    let listed_ids: HashSet<Uuid> = snaps.iter().map(|s| s.id).collect();
    assert_eq!(listed_ids, ids, "list should include all created snapshots");

    // Get one by id and verify fields.
    let one_id = *ids.iter().next().expect("at least one id");
    let resp = common::call(&pipe, IpcRequest::GetSnapshot { snapshot_id: one_id }).await;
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
        IpcRequest::GetSnapshot { snapshot_id: Uuid::new_v4() },
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "GetSnapshot for unknown id should return Error, got: {:?}",
        resp
    );

    // Delete one snapshot and confirm list shrinks.
    let resp = common::call(&pipe, IpcRequest::DeleteSnapshot { snapshot_id: one_id }).await;
    assert!(matches!(resp, IpcResponse::Success), "DeleteSnapshot: {:?}", resp);

    let listed = common::call(&pipe, IpcRequest::ListSnapshots { workspace_id: ws_id }).await;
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
    assert!(!snaps.iter().any(|s| s.id == one_id), "deleted snapshot must not appear in list");

    // Get after delete: Error.
    let resp = common::call(&pipe, IpcRequest::GetSnapshot { snapshot_id: one_id }).await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "GetSnapshot after delete should return Error, got: {:?}",
        resp
    );

    // Delete unknown id is a no-op success (matches other delete patterns).
    let resp = common::call(
        &pipe,
        IpcRequest::DeleteSnapshot { snapshot_id: Uuid::new_v4() },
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