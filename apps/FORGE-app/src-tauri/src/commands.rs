use forge_shared::ipc::{AddAccountPayload, IpcRequest, IpcResponse};
use forge_shared::ipc::transport::resolve_pipe_name;
use forge_shared::types::provider::ProviderType;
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
pub async fn rename_session(
    state: State<'_, AppState>,
    session_id: Uuid,
    new_name: String,
) -> Result<(), String> {
    let resp = send_request(
        state,
        IpcRequest::RenameSession {
            session_id,
            new_name,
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

#[tauri::command]
pub async fn delete_session(
    state: State<'_, AppState>,
    session_id: Uuid,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::DeleteSession { session_id }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn delete_workspace(
    state: State<'_, AppState>,
    workspace_id: Uuid,
    force: bool,
) -> Result<(), String> {
    let resp = send_request(
        state,
        IpcRequest::DeleteWorkspace {
            workspace_id,
            force,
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
/// Read the current application settings as a `serde_json::Value` object.
/// The daemon stores the settings as a key/value JSON blob in the `app_settings`
/// table; the frontend sees the whole object so it can render the form
/// fields it knows about and ignore the rest (forward-compatible: new
/// keys added by a future daemon version will not break an older client).
#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::GetSettings).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Settings(value) = r {
            Some(value)
        } else {
            None
        }
    })
}

/// Persist a partial settings object. The daemon merges the keys into the
/// existing `app_settings` table (insert-or-replace per key), so a
/// frontend can re-send its full state without worrying about clobbering
/// keys it does not know about: the backend is authoritative for any key
/// the frontend does not include in this call.
#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    settings: serde_json::Value,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::UpdateSettings { settings }).await?;
    match resp {
        IpcResponse::Success => Ok(()),
        IpcResponse::Error { message } => Err(message),
        other => Err(format!("unexpected response to UpdateSettings: {:?}", other)),
    }
}


/// Open a system browser to the OAuth `auth_url` returned by the
/// daemon, then drive the flow to completion and return the
/// newly-created `AccountSummary`. Used by the "Sign in with
/// Codex" / "Sign in with Claude" buttons in the GUI.
#[tauri::command]
pub async fn begin_oauth(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    provider: ProviderType,
    label: String,
) -> Result<serde_json::Value, String> {
    let resp = send_request(
        state,
        IpcRequest::BeginOAuth {
            provider,
            label: label.clone(),
        },
    )
    .await?;
    match resp {
        IpcResponse::OAuthStarted {
            auth_url,
            state: oauth_state,
            callback_port,
        } => {
            // Open the system browser so the user can complete
            // the sign-in. We use tauri-plugin-shell's `open`
            // which dispatches to the OS's default browser
            // (start, xdg-open, open). If the open fails we
            // surface the URL to the GUI as a fallback so the
            // user can copy-paste it manually.
            // ponytail: shell.open is deprecated for tauri-plugin-opener,
            // but that crate isn't in the offline cargo cache; swap when
            // crates.io is reachable.
            use tauri_plugin_shell::ShellExt;
            #[allow(deprecated)]
            if let Err(e) = app.shell().open(&auth_url, None) {
                log::warn!("shell.open({}) failed: {}", auth_url, e);
            }
            Ok(serde_json::json!({
                "auth_url": auth_url,
                "state": oauth_state,
                "callback_port": callback_port,
            }))
        }
        IpcResponse::Error { message } => Err(message),
        other => Err(format!("unexpected response to BeginOAuth: {:?}", other)),
    }
}

/// Wait for an in-flight OAuth flow to complete and return the
/// new `AccountSummary`. The GUI calls this after `begin_oauth`
/// and after the user has finished the browser-side sign-in.
#[tauri::command]
pub async fn complete_oauth(
    state: State<'_, AppState>,
    oauth_state: String,
) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::CompleteOAuth { state: oauth_state }).await?;
    match resp {
        IpcResponse::OAuthAccount(summary) => serde_json::to_value(summary).map_err(|e| e.to_string()),
        IpcResponse::Error { message } => Err(message),
        other => Err(format!("unexpected response to CompleteOAuth: {:?}", other)),
    }
}

