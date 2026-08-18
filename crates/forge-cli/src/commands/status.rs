//! `forge status` — print daemon health + workspace/session/account counts.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};

pub async fn run(renderer: &Renderer) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::GetFullState)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::FullState(f) => {
            let running = f
                .session_states
                .iter()
                .filter(|s| {
                    matches!(
                        s.status,
                        forge_shared::types::session::SessionStatus::Running
                    )
                })
                .count();
            renderer.write_human("forge daemon: connected".to_string())?;
            renderer.write_human(format!("workspaces:  {}", f.workspaces.len()))?;
            renderer.write_human(format!(
                "sessions:    {} ({} running)",
                f.sessions.len(),
                running
            ))?;
            renderer.write_human(format!("accounts:    {}", f.accounts.len()))?;
            renderer.write_human_blank()?;
            // Also emit structured data for the --json path.
            renderer.write(&serde_json::json!({
                "connected": true,
                "workspace_count": f.workspaces.len(),
                "session_count": f.sessions.len(),
                "running_count": running,
                "account_count": f.accounts.len(),
            }))?;
            Ok(())
        }
        IpcResponse::Error { message } => {
            renderer.write_human(format!("daemon error: {}", message))?;
            Err(anyhow::anyhow!(message))
        }
        other => {
            renderer.write_human(format!("unexpected response: {:?}", other))?;
            Err(anyhow::anyhow!("unexpected response from daemon"))
        }
    }
}
