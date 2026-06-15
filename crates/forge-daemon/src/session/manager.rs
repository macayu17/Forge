use anyhow::{Context, Result};
use chrono::Utc;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

use forge_shared::ipc::IpcEvent;
use forge_shared::types::{
    provider::ProviderType,
    session::{CreateSessionPayload, SessionConfig, SessionState, SessionStatus},
};

use crate::account::AccountManager;
use crate::db::Database;
use crate::session::output_processor::{OutputEvent, OutputProcessor};
use crate::provider::{self, AgentProvider};
use crate::pty::{PtyManager, PtySize};

/// Tracks a live session's runtime state (in-memory).
struct LiveSession {
    config: SessionConfig,
    state: SessionState,
    /// Receiver for PTY output, used for output processing (rate limit detection etc.)
    pty_output_rx: Option<broadcast::Receiver<Vec<u8>>>,
}

/// Manages session lifecycle (create, start, stop, restart, status tracking).
/// Coordinates between PTY manager and database.
pub struct SessionManager {
    db: Arc<Database>,
    pty_manager: Arc<PtyManager>,
    account_manager: Arc<AccountManager>,
    providers: HashMap<ProviderType, Box<dyn AgentProvider>>,
    /// Live session tracking (in-memory).
    sessions: Arc<RwLock<HashMap<Uuid, LiveSession>>>,
    /// Event broadcaster for session-level events (status changes, rate limits, etc.).
    event_tx: broadcast::Sender<IpcEvent>,
    /// Directory where scrollback snapshots are persisted across
    /// session stop/restart. Created lazily on first use.
    scrollback_dir: PathBuf,
}

impl SessionManager {
    pub fn new(
        db: Arc<Database>,
        pty_manager: Arc<PtyManager>,
        account_manager: Arc<AccountManager>,
        event_tx: broadcast::Sender<IpcEvent>,
        data_dir: PathBuf,
    ) -> Self {
        let providers = provider::create_provider_registry();
        let scrollback_dir = data_dir.join("scrollback");
        SessionManager {
            db,
            pty_manager,
            account_manager,
            providers,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            event_tx,
            scrollback_dir,
        }
    }

    /// Path on disk where this session's scrollback is persisted
    /// across stop/restart. Created lazily by callers.
    fn scrollback_path(&self, session_id: Uuid) -> PathBuf {
        self.scrollback_dir.join(format!("{}.bin", session_id))
    }

    /// Load sessions from database on startup.
    pub async fn load_from_db(&self) -> Result<()> {
        let all_sessions = self.db.list_all_sessions().await?;
        let all_states = self.db.list_session_states().await?;

        let mut sessions = self.sessions.write().await;
        let state_map: HashMap<Uuid, SessionState> = all_states
            .into_iter()
            .map(|s| (s.session_id, s))
            .collect();

        for config in all_sessions {
            let state = state_map.get(&config.id).cloned().unwrap_or(SessionState {
                session_id: config.id,
                status: SessionStatus::Stopped,
                pid: None,
                pty_id: None,
                scrollback_size: 0,
                last_exit_code: None,
                token_usage: None,
            });

            // Mark any previously-running sessions as Stopped (daemon restart recovery).
            let state = if state.status == SessionStatus::Running
                || state.status == SessionStatus::Idle
                || state.status == SessionStatus::Waiting
            {
                let mut s = state;
                s.status = SessionStatus::Stopped;
                s.pid = None;
                s.pty_id = None;
                let _ = self.db.upsert_session_state(&s).await;
                s
            } else {
                state
            };

            sessions.insert(
                config.id,
                LiveSession {
                    config,
                    state,
                    pty_output_rx: None,
                },
            );
        }

        Ok(())
    }

