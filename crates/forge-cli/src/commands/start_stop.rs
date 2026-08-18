//! `forge start <session-id>` and `forge stop <session-id>`

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};
use uuid::Uuid;

pub async fn start(renderer: &Renderer, id: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::StartSession { session_id: id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Success => {
            renderer.write_human(format!("started session {}", id))?;
            renderer.write(&serde_json::json!({"started": id}))?;
            Ok(())
        }
        IpcResponse::Error { message } => {
            renderer.write_human(format!("start failed: {}", message))?;
            Err(anyhow::anyhow!(message))
        }
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

pub async fn stop(renderer: &Renderer, id: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::StopSession { session_id: id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Success => {
            renderer.write_human(format!("stopped session {}", id))?;
            renderer.write(&serde_json::json!({"stopped": id}))?;
            Ok(())
        }
        IpcResponse::Error { message } => {
            renderer.write_human(format!("stop failed: {}", message))?;
            Err(anyhow::anyhow!(message))
        }
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

pub async fn restart(renderer: &Renderer, id: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::RestartSession { session_id: id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Success => {
            renderer.write_human(format!("restarted session {}", id))?;
            renderer.write(&serde_json::json!({"restarted": id}))?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}
