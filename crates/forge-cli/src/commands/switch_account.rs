//! `forge switch-account <session-id> <account-id>`

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};
use uuid::Uuid;

pub async fn run(renderer: &Renderer, session: Uuid, account: Uuid) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::SwitchAccount {
        session_id: session,
        account_id: account,
    })
    .await
    .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Success => {
            renderer.write_human(format!(
                "switched session {} to account {}",
                session, account
            ))?;
            renderer.write(&serde_json::json!({"session": session, "account": account}))?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}