    /// Create a new session (does not start it).
    pub async fn create_session(&self, payload: CreateSessionPayload) -> Result<SessionConfig> {
        let workspace = self
            .db
            .get_workspace(payload.workspace_id)
            .await?
            .context("Workspace not found")?;

        let provider_type = payload.provider;
        let provider = self
            .providers
            .get(&provider_type)
            .context(format!("Unsupported provider: {:?}", provider_type))?;

        let command = payload
            .command
            .unwrap_or_else(|| provider.default_command().to_string());
        let args = payload.args.unwrap_or_default();
        let working_directory = payload
            .working_directory
            .unwrap_or_else(|| workspace.root_directory.clone());

        let now = Utc::now();
        let config = SessionConfig {
            id: Uuid::new_v4(),
            workspace_id: payload.workspace_id,
            name: payload.name,
            provider: provider_type,
            account_id: payload.account_id,
            command,
            args,
            working_directory,
            git_worktree: payload.git_worktree,
            pinned: payload.pinned.unwrap_or(false),
            created_at: now,
            last_active_at: Some(now),
        };

        self.db.insert_session(&config).await?;
        let initial_state = SessionState {
            session_id: config.id,
            status: SessionStatus::Stopped,
            pid: None,
            pty_id: None,
            scrollback_size: 0,
            last_exit_code: None,
            token_usage: None,
        };
        self.db.upsert_session_state(&initial_state).await?;

        let mut sessions = self.sessions.write().await;
        sessions.insert(
            config.id,
            LiveSession {
                config: config.clone(),
                state: initial_state,
                pty_output_rx: None,
            },
        );

        let _ = self.event_tx.send(IpcEvent::SessionStatusChanged {
            session_id: config.id,
            status: SessionStatus::Stopped,
        });

        Ok(config)
    }

