//! `forge flush` \u2014 force an immediate flush of every active session
//! scrollback buffer to disk. The daemon also does this every 30
//! seconds as part of its background loop, but explicit flushes are
//! useful before a planned restart or shutdown.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};

pub async fn run(renderer: &Renderer) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::FlushAllScrollbacks)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::FlushReport { flushed } => {
            renderer.write_human(format!(
                "flushed scrollback for {} active session{}",
                flushed,
                if flushed == 1 { "" } else { "s" }
            ))?;
            renderer.write(&serde_json::json!({"flushed": flushed}))?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}