/// Cancel an in-flight OAuth flow. Idempotent.
#[tauri::command]
pub async fn cancel_oauth(state: State<'_, AppState>, oauth_state: String) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::CancelOAuth { state: oauth_state }).await?;
    match resp {
        IpcResponse::Success => Ok(()),
        IpcResponse::Error { message } => Err(message),
        other => Err(format!("unexpected response to CancelOAuth: {:?}", other)),
    }
}

/// Probe whether a FORGE daemon is currently listening on the default
/// named pipe. Used by the UI to show a connection-status indicator.
#[tauri::command]
pub async fn is_daemon_running() -> Result<bool, String> {
    let pipe = resolve_pipe_name();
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

// --- Workspace env vars ---

#[tauri::command]
pub async fn get_workspace_env(
    state: State<'_, AppState>,
    workspace_id: Uuid,
) -> Result<std::collections::HashMap<String, String>, String> {
    let resp = send_request(state, IpcRequest::GetWorkspaceEnvVars { workspace_id }).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::WorkspaceEnvVars(env) = r {
            Some(env)
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn set_workspace_env(
    state: State<'_, AppState>,
    workspace_id: Uuid,
    env: std::collections::HashMap<String, String>,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::SetWorkspaceEnvVars { workspace_id, env }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

// --- Snapshots ---

#[tauri::command]
pub async fn create_snapshot(
    state: State<'_, AppState>,
    payload: forge_shared::types::snapshot::CreateSnapshotPayload,
) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::CreateSnapshot(payload)).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Snapshot(s) = r {
            serde_json::to_value(s).ok()
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn list_snapshots(
    state: State<'_, AppState>,
    workspace_id: Uuid,
) -> Result<serde_json::Value, String> {
    let resp = send_request(state, IpcRequest::ListSnapshots { workspace_id }).await?;
    unwrap_response(resp, |r| {
        if let IpcResponse::Snapshots(s) = r {
            serde_json::to_value(s).ok()
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn delete_snapshot(
    state: State<'_, AppState>,
    snapshot_id: Uuid,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::DeleteSnapshot { snapshot_id }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

#[tauri::command]
pub async fn restore_snapshot(
    state: State<'_, AppState>,
    snapshot_id: Uuid,
) -> Result<(), String> {
    let resp = send_request(state, IpcRequest::RestoreSnapshot { snapshot_id }).await?;
    unwrap_response(resp, |r| {
        if matches!(r, IpcResponse::Success) {
            Some(())
        } else {
            None
        }
    })
}

// --- Local machine helpers (no daemon round-trip) ---

#[derive(serde::Serialize)]
pub struct DetectedCli {
    pub name: String,
    pub binary: String,
    pub found: bool,
    pub path: Option<String>,
}

/// Detect the agent CLIs on PATH (FR-OB-01). Runs locally in the
/// Tauri process; used by the onboarding wizard.
#[tauri::command]
pub async fn detect_clis() -> Result<Vec<DetectedCli>, String> {
    let which = if cfg!(windows) { "where" } else { "which" };
    let detect = |name: &str, binary: &str| {
        let mut cmd = std::process::Command::new(which);
        cmd.arg(binary);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().ok();
        let path = out
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").to_string())
            .filter(|p| !p.is_empty());
        DetectedCli {
            name: name.to_string(),
            binary: binary.to_string(),
            found: path.is_some(),
            path,
        }
    };
    Ok(vec![
        detect("Claude Code", "claude"),
        detect("Codex CLI", "codex"),
        detect("Git", "git"),
    ])
}

/// Current git branch of a directory, or None when it is not inside
/// a git repository. Shown in the session header (FR-GIT-03).
#[tauri::command]
pub async fn git_branch(path: String) -> Result<Option<String>, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(["-C", &path, "rev-parse", "--abbrev-ref", "HEAD"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(o) if o.status.success() => {
            Ok(Some(String::from_utf8_lossy(&o.stdout).trim().to_string()))
        }
        _ => Ok(None),
    }
}
