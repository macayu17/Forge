use anyhow::Result;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::broadcast;
use uuid::Uuid;

use forge_shared::ipc::{
    FullStateData, IpcEvent, IpcMessage, IpcMessageBody, IpcRequest, IpcResponse,
};

use crate::account::AccountManager;
use crate::db::Database;
use crate::session::SessionManager;
use crate::snapshot::SnapshotManager;
use crate::workspace::WorkspaceManager;
use crate::pty::PtyManager;

pub struct IpcServer {
    db: Arc<Database>,
    workspace_manager: Arc<WorkspaceManager>,
    session_manager: Arc<SessionManager>,
    account_manager: Arc<AccountManager>,
    pty_manager: Arc<PtyManager>,
    snapshot_manager: Arc<SnapshotManager>,
    event_tx: broadcast::Sender<IpcEvent>,
    pipe_name: String,
}

impl IpcServer {
    pub fn new(
        db: Arc<Database>,
        workspace_manager: Arc<WorkspaceManager>,
        session_manager: Arc<SessionManager>,
        account_manager: Arc<AccountManager>,
        pty_manager: Arc<PtyManager>,
        snapshot_manager: Arc<SnapshotManager>,
        event_tx: broadcast::Sender<IpcEvent>,
        pipe_name: String,
    ) -> Self {
        Self {
            db,
            workspace_manager,
            session_manager,
            account_manager,
            pty_manager,
            snapshot_manager,
            event_tx,
            pipe_name,
        }
    }

    pub async fn run(&self) -> Result<()> {
        tracing::info!("Starting IPC server on {}", self.pipe_name);
        loop {
            // Create a fresh server pipe for each client. Reusing
            // the same `NamedPipeServer` across clients (calling
            // connect() -> read/write -> disconnect() -> connect()
            // again on the same instance) does NOT work reliably on
            // Windows: the second `connect()` resolves with stale
            // state and the next read returns 0 (EOF) before the new
            // client has written anything. Creating a new instance
            // per client avoids this entirely.
            //
            // If the previous listener is still being torn down,
            // CreateNamedPipe may fail with ERROR_PIPE_BUSY; in
            // that case we sleep briefly and retry.
            let mut listener = loop {
                match ServerOptions::new()
                    .first_pipe_instance(true)
                    .create(&self.pipe_name)
                {
                    Ok(l) => break l,
                    Err(e) => {
                        // 231 (PIPE_BUSY): previous instance still
                        // tearing down.
                        // 5 (EACCES): Windows occasionally refuses
                        // CreateNamedPipe under heavy concurrent
                        // load (e.g. test suite ramping up many
                        // daemons at once). Both are transient.
                        let code = e.raw_os_error();
                        if code == Some(231) || code == Some(5) {
                            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                            continue;
                        }
                        tracing::error!("Failed to create named pipe: {}", e);
                        return Err(anyhow::Error::from(e));
                    }
                }
            };

            // Wait for a client to connect.
            if let Err(e) = listener.connect().await {
                tracing::error!("IPC connect failed: {}", e);
                continue;
            }

            if let Err(e) = self.handle_connected(&mut listener).await {
                tracing::error!("IPC connection failed: {}", e);
            }

            // Disconnect and drop the listener to release the pipe
            // name for the next client.
            let _ = listener.disconnect();
            drop(listener);
        }
    }

