//! forge workspace ... — daemon-side workspace management.
//!
//! Pairs with forge init (which is purely a local-file scaffolder).
//! forge workspace create pushes a workspace config to the running
//! daemon so it shows up in forge workspaces and is queryable by the
//! GUI/TUI over IPC.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use forge_shared::types::workspace::CreateWorkspacePayload;

pub async fn create(
    renderer: &Renderer,
    name: String,
    root: String,
    provider: Option<ProviderType>,
) -> Result<()> {
    let payload = CreateWorkspacePayload {
        name,
        root_directory: root,
        icon: Some("\u{1F4C1}".into()),
        color: Some("#6366f1".into()),
        tags: Some(vec![]),
        description: None,
        default_provider: provider,
        default_account_id: None,
    };
    let resp = ipc_client::call(IpcRequest::CreateWorkspace(payload))
        .await
        .map_err(anyhow::Error::msg)?;
    match resp {
        IpcResponse::Workspace(ws) => {
            renderer.write_human(format!("created workspace {} ({})", ws.name, ws.id))?;
            renderer.write(&ws)?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}
