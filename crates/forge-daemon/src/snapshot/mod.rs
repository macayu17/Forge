//! Snapshot manager: create, list, get, delete, restore workspace
//! snapshots.
//!
//! For `SnapshotType::GitStash` the daemon produces a real artifact:
//! `git stash create` records the working tree state as a dangling
//! stash commit *without* touching the user's files, and `git stash
//! store` anchors it against garbage collection. `snapshot_path` is
//! `stash:<sha>`, or `head:<sha>` when the tree was clean (nothing to
//! stash — restore is just a checkout). Restore resets tracked files
//! to HEAD and re-applies the stash commit. Untracked files are not
//! captured (a `git stash create` limitation).
//!
//! `Tarball` / `Full` snapshot types remain metadata-only: the caller
//! produces the artifact and passes its path in.

use anyhow::{Context, Result};
use chrono::Utc;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

use forge_shared::types::snapshot::{CreateSnapshotPayload, SnapshotType, WorkspaceSnapshot};
use tokio::sync::broadcast;

use crate::db::Database;
use forge_shared::ipc::IpcEvent;

/// Record the current working-tree state of `root` as a git artifact
/// without modifying the user's files. Returns `stash:<sha>` for a
/// dirty tree, `head:<sha>` for a clean one.
fn create_git_artifact(root: &str, name: &str) -> Result<String> {
    if !crate::git::is_git_repo(root) {
        anyhow::bail!(
            "GitStash snapshots need the workspace root to be a git repository: {}",
            root
        );
    }
    let created = crate::git::run_git(root, &["stash", "create", name])?;
    let sha = created.trim();
    if sha.is_empty() {
        // Clean tree: nothing to stash, restore point is HEAD itself.
        let head = crate::git::run_git(root, &["rev-parse", "HEAD"])
            .context("git rev-parse HEAD failed (does the repository have a commit?)")?;
        return Ok(format!("head:{}", head.trim()));
    }
    // Anchor the dangling stash commit against gc.
    crate::git::run_git(
        root,
        &[
            "stash",
            "store",
            "-m",
            &format!("forge-snapshot: {}", name),
            sha,
        ],
    )?;
    Ok(format!("stash:{}", sha))
}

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
    pub fn new(
        db: Arc<Database>,
        event_tx: broadcast::Sender<IpcEvent>,
        snapshot_root: PathBuf,
    ) -> Self {
        Self {
            db,
            event_tx,
            snapshot_root,
        }
    }

    /// Create a snapshot record. For `GitStash` snapshots with no
    /// caller-provided path, the daemon creates the git artifact
    /// itself (see module docs). For other types the caller is
    /// responsible for producing `snapshot_path`.
    pub async fn create_snapshot(
        &self,
        payload: CreateSnapshotPayload,
        snapshot_path: Option<String>,
    ) -> Result<WorkspaceSnapshot> {
        // Verify the workspace exists; the FK would also catch this
        // but a friendly error is better than a generic SQL error.
        let workspace = self
            .db
            .get_workspace(payload.workspace_id)
            .await?
            .context("Workspace not found")?;

        // Produce a git artifact when we can; a GitStash snapshot of a
        // non-git workspace degrades to metadata-only (snapshot_path
        // None) rather than failing, so listing/notes still work.
        let snapshot_path = match (&snapshot_path, &payload.snapshot_type) {
            (None, SnapshotType::GitStash)
                if crate::git::is_git_repo(&workspace.root_directory) =>
            {
                Some(create_git_artifact(
                    &workspace.root_directory,
                    &payload.name,
                )?)
            }
            _ => snapshot_path,
        };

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

    /// Restore the file state recorded by a `GitStash` snapshot:
    /// tracked files are reset to HEAD, then the stash commit is
    /// re-applied. Errors for snapshots without a git artifact.
    pub async fn restore_snapshot(&self, snapshot_id: Uuid) -> Result<()> {
        let snap = self
            .db
            .get_snapshot(snapshot_id)
            .await?
            .context("Snapshot not found")?;
        let workspace = self
            .db
            .get_workspace(snap.workspace_id)
            .await?
            .context("Workspace not found")?;
        let path = snap
            .snapshot_path
            .as_deref()
            .context("Snapshot has no artifact to restore (metadata-only snapshot)")?;
        let root = &workspace.root_directory;
        if !crate::git::is_git_repo(root) {
            anyhow::bail!("Workspace root is not a git repository: {}", root);
        }

        // Discard current tracked modifications, then re-apply the
        // snapshot's stash commit (a no-op for clean `head:` snapshots).
        crate::git::run_git(root, &["checkout", "--", "."])
            .context("git checkout failed while restoring snapshot")?;
        if let Some(sha) = path.strip_prefix("stash:") {
            crate::git::run_git(root, &["stash", "apply", sha])
                .context("git stash apply failed while restoring snapshot")?;
        } else if path.strip_prefix("head:").is_none() {
            anyhow::bail!("Unrecognized snapshot artifact '{}'", path);
        }

        let _ = self.event_tx.send(IpcEvent::WorkspaceUpdated {
            workspace_id: snap.workspace_id,
        });
        Ok(())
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