    /// Drive a single connected client. Reads newline-delimited JSON
    /// requests and writes back responses, interleaved with any events
    /// broadcast on the event channel. Reads and writes share the same
    /// pipe handle.
    async fn handle_connected(&self, stream: &mut NamedPipeServer) -> Result<()> {
        let db = self.db.clone();
        let workspace_manager = self.workspace_manager.clone();
        let session_manager = self.session_manager.clone();
        let account_manager = self.account_manager.clone();
        let pty_manager = self.pty_manager.clone();
        let mut event_rx = self.event_tx.subscribe();

        let mut line = String::new();
        loop {
            // Drain any pending events first so a burst of events
            // does not starve reads. We do one pass per loop
            // iteration to keep latency fair between the two flows.
            match event_rx.try_recv() {
                Ok(event) => {
                    let msg = IpcMessage {
                        id: Uuid::new_v4(),
                        body: IpcMessageBody::Event(event),
                    };
                    if let Ok(json) = serde_json::to_string(&msg) {
                        if stream
                            .write_all(format!("{}
", json).as_bytes())
                            .await
                            .is_err()
                        {
                            return Ok(());
                        }
                        let _ = stream.flush().await;
                    }
                    continue;
                }
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(broadcast::error::TryRecvError::Empty) => {}
                Err(broadcast::error::TryRecvError::Closed) => {}
            }

            // No pending event. Read the next request line directly
            // from the stream. NamedPipeServer does not implement
            // AsyncBufRead, so we read into a scratch buffer until
            // we see a newline or EOF.
            line.clear();
            let mut scratch = [0u8; 256];
            let bytes_read: usize = loop {
                match stream.read(&mut scratch).await {
                    Ok(0) => break 0,
                    Ok(n) => {
                        let chunk = &scratch[..n];
                        if let Some(idx) = chunk.iter().position(|b| *b == b'\n') {
                            let take = idx + 1;
                            // line already contains no leftover; just append.
                            // SAFETY: we trust the ASCII wire protocol.
                            line.push_str(
                                std::str::from_utf8(&chunk[..take])
                                    .unwrap_or(""),
                            );
                            break take;
                        } else {
                            line.push_str(
                                std::str::from_utf8(chunk).unwrap_or(""),
                            );
                        }
                    }
                    Err(e) => {
                        tracing::debug!("IPC read error: {}", e);
                        return Ok(());
                    }
                }
            };
            if bytes_read == 0 {
                // EOF: client disconnected.
                return Ok(());
            }

            let msg: IpcMessage = match serde_json::from_str(&line) {
                Ok(m) => m,
                Err(e) => {
                    tracing::error!("Failed to parse IPC message: {}", e);
                    continue;
                }
            };

            if let IpcMessageBody::Request(req) = msg.body {
                tracing::debug!(?req, "incoming IPC request");
                let response = Self::handle_request(
                    req,
                    &db,
                    &workspace_manager,
                    &session_manager,
                    &account_manager,
                    &pty_manager,
                    &self.snapshot_manager,
                )
                .await;

                let response_msg = IpcMessage {
                    id: msg.id,
                    body: IpcMessageBody::Response(response),
                };
                if let Ok(json) = serde_json::to_string(&response_msg) {
                    if stream
                        .write_all(format!("{}
", json).as_bytes())
                        .await
                        .is_err()
                    {
                        return Ok(());
                    }
                    let _ = stream.flush().await;
                }
            }
        }
    }

    async fn handle_request(
        req: IpcRequest,
        _db: &Arc<Database>,
        workspace_manager: &Arc<WorkspaceManager>,
        session_manager: &Arc<SessionManager>,
        account_manager: &Arc<AccountManager>,
        pty_manager: &Arc<PtyManager>,
        snapshot_manager: &Arc<SnapshotManager>,
    ) -> IpcResponse {
        match req {
            IpcRequest::GuiAttach => IpcResponse::Success,
            IpcRequest::GuiDetach => IpcResponse::Success,
            IpcRequest::ListWorkspaces => {
                match workspace_manager.list_workspaces().await {
                    Ok(ws) => IpcResponse::Workspaces(ws),
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::GetWorkspace { workspace_id } => {
                match workspace_manager.get_workspace(workspace_id).await {
                    Ok(Some(ws)) => IpcResponse::Workspace(ws),
                    Ok(None) => IpcResponse::Error { message: "Workspace not found".into() },
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::CreateWorkspace(payload) => {
                match workspace_manager.create_workspace(payload).await {
                    Ok(ws) => IpcResponse::Workspace(ws),
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::UpdateWorkspace { workspace_id, payload } => {
                match workspace_manager.update_workspace(workspace_id, payload).await {
                    Ok(ws) => IpcResponse::Workspace(ws),
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::DeleteWorkspace { workspace_id, force } => {
                match workspace_manager.delete_workspace(workspace_id, force).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::ListSessions { workspace_id } => {
                let sessions = session_manager.list_sessions(workspace_id).await;
                IpcResponse::Sessions(sessions)
            }
            IpcRequest::CreateSession(payload) => {
                match session_manager.create_session(payload).await {
                    Ok(s) => IpcResponse::Session(s),
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::StartSession { session_id } => {
                match session_manager.start_session(session_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::StopSession { session_id } => {
                match session_manager.stop_session(session_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::RestartSession { session_id } => {
                match session_manager.restart_session(session_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::RenameSession { session_id, new_name } => {
                match session_manager.rename_session(session_id, new_name).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::SwitchAccount { session_id, account_id } => {
                match session_manager.switch_account(session_id, account_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::GetSessionState { session_id } => {
                match session_manager.get_session_state(session_id).await {
                    Some(state) => IpcResponse::SessionState(state),
                    None => IpcResponse::Error { message: "Not found".to_string() },
                }
            }
            IpcRequest::PtyWrite { pty_id, data } => {
                match pty_manager.write(&pty_id, &data).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::PtyResize { pty_id, cols, rows } => {
                match pty_manager
                    .resize(&pty_id, crate::pty::PtySize { cols, rows })
                    .await
                {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::PtyGetScrollback { pty_id } => {
                match pty_manager.get_scrollback(&pty_id).await {
                    Ok(data) => IpcResponse::Scrollback { pty_id, data },
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::ListAccounts => match account_manager.list_accounts().await {
                Ok(accs) => IpcResponse::Accounts(accs),
                Err(e) => IpcResponse::Error { message: e.to_string() },
            },
            IpcRequest::AddAccount(payload) => {
                match account_manager
                    .add_account(payload.label, payload.provider, payload.api_key)
                    .await
                {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::DeleteAccount { account_id } => {
                match account_manager.delete_account(account_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::SaveLayout { workspace_id, layout } => {
                match workspace_manager.save_layout(workspace_id, layout).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::GetLayout { workspace_id } => {
                match workspace_manager.get_layout(workspace_id).await {
                    Ok(Some(layout)) => IpcResponse::Layout(layout.layout_json),
                    Ok(None) => IpcResponse::Layout(serde_json::Value::Null),
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::GetFullState => match Self::get_full_state_inner(
                workspace_manager,
                session_manager,
                account_manager,
            )
            .await
            {
                Ok(data) => IpcResponse::FullState(data),
                Err(e) => IpcResponse::Error { message: e.to_string() },
            },
            IpcRequest::GetSettings => {
                let settings = _db.list_settings().await
                    .map(|v| serde_json::json!(v))
                    .unwrap_or(serde_json::json!([]));
                IpcResponse::Settings(settings)
            }
            IpcRequest::UpdateSettings { settings } => {
                let mut last_err: Option<String> = None;
                if let Some(obj) = settings.as_object() {
                    for (k, v) in obj {
                        if let Err(e) = _db.set_setting(k, v).await {
                            last_err = Some(e.to_string());
                        }
                    }
                }
                match last_err {
                    Some(e) => IpcResponse::Error { message: e },
                    None => IpcResponse::Success,
                }
            }
            IpcRequest::CreateSnapshot(payload) => {
                // Daemon stores metadata only. The caller passes in the
                // resolved `snapshot_path` (e.g. a git stash ref) so the
                // daemon does not need to spawn external processes.
                match snapshot_manager.create_snapshot(payload, None).await {
                    Ok(snap) => IpcResponse::Snapshot(snap),
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::ListSnapshots { workspace_id } => {
                match snapshot_manager.list_snapshots(workspace_id).await {
                    Ok(snaps) => IpcResponse::Snapshots(snaps),
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::GetSnapshot { snapshot_id } => {
                match snapshot_manager.get_snapshot(snapshot_id).await {
                    Ok(Some(snap)) => IpcResponse::Snapshot(snap),
                    Ok(None) => IpcResponse::Error {
                        message: "Snapshot not found".into(),
                    },
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
            IpcRequest::DeleteSnapshot { snapshot_id } => {
                match snapshot_manager.delete_snapshot(snapshot_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error { message: e.to_string() },
                }
            }
        }
    }

    async fn get_full_state_inner(
        workspace_manager: &Arc<WorkspaceManager>,
        session_manager: &Arc<SessionManager>,
        account_manager: &Arc<AccountManager>,
    ) -> Result<FullStateData> {
        let workspaces = workspace_manager.list_workspaces().await.unwrap_or_default();
        let mut sessions = Vec::new();
        let mut session_states = Vec::new();
        for ws in &workspaces {
            for s in session_manager.list_sessions(ws.id).await {
                sessions.push(s.clone());
                if let Some(st) = session_manager.get_session_state(s.id).await {
                    session_states.push(st);
                }
            }
        }
        let accounts = account_manager.list_accounts().await.unwrap_or_default();
        Ok(FullStateData {
            workspaces,
            sessions,
            session_states,
            accounts,
        })
    }
}
