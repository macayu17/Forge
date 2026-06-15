use forge_shared::ipc::{AddAccountPayload, IpcRequest, IpcResponse};
use forge_shared::types::session::CreateSessionPayload;
use forge_shared::types::workspace::CreateWorkspacePayload;
use tauri::State;
use uuid::Uuid;

use crate::AppState;
use crate::sidecar;

async fn send_request(state: State<'_, AppState>, req: IpcRequest) -> Result<IpcResponse, String> {
    log::info!("tauri command {:?}", req);
    // The IPC client is established asynchronously in the Tauri setup hook,
    // so a frontend `invoke` can fire before the connection lands. Wait up to
    // 10s for the client to appear, then fall through to the dispatch path.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        {
            let mut ipc_guard = state.ipc.lock().await;
            if let Some(ipc) = ipc_guard.as_mut() {
                return ipc.send_request(req).await.map_err(|e| e.to_string());
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err("Daemon disconnected".to_string());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

fn unwrap_response<T>(resp: IpcResponse, extract: impl Fn(IpcResponse) -> Option<T>) -> Result<T, String> {
    match resp {
        IpcResponse::Error { message } => Err(message),
        other => extract(other).ok_or_else(|| "Unexpected response type from daemon".to_string()),
    }
}

#[tauri::command]
pub async fn get_full_state(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::GetFullState).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::FullState(state) = r {
            serde_json::to_value(state).ok()
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn list_workspaces(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::ListWorkspaces).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Workspaces(ws) = r {
            serde_json::to_value(ws).ok()
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn create_workspace(
    state: State<'_, AppState>,
    payload: CreateWorkspacePayload,
) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::CreateWorkspace(payload)).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Workspace(ws) = r {
            serde_json::to_value(ws).ok()
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn list_sessions(
    state: State<'_, AppState>,
    workspace_id: Uuid,
) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::ListSessions { workspace_id }).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Sessions(s) = r {
            serde_json::to_value(s).ok()
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn create_session(
    state: State<'_, AppState>,
    payload: CreateSessionPayload,
) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::CreateSession(payload)).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Session(s) = r {
            serde_json::to_value(s).ok()
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn start_session(
    state: State<'_, AppState>,
    session_id: Uuid,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::StartSession { session_id }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn stop_session(
    state: State<'_, AppState>,
    session_id: Uuid,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::StopSession { session_id }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn restart_session(
    state: State<'_, AppState>,
    session_id: Uuid,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::RestartSession { session_id }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn pty_write(
    state: State<'_, AppState>,
    pty_id: String,
    data: Vec<u8>,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::PtyWrite { pty_id, data }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn pty_resize(
    state: State<'_, AppState>,
    pty_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    let resp = send_request(
        state,
        IpcRequest::PtyResize { pty_id, cols, rows },
    )
    .await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn pty_get_scrollback(
    state: State<'_, AppState>,
    pty_id: String,
) -> Result<Vec<u8>, String> {
    let resp = send_request(state, IpcRequest::PtyGetScrollback { pty_id }).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Scrollback { pty_id: _, data } = r {
            Some(data)
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn switch_account(
    state: State<'_, AppState>,
    session_id: Uuid,
    account_id: Uuid,
) -> Result<(), String> {
    let resp = send_request(
        state,
        IpcRequest::SwitchAccount {
            session_id,
            account_id,
        },
    )
    .await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

/// List all accounts. Returns the daemon's `AccountSummary` list, with
/// masked keys safe to render in the UI.
#[tauri::command]
pub async fn list_accounts(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::ListAccounts).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Accounts(accounts) = r {
            serde_json::to_value(accounts).ok()
        } else {
            None
        }
    })
}

/// Add a new account. The `api_key` is sent over IPC exactly once and
/// stored in the OS keychain by the daemon. The Tauri side never logs
/// or persists it.
#[tauri::command]
pub async fn add_account(
    state: State<'_, AppState>,
    payload: AddAccountPayload,
) -> Result<serde_json::Value, String> {
    log::info!(
        "add_account: label={} provider={:?}",
        payload.label,
        payload.provider
    );
    let resp = send_request(state, IpcRequest::AddAccount(payload)).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Accounts(accounts) = r {
            serde_json::to_value(accounts).ok()
        } else {
            None
        }
    })
}

/// Delete an account by id. Idempotent: deleting an unknown id is a
/// no-op on the daemon side, but we still surface a Success response.
#[tauri::command]
pub async fn delete_account(
    state: State<'_, AppState>,
    account_id: Uuid,
) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::DeleteAccount { account_id }).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Accounts(accounts) = r {
            serde_json::to_value(accounts).ok()
        } else {
            None
        }
    })
}

/// Probe whether a FORGE daemon is currently listening on the default
/// named pipe. Used by the UI to show a connection-status indicator.
#[tauri::command]
pub async fn is_daemon_running() -> Result<bool, String> {
    let pipe = std::env::var("FORGE_PIPE_NAME")
        .unwrap_or_else(|_| r"\\.\pipe\forge-ipc-v1".to_string());
    Ok(sidecar::pipe_is_listening_public(&pipe))
}

/// Persist the UI split-pane layout for a workspace. The shape of
/// `layout` is owned by the frontend (e.g. `react-resizable-panels`
/// per-panel sizes plus the active session id); the daemon just
/// stores it verbatim in the `layout_configs` table.
#[tauri::command]
pub async fn save_layout(
    state: State<'_, AppState>,
    workspace_id: Uuid,
    layout: serde_json::Value,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::SaveLayout { workspace_id, layout }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

/// Load the saved layout for a workspace, or `None` if there is no
/// saved layout yet.
#[tauri::command]
pub async fn get_layout(
    state: State<'_, AppState>,
    workspace_id: Uuid,
) -> Result<Option<serde_json::Value>, String> {
    let resp = send_request(state, IpcRequest::GetLayout { workspace_id }).await?;
    match resp {
        IpcResponse::Layout(v) if v.is_null() => Ok(None),
        IpcResponse::Layout(v) => Ok(Some(v)),
        IpcResponse::Error { message } => Err(message),
        _ => Err("Unexpected response type from daemon".to_string()),
    }
}