    /// Start a session: spawn the underlying PTY process.
    pub async fn start_session(&self, session_id: Uuid) -> Result<()> {
        let config = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&session_id)
                .context("Session not found")?
                .config
                .clone()
        };

        // Resolve credential
        let credential = if let Some(account_id) = config.account_id {
            self.account_manager.get_credential_injection(account_id).await?
        } else {
            None
        };

        // Build environment vars
        let mut env_vars: Vec<(String, String)> = Vec::new();
        if let Some(ref cred) = credential {
            env_vars.push((cred.key.clone(), cred.value.clone()));
        }

        let (pty_id, output_rx) = self
            .pty_manager
            .spawn(
                &config.command,
                &config.args,
                env_vars,
                &config.working_directory,
                PtySize::default(),
            )
            .await?;

        let pid = self.pty_manager.get_pid(&pty_id).await;

        // Restore any prior scrollback that was persisted to disk
        // when the session was last stopped. The frontend will read
        // it via PtyGetScrollback as soon as it attaches.
        let scrollback_path = self.scrollback_path(session_id);
        let restored_bytes = self
            .pty_manager
            .restore_scrollback_from_disk(&pty_id, &scrollback_path)
            .await
            .unwrap_or(0);

        let now = Utc::now();
        let new_state = SessionState {
            session_id,
            status: SessionStatus::Running,
            pid,
            pty_id: Some(pty_id.clone()),
            scrollback_size: restored_bytes as u64,
            last_exit_code: None,
            token_usage: None,
        };

        self.db.upsert_session_state(&new_state).await?;

        {
            let mut sessions = self.sessions.write().await;
            if let Some(live) = sessions.get_mut(&session_id) {
                live.state = new_state.clone();
                live.config.last_active_at = Some(now);
                live.pty_output_rx = Some(output_rx);
            }
        }

        let _ = self.event_tx.send(IpcEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Running,
        });

        self.spawn_output_monitor(session_id, pty_id).await;

        Ok(())
    }

    /// Stop a running session.
    pub async fn stop_session(&self, session_id: Uuid) -> Result<()> {
        let pty_id = {
            let sessions = self.sessions.read().await;
            let live = sessions
                .get(&session_id)
                .context("Session not found")?;
            live.state.pty_id.clone()
        };

        let exit_code = if let Some(ref pty_id) = pty_id {
            // Flush scrollback to disk first so the next start_session
            // call can restore it. Best-effort: a flush failure is
            // logged but does not block the stop.
            let path = self.scrollback_path(session_id);
            if let Err(e) =
                std::fs::create_dir_all(&self.scrollback_dir)
            {
                crate::forge_log!(warn, "scrollback dir create failed: {}", e);
            } else if let Err(e) = self
                .pty_manager
                .flush_scrollback_to_disk(pty_id, &path)
                .await
            {
                crate::forge_log!(warn, "scrollback flush failed: {}", e);
            }
            self.pty_manager.kill(pty_id).await?
        } else {
            None
        };

        let new_state = SessionState {
            session_id,
            status: SessionStatus::Stopped,
            pid: None,
            pty_id: None,
            scrollback_size: 0,
            last_exit_code: exit_code,
            token_usage: None,
        };

        self.db.upsert_session_state(&new_state).await?;

        {
            let mut sessions = self.sessions.write().await;
            if let Some(live) = sessions.get_mut(&session_id) {
                live.state = new_state;
                live.pty_output_rx = None;
            }
        }

        let _ = self.event_tx.send(IpcEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Stopped,
        });
        let _ = self.event_tx.send(IpcEvent::SessionStopped {
            session_id,
            exit_code,
        });

        Ok(())
    }

    /// Restart a session (stop then start).
    pub async fn restart_session(&self, session_id: Uuid) -> Result<()> {
        {
            let sessions = self.sessions.read().await;
            if let Some(live) = sessions.get(&session_id) {
                if live.state.status == SessionStatus::Running
                    || live.state.status == SessionStatus::Idle
                {
                    drop(sessions);
                    self.stop_session(session_id).await?;
                }
            }
        }
        self.start_session(session_id).await?;
        Ok(())
    }

    /// Switch account for a session (stop, update account, restart).
    pub async fn switch_account(
        &self,
        session_id: Uuid,
        new_account_id: Uuid,
    ) -> Result<()> {
        self.stop_session(session_id).await.ok();

        {
            let mut sessions = self.sessions.write().await;
            if let Some(live) = sessions.get_mut(&session_id) {
                live.config.account_id = Some(new_account_id);
            }
        }

        {
            let sessions = self.sessions.read().await;
            if let Some(live) = sessions.get(&session_id) {
                self.db.update_session(&live.config).await?;
            }
        }

        self.account_manager
            .update_last_used(new_account_id)
            .await?;

        self.start_session(session_id).await?;

        let _ = self.db
            .insert_event(&crate::db::ActivityEvent {
                id: Uuid::new_v4(),
                workspace_id: None,
                session_id: Some(session_id),
                event_type: "account_switched".to_string(),
                payload_json: Some(serde_json::json!({ "account_id": new_account_id }).to_string()),
                timestamp: Utc::now(),
            })
            .await;

        Ok(())
    }

    /// Rename a session.
    pub async fn rename_session(&self, session_id: Uuid, new_name: String) -> Result<()> {
        {
            let mut sessions = self.sessions.write().await;
            if let Some(live) = sessions.get_mut(&session_id) {
                live.config.name = new_name.clone();
            }
        }
        let sessions_read = self.sessions.read().await;
        if let Some(live) = sessions_read.get(&session_id) {
            self.db.update_session(&live.config).await?;
        }
        Ok(())
    }

    /// List all sessions for a workspace.
    pub async fn list_sessions(&self, workspace_id: Uuid) -> Vec<SessionConfig> {
        let sessions = self.sessions.read().await;
        sessions
            .values()
            .filter(|s| s.config.workspace_id == workspace_id)
            .map(|s| s.config.clone())
            .collect()
    }

    /// Get the in-memory state for a session, if any.
    pub async fn get_session_state(&self, session_id: Uuid) -> Option<SessionState> {
        let sessions = self.sessions.read().await;
        sessions.get(&session_id).map(|s| s.state.clone())
    }

    /// Spawn a background task that monitors PTY output for rate-limit
    /// and token-usage signals. Uses [`OutputProcessor`] for the pure
    /// pattern-matching logic so it can be tested in isolation.
    async fn spawn_output_monitor(&self, session_id: Uuid, pty_id: String) {
        // Build the processor from the provider's patterns. The
        // processor owns the pattern strings so the provider borrow is
        // released before we subscribe to the PTY output stream.
        let mut processor = {
            let sessions = self.sessions.read().await;
            let live = match sessions.get(&session_id) {
                Some(l) => l,
                None => return,
            };
            match self.providers.get(&live.config.provider) {
                Some(provider) => OutputProcessor::new(
                    provider.rate_limit_patterns(),
                    provider.token_usage_patterns(),
                ),
                None => return,
            }
        };

        // Nothing to do if the processor has no patterns to match.
        // Avoid spinning up a no-op task.
        if processor.is_empty() {
            return;
        }

        let pty_manager = self.pty_manager.clone();
        let mut output_rx = match pty_manager.subscribe(&pty_id).await {
            Ok(rx) => rx,
            Err(_) => return,
        };

        let sessions_arc = self.sessions.clone();
        let db = self.db.clone();
        let event_tx = self.event_tx.clone();

        tokio::spawn(async move {
            loop {
                match output_rx.recv().await {
                    Ok(data) => {
                        match processor.process(&data) {
                            OutputEvent::RateLimitMatched(pattern) => {
                                tracing::warn!(
                                    session_id = %session_id,
                                    pattern = %pattern,
                                    "Rate limit pattern detected"
                                );

                                {
                                    let mut sessions_write = sessions_arc.write().await;
                                    if let Some(live) = sessions_write.get_mut(&session_id) {
                                        live.state.status = SessionStatus::RateLimited;
                                    }
                                }

                                if let Ok(Some(state)) =
                                    db.get_session_state(session_id).await
                                {
                                    let mut updated = state;
                                    updated.status = SessionStatus::RateLimited;
                                    let _ = db.upsert_session_state(&updated).await;
                                }

                                let _ = event_tx.send(IpcEvent::RateLimitDetected {
                                    session_id,
                                    matched_pattern: pattern,
                                });

                                let _ = event_tx.send(IpcEvent::SessionStatusChanged {
                                    session_id,
                                    status: SessionStatus::RateLimited,
                                });

                                // Rate-limit is sticky: stop the monitor.
                                break;
                            }
                            OutputEvent::TokenUsage { label, count } => {
                                let _ = event_tx.send(IpcEvent::TokenUsageUpdated {
                                    session_id,
                                    label,
                                    count,
                                });
                            }
                            OutputEvent::None => {}
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                }
            }
        });
    }

    /// Check for sessions whose PTY process has exited and update their status.
    /// Periodically flush active session scrollbacks to disk so that
    /// a hard crash between explicit stops does not lose recent output.
    /// Best-effort: flush failures are logged but do not block subsequent
    /// iterations. The same per-session path used by `stop_session` is
    /// reused here so the next `start_session` sees the latest content.
    pub async fn flush_active_scrollback(&self) {
        let active: Vec<(Uuid, String)> = {
            let sessions = self.sessions.read().await;
            sessions
                .values()
                .filter(|s| {
                    matches!(
                        s.state.status,
                        SessionStatus::Running
                            | SessionStatus::Idle
                            | SessionStatus::Waiting
                            | SessionStatus::RateLimited
                    )
                })
                .filter_map(|s| {
                    s.state
                        .pty_id
                        .as_ref()
                        .map(|pty| (s.config.id, pty.clone()))
                })
                .collect()
        };

        if active.is_empty() {
            return;
        }

        if let Err(e) = std::fs::create_dir_all(&self.scrollback_dir) {
            crate::forge_log!(warn, "scrollback dir create failed: {}", e);
            return;
        }

        for (session_id, pty_id) in active {
            let path = self.scrollback_path(session_id);
            match self.pty_manager.flush_scrollback_to_disk(&pty_id, &path).await {
                Ok(()) => {}
                Err(e) => {
                    crate::forge_log!(
                        warn,
                        "scrollback flush failed for session {}: {}",
                        session_id,
                        e
                    );
                }
            }
        }
    }

    pub async fn check_exited_sessions(&self) {
        let session_ids: Vec<Uuid> = {
            let sessions = self.sessions.read().await;
            sessions
                .values()
                .filter(|s| {
                    s.state.status == SessionStatus::Running
                        || s.state.status == SessionStatus::Idle
                })
                .map(|s| s.config.id)
                .collect()
        };

        for session_id in session_ids {
            let pty_id = {
                let sessions = self.sessions.read().await;
                sessions
                    .get(&session_id)
                    .and_then(|s| s.state.pty_id.clone())
            };

            if let Some(ref pty_id) = pty_id {
                if !self.pty_manager.is_alive(pty_id).await {
                    let mut sessions = self.sessions.write().await;
                    if let Some(live) = sessions.get_mut(&session_id) {
                        live.state.status = SessionStatus::Stopped;
                        live.state.pid = None;
                        let _ = self.db.upsert_session_state(&live.state).await;

                        let _ = self.event_tx.send(IpcEvent::SessionStatusChanged {
                            session_id,
                            status: SessionStatus::Stopped,
                        });
                        let _ = self.event_tx.send(IpcEvent::SessionStopped {
                            session_id,
                            exit_code: live.state.last_exit_code,
                        });
                    }
                }
            }
        }
    }
}