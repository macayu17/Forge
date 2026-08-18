use anyhow::Result;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use forge_shared::ipc::{
    FullStateData, IpcEvent, IpcMessage, IpcMessageBody, IpcRequest, IpcResponse,
};

use crate::account::AccountManager;
use crate::db::Database;
use crate::health::HealthMonitor;
use crate::pty::PtyManager;
use crate::session::SessionManager;
use crate::snapshot::SnapshotManager;
use crate::workspace::WorkspaceManager;

// ---------------------------------------------------------------------------
// Cross-platform IPC transport
// ---------------------------------------------------------------------------
//
// On Windows the daemon uses a named pipe (e.g. `\\.\pipe\forge-ipc-v1`).
// On macOS and Linux it uses a Unix domain socket (e.g. `/tmp/forge-ipc.sock`).
// The wire protocol is identical on both: newline-delimited JSON over a
// full-duplex stream.
//
// The platform-specific type is hidden behind a tiny `IpcStream` newtype
// that implements AsyncRead + AsyncWrite. The request handler is therefore
// platform-agnostic: it only ever talks to `IpcStream`.

/// A connected IPC client, abstracting over Windows named pipes and
/// Unix domain sockets.
pub struct IpcStream {
    inner: IpcStreamInner,
}

#[cfg(windows)]
enum IpcStreamInner {
    NamedPipe(tokio::net::windows::named_pipe::NamedPipeServer),
}

#[cfg(unix)]
enum IpcStreamInner {
    Unix(tokio::net::UnixStream),
}

impl AsyncRead for IpcStream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut().inner {
            #[cfg(windows)]
            IpcStreamInner::NamedPipe(ref mut s) => std::pin::Pin::new(s).poll_read(cx, buf),
            #[cfg(unix)]
            IpcStreamInner::Unix(ref mut s) => std::pin::Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for IpcStream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.get_mut().inner {
            #[cfg(windows)]
            IpcStreamInner::NamedPipe(ref mut s) => std::pin::Pin::new(s).poll_write(cx, buf),
            #[cfg(unix)]
            IpcStreamInner::Unix(ref mut s) => std::pin::Pin::new(s).poll_write(cx, buf),
        }
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut().inner {
            #[cfg(windows)]
            IpcStreamInner::NamedPipe(ref mut s) => std::pin::Pin::new(s).poll_flush(cx),
            #[cfg(unix)]
            IpcStreamInner::Unix(ref mut s) => std::pin::Pin::new(s).poll_flush(cx),
        }
    }
    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut().inner {
            #[cfg(windows)]
            IpcStreamInner::NamedPipe(ref mut s) => std::pin::Pin::new(s).poll_shutdown(cx),
            #[cfg(unix)]
            IpcStreamInner::Unix(ref mut s) => std::pin::Pin::new(s).poll_shutdown(cx),
        }
    }
}
/// A platform-specific listener that hands out `IpcStream` per connection.
pub struct IpcListener {
    inner: IpcListenerInner,
}

#[cfg(windows)]
struct IpcListenerInner {
    name: String,
    /// Cached instance for accept.
    current: tokio::net::windows::named_pipe::NamedPipeServer,
}

#[cfg(unix)]
struct IpcListenerInner {
    listener: tokio::net::UnixListener,
}

