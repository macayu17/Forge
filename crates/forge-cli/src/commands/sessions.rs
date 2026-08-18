//! `forge sessions` — list all sessions across all workspaces.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::session::SessionStatus;

pub async fn run(renderer: &Renderer) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::GetFullState)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let full = match resp {
        IpcResponse::FullState(f) => f,
        IpcResponse::Error { message } => return Err(anyhow::anyhow!(message)),
        _ => return Err(anyhow::anyhow!("unexpected response")),
    };

    // Build a workspace name lookup.
    let ws_name: std::collections::HashMap<_, _> = full
        .workspaces
        .iter()
        .map(|w| (w.id, w.name.clone()))
        .collect();

    let state_of: std::collections::HashMap<_, _> = full
        .session_states
        .into_iter()
        .map(|s| (s.session_id, s))
        .collect();

    // --json: emit a structured array.
    renderer.write(&serde_json::json!({
        "sessions": full.sessions.iter().map(|s| {
            let st = state_of.get(&s.id);
            serde_json::json!({
                "id": s.id,
                "name": s.name,
                "workspace": ws_name.get(&s.workspace_id).cloned().unwrap_or_default(),
                "provider": s.provider,
                "command": s.command,
                "status": st.map(|s| format!("{:?}", s.status)).unwrap_or_else(|| "Unknown".to_string()),
            })
        }).collect::<Vec<_>>()
    }))?;

    // Human table.
    renderer.write_human("")?;
    renderer.write_human(format!(
        "{:<36}  {:<24}  {:<10}  {:<10}  {}",
        "ID", "NAME", "PROVIDER", "STATUS", "WORKSPACE"
    ))?;
    for s in &full.sessions {
        let st = state_of.get(&s.id);
        let status = st
            .map(|s| match s.status {
                SessionStatus::Running => "Running",
                SessionStatus::Idle => "Idle",
                SessionStatus::Waiting => "Waiting",
                SessionStatus::RateLimited => "RateLimited",
                SessionStatus::Stopped => "Stopped",
                SessionStatus::Error => "Error",
                SessionStatus::Suspended => "Suspended",
            })
            .unwrap_or("Unknown");
        renderer.write_human(format!(
            "{:<36}  {:<24}  {:<10}  {:<10}  {}",
            s.id.to_string(),
            s.name,
            format!("{:?}", s.provider),
            status,
            ws_name.get(&s.workspace_id).cloned().unwrap_or_default(),
        ))?;
    }
    Ok(())
}
