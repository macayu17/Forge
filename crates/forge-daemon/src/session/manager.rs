use anyhow::{Context, Result};
use chrono::Utc;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use tokio::sync::{RwLock, broadcast};
use uuid::Uuid;

use forge_shared::ipc::IpcEvent;
use forge_shared::types::{
    provider::ProviderType,
    session::{CreateSessionPayload, ResourceSnapshot, SessionConfig, SessionState, SessionStatus},
};

use crate::account::AccountManager;
use crate::db::Database;
use crate::git::run_git;
use crate::provider::{self, AgentProvider};
use crate::pty::{PtyManager, PtySize};
use crate::session::output_processor::{OutputEvent, OutputProcessor};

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
    /// Directory holding per-session git worktrees (FR-GIT-02).
    /// Created lazily when the first worktree session is created.
    worktrees_dir: PathBuf,
    /// Recent resource snapshots (CPU/memory) for each session,
    /// newest-first. The mutex is short-held: we only push to the
    /// front, pop from the back past the retention cap, and clone
    /// the whole deque on read. No async lock is needed.
    resource_snapshots: Mutex<HashMap<Uuid, VecDeque<ResourceSnapshot>>>,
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
        let worktrees_dir = data_dir.join("worktrees");
        SessionManager {
            db,
            pty_manager,
            account_manager,
            providers,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            event_tx,
            scrollback_dir,
            worktrees_dir,
            resource_snapshots: Mutex::new(HashMap::new()),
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
        let state_map: HashMap<Uuid, SessionState> =
            all_states.into_iter().map(|s| (s.session_id, s)).collect();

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

        let session_id = Uuid::new_v4();

        // FR-GIT-02: an opt-in git worktree per session. When the
        // payload names a branch, create a worktree under the daemon
        // data dir and use it as the session working directory so
        // parallel sessions cannot step on each other's files.
        let worktree_dir = if let Some(branch) = payload
            .git_worktree
            .as_deref()
            .filter(|b| !b.trim().is_empty())
        {
            Some(
                self.create_worktree(&workspace.root_directory, branch, session_id)
                    .await?,
            )
        } else {
            None
        };

        let working_directory = worktree_dir.clone().unwrap_or_else(|| {
            payload
                .working_directory
                .unwrap_or_else(|| workspace.root_directory.clone())
        });

        let now = Utc::now();
        let config = SessionConfig {
            id: session_id,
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
            self.account_manager
                .get_credential_injection(account_id)
                .await?
        } else {
            None
        };

        // Build environment vars: workspace-level env first, then the
        // account credential (so a credential always wins over a
        // same-named workspace var).
        let mut env_vars: Vec<(String, String)> = self
            .account_manager
            .get_workspace_env(config.workspace_id)
            .into_iter()
            .collect();
        if let Some(ref cred) = credential {
            env_vars.retain(|(k, _)| k != &cred.key);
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
            let live = sessions.get(&session_id).context("Session not found")?;
            live.state.pty_id.clone()
        };

        let exit_code = if let Some(ref pty_id) = pty_id {
            // Flush scrollback to disk first so the next start_session
            // call can restore it. Best-effort: a flush failure is
            // logged but does not block the stop.
            let path = self.scrollback_path(session_id);
            if let Err(e) = std::fs::create_dir_all(&self.scrollback_dir) {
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
            if let Some(live) = sessions.get(&session_id)
                && (live.state.status == SessionStatus::Running
                    || live.state.status == SessionStatus::Idle)
            {
                drop(sessions);
                self.stop_session(session_id).await?;
            }
        }
        self.start_session(session_id).await?;
        Ok(())
    }

    /// Switch account for a session (stop, update account, restart).
    pub async fn switch_account(&self, session_id: Uuid, new_account_id: Uuid) -> Result<()> {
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

        let _ = self
            .db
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

    /// Delete a session and its persisted history. Stops the session
    /// first if it is running; removes the scrollback file, the
    /// in-memory entry, and the DB rows (session_states cascades).
    pub async fn delete_session(&self, session_id: Uuid) -> Result<()> {
        {
            let sessions = self.sessions.read().await;
            if !sessions.contains_key(&session_id) {
                anyhow::bail!("Session not found");
            }
        }

        // Best-effort stop; the session may already be stopped.
        let _ = self.stop_session(session_id).await;

        let scrollback = self.scrollback_path(session_id);
        if scrollback.exists()
            && let Err(e) = std::fs::remove_file(&scrollback)
        {
            crate::forge_log!(warn, "scrollback delete failed: {}", e);
        }

        // Tear down the session's git worktree, if it had one.
        {
            let sessions = self.sessions.read().await;
            if let Some(live) = sessions.get(&session_id)
                && live.config.git_worktree.is_some()
            {
                Self::remove_worktree(&live.config.working_directory);
            }
        }

        self.db.delete_session(session_id).await?;

        {
            let mut sessions = self.sessions.write().await;
            sessions.remove(&session_id);
        }
        self.resource_snapshots
            .lock()
            .expect("resource_snapshots mutex poisoned")
            .remove(&session_id);

        let _ = self
            .db
            .insert_event(&crate::db::ActivityEvent {
                id: Uuid::new_v4(),
                workspace_id: None,
                session_id: Some(session_id),
                event_type: "session_deleted".to_string(),
                payload_json: None,
                timestamp: Utc::now(),
            })
            .await;

        Ok(())
    }

    /// Drop the in-memory entries for every session in a workspace,
    /// stopping any that are still running. Called after a workspace
    /// is deleted (the DB rows are removed by the FK cascade).
    pub async fn remove_workspace_sessions(&self, workspace_id: Uuid) {
        let ids: Vec<Uuid> = {
            let sessions = self.sessions.read().await;
            sessions
                .values()
                .filter(|s| s.config.workspace_id == workspace_id)
                .map(|s| s.config.id)
                .collect()
        };
        for session_id in ids {
            let _ = self.stop_session(session_id).await;
            let scrollback = self.scrollback_path(session_id);
            if scrollback.exists() {
                let _ = std::fs::remove_file(&scrollback);
            }
            {
                let sessions = self.sessions.read().await;
                if let Some(live) = sessions.get(&session_id)
                    && live.config.git_worktree.is_some()
                {
                    Self::remove_worktree(&live.config.working_directory);
                }
            }
            self.sessions.write().await.remove(&session_id);
            self.resource_snapshots
                .lock()
                .expect("resource_snapshots mutex poisoned")
                .remove(&session_id);
        }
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

    /// Get the config for a session, if any.
    pub async fn get_session_config(&self, session_id: Uuid) -> Option<SessionConfig> {
        let sessions = self.sessions.read().await;
        sessions.get(&session_id).map(|s| s.config.clone())
    }

    // --- Git worktrees (FR-GIT-02/05) ---

    /// Create a git worktree for a session under the daemon data dir
    /// (`{data_dir}/worktrees/{session_id}`), on branch `branch`.
    /// Creates the branch if it does not exist yet. Errors if the
    /// workspace root is not a git repository or git is unavailable.
    async fn create_worktree(
        &self,
        workspace_root: &str,
        branch: &str,
        session_id: Uuid,
    ) -> Result<String> {
        let dir = self.worktrees_dir.join(session_id.to_string());
        std::fs::create_dir_all(&self.worktrees_dir).context("worktrees dir create failed")?;
        let dir_str = dir.to_string_lossy().to_string();

        // Try to create the branch alongside the worktree; if the
        // branch already exists, check it out into the worktree.
        let with_new_branch = run_git(workspace_root, &["worktree", "add", &dir_str, "-b", branch]);
        if with_new_branch.is_ok() {
            return Ok(dir_str);
        }
        run_git(workspace_root, &["worktree", "add", &dir_str, branch]).with_context(|| {
            format!(
                "git worktree add failed for branch '{}' (is {} a git repository?)",
                branch, workspace_root
            )
        })?;
        Ok(dir_str)
    }

    /// Remove a session's worktree. Resolves the parent repository
    /// from inside the worktree itself so this works even after the
    /// owning workspace row is gone. Best-effort: failures are logged.
    fn remove_worktree(worktree_dir: &str) {
        if !std::path::Path::new(worktree_dir).exists() {
            return;
        }
        // The common git dir lives in the main repository; its parent
        // is the repo root we must run `worktree remove` from.
        let repo_root = run_git(
            worktree_dir,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .ok()
        .and_then(|out| {
            std::path::PathBuf::from(out.trim())
                .parent()
                .map(|p| p.to_path_buf())
        });
        let removed = match repo_root {
            Some(root) => run_git(
                &root.to_string_lossy(),
                &["worktree", "remove", "--force", worktree_dir],
            )
            .is_ok(),
            None => false,
        };
        if !removed {
            crate::forge_log!(warn, "git worktree remove failed for {}", worktree_dir);
            let _ = std::fs::remove_dir_all(worktree_dir);
        }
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

                                if let Ok(Some(state)) = db.get_session_state(session_id).await {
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

    /// Number of resource snapshots retained per session before older samples are evicted.
    pub const RESOURCE_SNAPSHOT_RETENTION: usize = 60;

    /// Record a resource snapshot for a session. Snapshots are kept
    /// newest-first in a fixed-size ring (`RESOURCE_SNAPSHOT_RETENTION`).
    /// Callers are responsible for actually fetching the snapshot
    /// from the OS (see `crate::monitor::ResourceMonitor`).
    pub fn record_resource_snapshot(&self, snapshot: ResourceSnapshot) {
        let mut map = self
            .resource_snapshots
            .lock()
            .expect("resource_snapshots mutex poisoned");
        let entry = map
            .entry(snapshot.session_id)
            .or_insert_with(|| VecDeque::with_capacity(Self::RESOURCE_SNAPSHOT_RETENTION));
        entry.push_front(snapshot);
        while entry.len() > Self::RESOURCE_SNAPSHOT_RETENTION {
            entry.pop_back();
        }
    }

    /// Return the recorded resource snapshots for a session, newest
    /// first. Returns an empty vec if the session has no samples yet.
    pub fn list_resource_snapshots(&self, session_id: Uuid) -> Vec<ResourceSnapshot> {
        let map = self
            .resource_snapshots
            .lock()
            .expect("resource_snapshots mutex poisoned");
        map.get(&session_id)
            .map(|dq| dq.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Return `(session_id, pid)` pairs for sessions that are currently
    /// `Running` and have a known PTY pid. Used by the periodic resource
    /// monitor task in `main.rs` to poll process resource usage.
    pub async fn running_sessions_with_pid(&self) -> Vec<(Uuid, u32)> {
        let sessions = self.sessions.read().await;
        sessions
            .iter()
            .filter(|(_, live)| {
                matches!(live.state.status, SessionStatus::Running) && live.state.pid.is_some()
            })
            .filter_map(|(id, live)| live.state.pid.map(|pid| (*id, pid)))
            .collect()
    }
    /// Periodically flush active session scrollbacks to disk so that
    /// a hard crash between explicit stops does not lose recent output.
    /// Best-effort: flush failures are logged but do not block subsequent
    /// iterations. The same per-session path used by `stop_session` is
    /// reused here so the next `start_session` sees the latest content.
    /// Returns the number of active sessions whose scrollback was
    /// successfully flushed to disk. Best-effort: a flush failure is
    /// logged and the session is skipped, so the returned count
    /// reflects what was actually written.
    pub async fn flush_active_scrollback(&self) -> usize {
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
            return 0;
        }

        if let Err(e) = std::fs::create_dir_all(&self.scrollback_dir) {
            crate::forge_log!(warn, "scrollback dir create failed: {}", e);
            return 0;
        }

        let mut flushed = 0usize;
        for (session_id, pty_id) in active {
            let path = self.scrollback_path(session_id);
            match self
                .pty_manager
                .flush_scrollback_to_disk(&pty_id, &path)
                .await
            {
                Ok(()) => flushed += 1,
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
        flushed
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

            if let Some(ref pty_id) = pty_id
                && !self.pty_manager.is_alive(pty_id).await
            {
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn sample_snapshot(session_id: Uuid, cpu: f32, mem: u64) -> ResourceSnapshot {
        ResourceSnapshot {
            session_id,
            timestamp: Utc::now(),
            cpu_percent: cpu,
            memory_bytes: mem,
        }
    }

    #[test]
    fn record_then_list_round_trips_newest_first() {
        // Build a VecDeque-shaped ring manually because the
        // SessionManager constructor needs a DB. We only want
        // to assert ordering invariants of the ring here; the
        // SessionManager wiring is covered by the integration
        // tests in tests/session_smoke.rs.
        let session_id = Uuid::new_v4();
        let mut dq: VecDeque<ResourceSnapshot> = VecDeque::new();
        dq.push_front(sample_snapshot(session_id, 1.0, 100));
        dq.push_front(sample_snapshot(session_id, 2.0, 200));
        dq.push_front(sample_snapshot(session_id, 3.0, 300));
        let ordered: Vec<f32> = dq.iter().map(|s| s.cpu_percent).collect();
        assert_eq!(ordered, vec![3.0, 2.0, 1.0]);
    }

    #[test]
    fn ring_evicts_oldest_past_retention() {
        // 100 pushes into a 60-cap ring should leave the latest 60.
        let cap = 60usize;
        let mut dq: VecDeque<u32> = VecDeque::with_capacity(cap);
        for i in 0..100u32 {
            dq.push_front(i);
            while dq.len() > cap {
                dq.pop_back();
            }
        }
        assert_eq!(dq.len(), cap);
        let ordered: Vec<u32> = dq.iter().copied().collect();
        assert_eq!(ordered[0], 99);
        assert_eq!(*ordered.last().unwrap(), 40);
    }
}