impl IpcListener {
    /// Create the platform listener and bind it to `addr`.
    pub async fn bind(addr: &str) -> Result<Self> {
        #[cfg(windows)]
        {
            use tokio::net::windows::named_pipe::ServerOptions;
            let current = ServerOptions::new()
                .first_pipe_instance(true)
                .create(addr)
                .map_err(anyhow::Error::from)?;
            Ok(Self {
                inner: IpcListenerInner {
                    name: addr.to_string(),
                    current,
                },
            })
        }
        #[cfg(unix)]
        {
            // Remove any stale socket file left over from a crashed
            // daemon. Failure to remove is non-fatal: the bind() will
            // surface a real error if the address is genuinely
            // unavailable.
            let _ = std::fs::remove_file(addr);
            let listener = tokio::net::UnixListener::bind(addr)
                .map_err(|e| anyhow::anyhow!("bind {}: {}", addr, e))?;
            // Tighten permissions so other users on a shared host
            // cannot read the user's terminal session output.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = std::fs::Permissions::from_mode(0o600);
                let _ = std::fs::set_permissions(addr, perms);
            }
            Ok(Self {
                inner: IpcListenerInner { listener },
            })
        }
    }

    /// Wait for one client connection and return the resulting stream.
    /// On Windows, also `disconnect()` the previous pipe instance and
    /// create a fresh one for the next accept.
    pub async fn accept(&mut self) -> Result<IpcStream> {
        #[cfg(windows)]
        {
            // Wait for the current instance to receive a client.
            self.inner.current.connect().await?;
            // Take the connected instance out and create a fresh
            // listener instance for the next accept.
            let connected = std::mem::replace(
                &mut self.inner.current,
                tokio::net::windows::named_pipe::ServerOptions::new()
                    .create(&self.inner.name)
                    .map_err(|e| {
                        anyhow::anyhow!("failed to recreate named pipe {}: {}", self.inner.name, e)
                    })?,
            );
            // The connected pipe must be `disconnect()`'d before the
            // next read otherwise Windows keeps it in a half-open
            // state. We do that at the call-site after the handler
            // returns; the caller drops the stream which closes the
            // handle and Windows handles the rest.
            Ok(IpcStream {
                inner: IpcStreamInner::NamedPipe(connected),
            })
        }
        #[cfg(unix)]
        {
            let (stream, _addr) = self.inner.listener.accept().await?;
            Ok(IpcStream {
                inner: IpcStreamInner::Unix(stream),
            })
        }
    }
}

pub struct IpcServer {
    db: Arc<Database>,
    workspace_manager: Arc<WorkspaceManager>,
    session_manager: Arc<SessionManager>,
    account_manager: Arc<AccountManager>,
    pty_manager: Arc<PtyManager>,
    snapshot_manager: Arc<SnapshotManager>,
    health: HealthMonitor,
    event_tx: broadcast::Sender<IpcEvent>,
    pipe_name: String,
    /// Fired by IpcRequest::DaemonShutdown (and any platform
    /// signal handler that calls request_shutdown). The run
    /// loop awaits this alongside the listener accept so the
    /// server can return cleanly without a forced process kill.
    /// A watch channel is used rather than a Notify so the
    /// signal survives the tokio::select polling: a
    /// notify_waiters call only wakes currently-registered
    /// waiters, and the select may be parked inside
    /// listener.accept when the signal fires. The watch
    /// keeps its current value and any subsequent
    /// shutdown_rx.changed await returns immediately.
    shutdown_tx: watch::Sender<bool>,
    shutdown_rx: watch::Receiver<bool>,
    /// Process start time captured in new(). Returned with
    /// every Pong reply so a client can detect a daemon
    /// restart between two pings.
    started_at_ms: u64,
    /// OAuth flow manager. Owned by the daemon so the
    /// callback server lives in the same process as the
    /// keychain. The IpcRequest::BeginOAuth handler
    /// delegates to it.
    oauth: Arc<crate::oauth::OAuthHandle>,
}

