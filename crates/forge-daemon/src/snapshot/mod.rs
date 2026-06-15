//! Snapshot manager: create, list, get, delete workspace snapshots.
//!
//! A snapshot is metadata-only at the daemon level: the daemon records
//! what was snapshotted, when, and an opaque `snapshot_path` (e.g. a
//! git stash ref or an archive path). The actual on-disk artifact is
//! created and restored by the GUI/TUI or an external tool, not by the
//! daemon. Keeping the daemon out of the artifact-creation loop means
//! snapshot storage can evolve (git stash, tarball, full) without
//! touching the daemon.
//!
//! Future: when `SnapshotType::GitStash` is selected, the daemon could
//! shell out to `git stash create` in the workspace root and store the
//! resulting ref. That is intentionally not implemented yet — it would
//! need a user-configured `git` binary and a sandboxed execution path.

use anyhow::{Context, Result};
use chrono::Utc;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

use forge_shared::types::snapshot::{CreateSnapshotPayload, WorkspaceSnapshot};
use tokio::sync::broadcast;

use crate::db::Database;
use forge_shared::ipc::IpcEvent;

pub struct SnapshotManager {
    db: Arc<Database>,
    event_tx: broadcast::Sender<IpcEvent>,
    /// Root directory under which the daemon keeps its own snapshot
    /// metadata sidecars (e.g. for `Tarball`/`Full` snapshot types in
    /// the future). Currently unused — snapshots are metadata-only.
    #[allow(dead_code)]
    snapshot_root: PathBuf,
}

impl SnapshotManager {
    pub fn new(db: Arc<Database>, event_tx: broadcast::Sender<IpcEvent>, snapshot_root: PathBuf) -> Self {
        Self {
            db,
            event_tx,
            snapshot_root,
        }
    }

    /// Create a snapshot record. The daemon does not create the
    /// on-disk artifact; the caller is responsible for producing
    /// `snapshot_path` and passing it in. The daemon only stores
    /// the metadata so the snapshot can be listed and later looked
    /// up.
    pub async fn create_snapshot(
        &self,
        payload: CreateSnapshotPayload,
        snapshot_path: Option<String>,
    ) -> Result<WorkspaceSnapshot> {
        // Verify the workspace exists; the FK would also catch this
        // but a friendly error is better than a generic SQL error.
        let _ = self
            .db
            .get_workspace(payload.workspace_id)
            .await?
            .context("Workspace not found")?;

        let snap = WorkspaceSnapshot {
            id: Uuid::new_v4(),
            workspace_id: payload.workspace_id,
            name: payload.name,
            notes: payload.notes,
            snapshot_type: payload.snapshot_type,
            snapshot_path,
            created_at: Utc::now(),
        };
        self.db.insert_snapshot(&snap).await?;
        let _ = self.event_tx.send(IpcEvent::WorkspaceUpdated {
            workspace_id: payload.workspace_id,
        });
        Ok(snap)
    }

    pub async fn list_snapshots(&self, workspace_id: Uuid) -> Result<Vec<WorkspaceSnapshot>> {
        self.db.list_snapshots(workspace_id).await
    }

    pub async fn get_snapshot(&self, snapshot_id: Uuid) -> Result<Option<WorkspaceSnapshot>> {
        self.db.get_snapshot(snapshot_id).await
    }

    pub async fn delete_snapshot(&self, snapshot_id: Uuid) -> Result<()> {
        let snap = self
            .db
            .get_snapshot(snapshot_id)
            .await?
            .context("Snapshot not found")?;
        self.db.delete_snapshot(snapshot_id).await?;
        let _ = self.event_tx.send(IpcEvent::WorkspaceUpdated {
            workspace_id: snap.workspace_id,
        });
        Ok(())
    }
}