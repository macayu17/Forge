//! `forge resources <session_id>` — list the most recent resource
//! snapshots (CPU%, memory bytes) for a session.
//!
//! Backed by `IpcRequest::ListResourceSnapshots`, which returns the
//! contents of the daemon in-memory ring buffer
//! (`SessionManager::RESOURCE_SNAPSHOT_RETENTION` samples, newest
//! first). The daemon populates the ring from a periodic monitor
//! task that polls every 10s; a session that has not been sampled
//! yet returns an empty list.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};
use uuid::Uuid;

pub async fn run(renderer: &Renderer, session_id: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::ListResourceSnapshots { session_id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::ResourceSnapshots(snaps) => {
            renderer.write(&snaps)?;
            if snaps.is_empty() {
                renderer.write_human(format!(
                    "no resource samples yet for session {}",
                    session_id
                ))?;
            } else {
                renderer.write_human(format!(
                    "{:<26}  {:<10}  {}",
                    "TIMESTAMP", "CPU%", "MEMORY (bytes)"
                ))?;
                for s in &snaps {
                    renderer.write_human(format!(
                        "{:<26}  {:<10.2}  {}",
                        s.timestamp.to_rfc3339(),
                        s.cpu_percent,
                        s.memory_bytes
                    ))?;
                }
            }
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}