impl IpcServer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: Arc<Database>,
        workspace_manager: Arc<WorkspaceManager>,
        session_manager: Arc<SessionManager>,
        account_manager: Arc<AccountManager>,
        pty_manager: Arc<PtyManager>,
        snapshot_manager: Arc<SnapshotManager>,
        health: HealthMonitor,
        event_tx: broadcast::Sender<IpcEvent>,
        pipe_name: String,
        oauth: Arc<crate::oauth::OAuthHandle>,
    ) -> Self {
        let started_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        // The sender and receiver MUST come from a single
        // watch::channel call so they share state. Two separate
        // watch::channel(false) calls would create two independent
        // channels and the run loop's receiver would never see the
        // shutdown signal.
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        Self {
            db,
            workspace_manager,
            session_manager,
            account_manager,
            pty_manager,
            snapshot_manager,
            health,
            event_tx,
            pipe_name,
            shutdown_tx,
            shutdown_rx,
            started_at_ms,
            oauth,
        }
    }

    /// Return a handle the daemon main loop (or a platform signal
    /// handler) can use to ask the IPC server to stop accepting
    /// new connections and return from run(). The handle is
    /// cheap to clone and may be called multiple times.
    pub fn shutdown_handle(&self) -> ShutdownHandle {
        ShutdownHandle {
            tx: self.shutdown_tx.clone(),
        }
    }

    /// Process start time in milliseconds since UNIX epoch.
    /// Returned with every Pong reply.
    pub fn started_at_ms(&self) -> u64 {
        self.started_at_ms
    }

    pub async fn run(&self) -> Result<()> {
        let mut listener = IpcListener::bind(&self.pipe_name).await?;
        tracing::info!("Starting IPC server on {}", self.pipe_name);
        // A single receiver for the entire lifetime of the run
        // loop. Re-cloning on every select! iteration would
        // drop the previous receiver, which the watch would
        // interpret as a subscriber going away and could
        // miss a signal that fires between iterations.
        let mut shutdown_rx = self.shutdown_rx.clone();
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        tracing::info!("IPC server received shutdown signal; exiting");
                        return Ok(());
                    }
                }
                accept = listener.accept() => {
                    let mut stream = match accept {
                        Ok(s) => s,
                        Err(e) => {
                            tracing::error!("IPC accept failed: {}", e);
                            continue;
                        }
                    };

                    if let Err(e) = self.handle_connected(&mut stream).await {
                        tracing::error!("IPC connection failed: {}", e);
                    }
                }
            }
        }
    }

    /// Drive a single connected client. Reads newline-delimited JSON
    /// requests and writes back responses, interleaved with any events
    /// broadcast on the event channel. Reads and writes share the same
    /// stream.
    async fn handle_connected(&self, stream: &mut IpcStream) -> Result<()> {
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
                            .write_all(format!("{}\n", json).as_bytes())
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

            // No pending event. Read the next request line.
            line.clear();
            let mut scratch = [0u8; 256];
            let bytes_read: usize = loop {
                match stream.read(&mut scratch).await {
                    Ok(0) => break 0,
                    Ok(n) => {
                        let chunk = &scratch[..n];
                        if let Some(idx) = chunk.iter().position(|b| *b == b'\n') {
                            let take = idx + 1;
                            line.push_str(std::str::from_utf8(&chunk[..take]).unwrap_or(""));
                            break take;
                        } else {
                            line.push_str(std::str::from_utf8(chunk).unwrap_or(""));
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
                let response = self
                    .handle_request(
                        req,
                        &db,
                        &workspace_manager,
                        &session_manager,
                        &account_manager,
                        &pty_manager,
                        &self.snapshot_manager,
                        &self.health,
                    )
                    .await;

                let response_msg = IpcMessage {
                    id: msg.id,
                    body: IpcMessageBody::Response(response),
                };
                if let Ok(json) = serde_json::to_string(&response_msg) {
                    if stream
                        .write_all(format!("{}\n", json).as_bytes())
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

    #[allow(clippy::too_many_arguments)]
    async fn handle_request(
        &self,
        req: IpcRequest,
        _db: &Arc<Database>,
        workspace_manager: &Arc<WorkspaceManager>,
        session_manager: &Arc<SessionManager>,
        account_manager: &Arc<AccountManager>,
        pty_manager: &Arc<PtyManager>,
        snapshot_manager: &Arc<SnapshotManager>,
        health: &HealthMonitor,
    ) -> IpcResponse {
        match req {
            IpcRequest::GuiAttach => IpcResponse::Success,
            IpcRequest::GuiDetach => IpcResponse::Success,
            IpcRequest::DaemonPing => IpcResponse::Pong {
                started_at_ms: self.started_at_ms,
            },
            IpcRequest::DaemonShutdown => {
                // 1. Flush every active session's scrollback to disk
                //    so a subsequent start sees the latest output.
                let _ = session_manager.flush_active_scrollback().await;
                // 2. Stop every Running session. This kills the PTY
                //    child and marks the session Stopped in the DB,
                //    matching the kill semantics of `taskkill /F`.
                for (sid, _pid) in session_manager.running_sessions_with_pid().await {
                    let _ = session_manager.stop_session(sid).await;
                }
                // 3. Fire the shutdown signal so the run loop
                //    returns and main exits. The reply we are
                //    about to write is the very last thing the
                //    daemon sends on this connection; the watch
                //    channel holds the signal so the run loop sees
                //    it even if it is currently parked in
                //    listener.accept().
                let _ = self.shutdown_tx.send(true);
                IpcResponse::Success
            }
            IpcRequest::BeginOAuth { provider, label } => {
                match self.oauth.manager.begin(provider, label).await {
                    Ok(started) => IpcResponse::OAuthStarted {
                        auth_url: started.auth_url,
                        state: started.state,
                        callback_port: started.callback_port,
                    },
                    Err(e) => IpcResponse::Error {
                        message: format!("BeginOAuth failed: {}", e),
                    },
                }
            }
            IpcRequest::CompleteOAuth { state } => {
                // The OAuth manager parks the result of the
                // token exchange on the in-flight flow; this
                // call waits for that to land and then
                // persists the new account in the keychain.
                match self
                    .oauth
                    .manager
                    .complete(&state, _db, (**account_manager).credential_store())
                    .await
                {
                    Ok(summary) => IpcResponse::OAuthAccount(summary),
                    Err(e) => IpcResponse::Error {
                        message: format!("CompleteOAuth failed: {}", e),
                    },
                }
            }
            IpcRequest::CancelOAuth { state } => {
                self.oauth.manager.cancel(&state).await;
                IpcResponse::Success
            }

            IpcRequest::ListWorkspaces => match workspace_manager.list_workspaces().await {
                Ok(ws) => IpcResponse::Workspaces(ws),
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            },
            IpcRequest::GetWorkspace { workspace_id } => {
                match workspace_manager.get_workspace(workspace_id).await {
                    Ok(Some(ws)) => IpcResponse::Workspace(ws),
                    Ok(None) => IpcResponse::Error {
                        message: "Workspace not found".into(),
                    },
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::CreateWorkspace(payload) => {
                match workspace_manager.create_workspace(payload).await {
                    Ok(ws) => IpcResponse::Workspace(ws),
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::UpdateWorkspace {
                workspace_id,
                payload,
            } => {
                match workspace_manager
                    .update_workspace(workspace_id, payload)
                    .await
                {
                    Ok(ws) => IpcResponse::Workspace(ws),
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::DeleteWorkspace {
                workspace_id,
                force,
            } => {
                match workspace_manager
                    .delete_workspace(workspace_id, force)
                    .await
                {
                    Ok(_) => {
                        session_manager
                            .remove_workspace_sessions(workspace_id)
                            .await;
                        account_manager.delete_workspace_env(workspace_id);
                        IpcResponse::Success
                    }
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::ListSessions { workspace_id } => {
                let sessions = session_manager.list_sessions(workspace_id).await;
                IpcResponse::Sessions(sessions)
            }
            IpcRequest::CreateSession(payload) => {
                match session_manager.create_session(payload).await {
                    Ok(s) => IpcResponse::Session(s),
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::StartSession { session_id } => {
                match session_manager.start_session(session_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::FlushAllScrollbacks => {
                // Same code path the 30s periodic loop uses in main.rs.
                let flushed = session_manager.flush_active_scrollback().await;
                IpcResponse::FlushReport { flushed }
            }
            IpcRequest::StopSession { session_id } => {
                match session_manager.stop_session(session_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::RestartSession { session_id } => {
                match session_manager.restart_session(session_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::RenameSession {
                session_id,
                new_name,
            } => match session_manager.rename_session(session_id, new_name).await {
                Ok(_) => IpcResponse::Success,
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            },
            IpcRequest::DeleteSession { session_id } => {
                match session_manager.delete_session(session_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::SwitchAccount {
                session_id,
                account_id,
            } => match session_manager.switch_account(session_id, account_id).await {
                Ok(_) => IpcResponse::Success,
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            },
            IpcRequest::GetSessionState { session_id } => {
                match session_manager.get_session_state(session_id).await {
                    Some(state) => IpcResponse::SessionState(state),
                    None => IpcResponse::Error {
                        message: "Not found".to_string(),
                    },
                }
            }
            IpcRequest::PtyWrite { pty_id, data } => {
                match pty_manager.write(&pty_id, &data).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::PtyResize { pty_id, cols, rows } => {
                match pty_manager
                    .resize(&pty_id, crate::pty::PtySize { cols, rows })
                    .await
                {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::PtyGetScrollback { pty_id } => {
                match pty_manager.get_scrollback(&pty_id).await {
                    Ok(data) => IpcResponse::Scrollback { pty_id, data },
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::ListAccounts => match account_manager.list_accounts().await {
                Ok(accs) => IpcResponse::Accounts(accs),
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            },
            IpcRequest::AddAccount(payload) => {
                match account_manager
                    .add_account(payload.label, payload.provider, payload.api_key)
                    .await
                {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::DeleteAccount { account_id } => {
                match account_manager.delete_account(account_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::SaveLayout {
                workspace_id,
                layout,
            } => match workspace_manager.save_layout(workspace_id, layout).await {
                Ok(_) => IpcResponse::Success,
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            },
            IpcRequest::GetLayout { workspace_id } => {
                match workspace_manager.get_layout(workspace_id).await {
                    Ok(Some(layout)) => IpcResponse::Layout(layout.layout_json),
                    Ok(None) => IpcResponse::Layout(serde_json::Value::Null),
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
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
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            },
            IpcRequest::GetHealth => IpcResponse::Health(health.report()),
            IpcRequest::ListResourceSnapshots { session_id } => {
                IpcResponse::ResourceSnapshots(session_manager.list_resource_snapshots(session_id))
            }
            IpcRequest::GetSettings => {
                let settings = _db
                    .list_settings()
                    .await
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
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::ListSnapshots { workspace_id } => {
                match snapshot_manager.list_snapshots(workspace_id).await {
                    Ok(snaps) => IpcResponse::Snapshots(snaps),
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::GetSnapshot { snapshot_id } => {
                match snapshot_manager.get_snapshot(snapshot_id).await {
                    Ok(Some(snap)) => IpcResponse::Snapshot(snap),
                    Ok(None) => IpcResponse::Error {
                        message: "Snapshot not found".into(),
                    },
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::DeleteSnapshot { snapshot_id } => {
                match snapshot_manager.delete_snapshot(snapshot_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::RestoreSnapshot { snapshot_id } => {
                match snapshot_manager.restore_snapshot(snapshot_id).await {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::SetWorkspaceEnvVars { workspace_id, env } => {
                match account_manager.set_workspace_env(workspace_id, &env) {
                    Ok(_) => IpcResponse::Success,
                    Err(e) => IpcResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
            IpcRequest::GetWorkspaceEnvVars { workspace_id } => {
                IpcResponse::WorkspaceEnvVars(account_manager.get_workspace_env(workspace_id))
            }
        }
    }

    async fn get_full_state_inner(
        workspace_manager: &Arc<WorkspaceManager>,
        session_manager: &Arc<SessionManager>,
        account_manager: &Arc<AccountManager>,
    ) -> Result<FullStateData> {
        let workspaces = workspace_manager
            .list_workspaces()
            .await
            .unwrap_or_default();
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

// ---------------------------------------------------------------------------
// Unix-only smoke test for the new transport.
// ---------------------------------------------------------------------------
//
// On Linux/macOS the daemon must speak Unix domain sockets. This test
// spins up an `IpcListener` against a unique path under `/tmp`, dials
// it with a Tokio `UnixStream`, exchanges a single newline-delimited
// JSON message, and asserts the daemon-side decoded the request.
//
// The actual request handler is not exercised here (it requires a
// full daemon process); the test is intentionally narrow: the
// transport itself must work end-to-end.

#[cfg(all(test, unix))]
mod unix_transport_smoke {
    use super::*;
    use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
    use std::path::PathBuf;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;

    fn unique_path() -> PathBuf {
        let id = uuid::Uuid::new_v4();
        std::env::temp_dir().join(format!("forge-ipc-test-{}.sock", id))
    }

    #[tokio::test]
    async fn listener_accepts_one_client_and_exchanges_message() {
        let path = unique_path();
        let path_str = path.to_string_lossy().to_string();

        let mut listener = IpcListener::bind(&path_str)
            .await
            .expect("bind unix socket");

        // Client connects in the background.
        let client_path = path_str.clone();
        let client_handle = tokio::spawn(async move {
            let stream = UnixStream::connect(&client_path)
                .await
                .expect("client connect");
            let (reader, mut writer) = tokio::io::split(stream);
            let mut buf = BufReader::new(reader);
            let msg = IpcMessage {
                id: uuid::Uuid::new_v4(),
                body: IpcMessageBody::Request(IpcRequest::GuiAttach),
            };
            let json = serde_json::to_string(&msg).unwrap();
            writer
                .write_all(format!("{}\n", json).as_bytes())
                .await
                .expect("client write");
            drop(writer);
            let mut line = String::new();
            buf.read_line(&mut line).await.expect("client read");
            let parsed: IpcMessage = serde_json::from_str(&line).expect("client parse");
            parsed
        });

        let mut stream = listener.accept().await.expect("accept");
        // Just read the one message and echo back a Success response.
        use tokio::io::{AsyncReadExt, AsyncWriteExt as _};
        let mut scratch = [0u8; 4096];
        let n = stream.read(&mut scratch).await.expect("server read");
        assert!(n > 0, "server should have read a line");
        let line = std::str::from_utf8(&scratch[..n]).unwrap();
        let msg: IpcMessage = serde_json::from_str(line.trim_end()).expect("server parse");
        assert!(matches!(
            msg.body,
            IpcMessageBody::Request(IpcRequest::GuiAttach)
        ));

        let reply = IpcMessage {
            id: msg.id,
            body: IpcMessageBody::Response(IpcResponse::Success),
        };
        let json = serde_json::to_string(&reply).unwrap();
        stream
            .write_all(format!("{}\n", json).as_bytes())
            .await
            .expect("server write");
        stream.flush().await.ok();

        let received = client_handle.await.expect("client join");
        assert!(matches!(
            received.body,
            IpcMessageBody::Response(IpcResponse::Success)
        ));

        // Cleanup.
        let _ = std::fs::remove_file(&path);
    }
}

// ---------------------------------------------------------------------------
// Shutdown handle
// ---------------------------------------------------------------------------

/// Cheap cloneable handle to the IPC server's shutdown signal.
/// The daemon main loop holds one copy; another copy is owned by
/// the IPC request handler so `IpcRequest::DaemonShutdown` can
/// trigger a clean exit without a forced `taskkill` / `pkill`.
#[derive(Clone)]
pub struct ShutdownHandle {
    tx: watch::Sender<bool>,
}

impl ShutdownHandle {
    /// Ask the IPC server to stop accepting new connections and
    /// return from `run()`. Idempotent: calling it after the
    /// server has already stopped is a no-op.
    pub fn shutdown(&self) {
        // Ignore the error: it only means there are no
        // receivers left, which is fine (the run loop has
        // already exited).
        let _ = self.tx.send(true);
    }
}
