use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Snapshot of a workspace at a point in time. Lets users checkpoint
/// a workspace (sessions, files, etc.) and restore it later.
///
/// `snapshot_type` mirrors the `workspace_snapshots.snapshot_type` SQL
/// column; today the only supported variant is `git_stash`, which means
/// the snapshot is stored as a git stash entry inside the workspace's
/// root directory. Future variants may include `tarball` or `full`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapshotType {
    GitStash,
    Tarball,
    Full,
}

impl Default for SnapshotType {
    fn default() -> Self {
        SnapshotType::GitStash
    }
}

impl std::fmt::Display for SnapshotType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SnapshotType::GitStash => write!(f, "git_stash"),
            SnapshotType::Tarball => write!(f, "tarball"),
            SnapshotType::Full => write!(f, "full"),
        }
    }
}

impl std::str::FromStr for SnapshotType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "git_stash" => Ok(SnapshotType::GitStash),
            "tarball" => Ok(SnapshotType::Tarball),
            "full" => Ok(SnapshotType::Full),
            other => Err(format!("unknown snapshot type: {}", other)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub notes: String,
    pub snapshot_type: SnapshotType,
    /// For `git_stash`, the ref name (e.g. `refs/forge/snapshots/<uuid>`).
    /// For `tarball` / `full`, the on-disk path of the archive.
    pub snapshot_path: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSnapshotPayload {
    pub workspace_id: Uuid,
    pub name: String,
    pub notes: String,
    pub snapshot_type: SnapshotType,
}