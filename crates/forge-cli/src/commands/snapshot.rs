//! `forge snapshot ...` — manage workspace snapshots via the daemon.
//!
//! Snapshots are metadata-only at the daemon level; the GUI/TUI is
//! responsible for creating the on-disk artifact (e.g. a git stash
//! ref) and passing the resolved path back to the daemon. From the
//! CLI we just call `CreateSnapshot` with no path, which is the
//! valid "metadata only" form.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::snapshot::{CreateSnapshotPayload, SnapshotType};
use uuid::Uuid;

pub async fn create(
    renderer: &Renderer,
    workspace_id: Uuid,
    name: String,
    notes: String,
    snapshot_type: SnapshotType,
) -> Result<()> {
    let payload = CreateSnapshotPayload {
        workspace_id,
        name,
        notes,
        snapshot_type,
    };
    let resp = ipc_client::call(IpcRequest::CreateSnapshot(payload))
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Snapshot(s) => {
            renderer.write_human(format!("created snapshot {} (id {})", s.name, s.id))?;
            renderer.write(&s)?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

pub async fn list(renderer: &Renderer, workspace_id: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::ListSnapshots { workspace_id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Snapshots(v) => {
            renderer.write(&serde_json::json!({
                "workspace_id": workspace_id,
                "snapshots": v,
            }))?;
            renderer.write_human("")?;
            renderer.write_human(format!(
                "{:<36}  {:<24}  {:<12}  {}",
                "ID", "NAME", "TYPE", "CREATED"
            ))?;
            for s in &v {
                renderer.write_human(format!(
                    "{:<36}  {:<24}  {:<12}  {}",
                    s.id,
                    s.name,
                    format!("{:?}", s.snapshot_type),
                    s.created_at.format("%Y-%m-%dT%H:%M:%SZ"),
                ))?;
            }
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

pub async fn get(renderer: &Renderer, snapshot_id: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::GetSnapshot { snapshot_id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Snapshot(s) => {
            renderer.write_human(format!("{} [{:?}]", s.name, s.snapshot_type))?;
            renderer.write(&s)?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

pub async fn delete(renderer: &Renderer, snapshot_id: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::DeleteSnapshot { snapshot_id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Success => {
            renderer.write_human(format!("deleted snapshot {}", snapshot_id))?;
            renderer.write(&serde_json::json!({"deleted": snapshot_id}))?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}
