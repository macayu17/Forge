use serde::{Deserialize, Serialize};

pub mod transport;
use uuid::Uuid;

use crate::types::{
    account::AccountSummary,
    provider::ProviderType,
    session::{CreateSessionPayload, ResourceSnapshot, SessionConfig, SessionState, SessionStatus},
    snapshot::{CreateSnapshotPayload, WorkspaceSnapshot},
    workspace::{CreateWorkspacePayload, WorkspaceConfig},
};

// ---------------------------------------------------------------------------
// Request
// ---------------------------------------------------------------------------

/// All requests from GUI/TUI clients to the daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum IpcRequest {
    // -- Connection lifecycle --
    GuiAttach,
    GuiDetach,

    // -- Workspaces --
    ListWorkspaces,
    CreateWorkspace(CreateWorkspacePayload),
    DeleteWorkspace {
        workspace_id: Uuid,
        force: bool,
    },
    GetWorkspace {
        workspace_id: Uuid,
    },
    UpdateWorkspace {
        workspace_id: Uuid,
        payload: CreateWorkspacePayload,
    },

    // -- Sessions --
    ListSessions {
        workspace_id: Uuid,
    },
    CreateSession(CreateSessionPayload),
    StartSession {
        session_id: Uuid,
    },
    StopSession {
        session_id: Uuid,
    },
    RestartSession {
        session_id: Uuid,
    },
    RenameSession {
        session_id: Uuid,
        new_name: String,
    },
    /// Delete a session and its persisted history (state row and
    /// scrollback file). A running session is stopped first.
    DeleteSession {
        session_id: Uuid,
    },
    SwitchAccount {
        session_id: Uuid,
        account_id: Uuid,
    },
    GetSessionState {
        session_id: Uuid,
    },

    // -- PTY I/O --
    PtyWrite {
        pty_id: String,
        data: Vec<u8>,
    },
    PtyResize {
        pty_id: String,
        cols: u16,
        rows: u16,
    },
    PtyGetScrollback {
        pty_id: String,
    },

    // -- Accounts --
    ListAccounts,
    AddAccount(AddAccountPayload),
    DeleteAccount {
        account_id: Uuid,
    },

    // -- Scrollback --
    /// Force an immediate flush of every active session scrollback
    /// buffer to disk. The daemon also does this every 30 seconds as
    /// part of its background loop, but GUI/TUI clients can use this
    /// to guarantee a flush before a planned restart or shutdown.
    FlushAllScrollbacks,

    // -- Global --
    /// Query the daemon current health status. Returns a
    /// `HealthReport` containing the latest `DaemonHealthStatus`
    /// plus the timestamp of the most recent health tick.
    GetHealth,
    GetFullState,
    GetSettings,
    UpdateSettings {
        settings: serde_json::Value,
    },
    // -- Layout persistence --
    SaveLayout {
        workspace_id: Uuid,
        layout: serde_json::Value,
    },
    GetLayout {
        workspace_id: Uuid,
    },

    // -- Resource monitoring --
    /// Return the most recent resource snapshots for a session,
    /// newest first. The daemon keeps an in-memory ring of the last
    /// RESOURCE_SNAPSHOT_RETENTION samples per session (see
    /// SessionManager::record_resource_snapshot). A session with
    /// no recorded samples returns an empty list.
    ListResourceSnapshots {
        session_id: Uuid,
    },

    // -- Workspace env vars --
    /// Replace the per-workspace environment variables. The map is
    /// stored as one encrypted blob in the OS keychain (never in
    /// SQLite) and injected into every PTY spawned for sessions of
    /// this workspace. An empty map deletes the entry.
    SetWorkspaceEnvVars {
        workspace_id: Uuid,
        env: std::collections::HashMap<String, String>,
    },
    /// Read the per-workspace environment variables for editing.
    GetWorkspaceEnvVars {
        workspace_id: Uuid,
    },

    // -- Snapshots --
    CreateSnapshot(CreateSnapshotPayload),
    /// Restore the workspace file state recorded by a `GitStash`
    /// snapshot: tracked files are reset to HEAD, then the stash
    /// ref is applied. Errors if the snapshot has no artifact or
    /// the workspace root is not a git repository.
    RestoreSnapshot {
        snapshot_id: Uuid,
    },
    ListSnapshots {
        workspace_id: Uuid,
    },
    GetSnapshot {
        snapshot_id: Uuid,
    },
    DeleteSnapshot {
        snapshot_id: Uuid,
    },

    // -- Daemon lifecycle --
    /// Liveness probe. The daemon replies with a Pong response.
    /// Used by the CLI / GUI / TUI before issuing a DaemonShutdown
    /// to confirm the pipe is still alive and the reply is current.
    DaemonPing,
    /// Ask the daemon to flush state and exit cleanly. The daemon
    /// replies with Success *before* the IPC server shuts down; the
    /// TCP / named-pipe connection may then close on the daemon side,
    /// which the client treats as the daemon having actually stopped.
    /// Sessions that are still Running are stopped first (PTY kill
    /// and scrollback flush) so a subsequent forge daemon start does
    /// not see a half-cleaned data dir.
    DaemonShutdown,

    // -- OAuth --
    /// Start a new OAuth authorization flow for the given provider.
    /// The daemon binds a local HTTP server on a random free port
    /// (127.0.0.1) to receive the provider's redirect callback,
    /// generates a CSRF state token and (for PKCE flows) a code
    /// verifier, and replies with `OAuthStarted { auth_url, ... }`.
    /// The client then opens `auth_url` in a browser and calls
    /// `CompleteOAuth` once the user is redirected back.
    BeginOAuth {
        provider: ProviderType,
        /// Human-friendly label for the account that will be
        /// created on completion (e.g. "work-anthropic").
        label: String,
    },
    /// Wait for the in-flight OAuth flow identified by `state` to
    /// finish and return the new account. Times out after 5
    /// minutes; an `Error` response is returned on user-cancel,
    /// provider error, or timeout. The new account is stored in
    /// the OS keychain before this returns.
    CompleteOAuth {
        state: String,
    },
    /// Cancel an in-flight OAuth flow. Idempotent: cancelling an
    /// unknown or already-completed state returns Success.
    CancelOAuth {
        state: String,
    },
}

/// Payload for adding a new account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddAccountPayload {
    pub label: String,
    pub provider: ProviderType,
    /// The raw API key — transported once, then stored in the OS keychain.
    /// After this message is processed the key is never sent over IPC again.
    pub api_key: String,
}

// ---------------------------------------------------------------------------
// Response
// ---------------------------------------------------------------------------

/// All responses from the daemon to a client.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum IpcResponse {
    Success,
    Error {
        message: String,
    },
    Workspaces(Vec<WorkspaceConfig>),
    Workspace(WorkspaceConfig),
    Sessions(Vec<SessionConfig>),
    Session(SessionConfig),
    SessionState(SessionState),
    Accounts(Vec<AccountSummary>),
    FullState(FullStateData),
    Scrollback {
        pty_id: String,
        data: Vec<u8>,
    },
    Settings(serde_json::Value),
    Layout(serde_json::Value),
    /// Reply to `GetWorkspaceEnvVars`.
    WorkspaceEnvVars(std::collections::HashMap<String, String>),
    Snapshot(WorkspaceSnapshot),
    Snapshots(Vec<WorkspaceSnapshot>),
    /// Result of an explicit scrollback flush. `flushed` is the
    /// number of active sessions whose scrollback buffer was
    /// successfully written to disk.
    FlushReport {
        flushed: usize,
    },
    /// Current daemon health snapshot. Returned from `GetHealth`
    /// so a CLI or GUI can ask for the latest state without
    /// subscribing to the broadcast channel.
    Health(HealthReport),
    /// Resource snapshots for a session, newest first. Returned
    /// from `ListResourceSnapshots`. An empty `Vec` means the
    /// session has no recorded samples (never started, or the
    /// periodic monitor has not ticked yet).
    ResourceSnapshots(Vec<ResourceSnapshot>),
    /// Reply to `DaemonPing`. Carries the daemon process start
    /// epoch (ms since UNIX epoch) so a client can detect a
    /// daemon restart between two pings.
    Pong {
        /// Process start time in milliseconds since UNIX epoch.
        started_at_ms: u64,
    },

    /// Reply to `BeginOAuth`. The client should open `auth_url` in
    /// a browser and then call `CompleteOAuth { state }` to wait
    /// for the redirect. `callback_port` is the local-port the
    /// daemon's HTTP callback server is listening on; it is
    /// included for diagnostics / status display.
    OAuthStarted {
        /// URL the client should open in a browser.
        auth_url: String,
        /// CSRF state token; pass back to `CompleteOAuth`.
        state: String,
        /// Local port the daemon's callback server is bound to.
        callback_port: u16,
    },
    /// Returned by `CompleteOAuth` on success. `account_id` is
    /// the id of the newly-created account (stored in the OS
    /// keychain) so the client can refresh the account list.
    OAuthAccount(AccountSummary),
}

/// Complete daemon state snapshot sent on `GuiAttach` / `GetFullState`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullStateData {
    pub workspaces: Vec<WorkspaceConfig>,
    pub sessions: Vec<SessionConfig>,
    pub session_states: Vec<SessionState>,
    pub accounts: Vec<AccountSummary>,
}

// ---------------------------------------------------------------------------
// Events (broadcast: daemon → all connected clients)
// ---------------------------------------------------------------------------

/// Real-time events pushed from the daemon to all connected clients.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum IpcEvent {
    PtyOutput {
        pty_id: String,
        data: Vec<u8>,
    },
    SessionStatusChanged {
        session_id: Uuid,
        status: SessionStatus,
    },
    RateLimitDetected {
        session_id: Uuid,
        matched_pattern: String,
    },
    /// The daemon switched a rate-limited session to a fallback
    /// account automatically (opt-in via the `auto_switch_accounts`
    /// setting). Purely informational — the session has already been
    /// restarted on the new account when this fires.
    AccountAutoSwitched {
        session_id: Uuid,
        to_account: Uuid,
        to_label: String,
    },
    TokenUsageUpdated {
        session_id: Uuid,
        label: String,
        count: u64,
    },
    SessionStopped {
        session_id: Uuid,
        exit_code: Option<i32>,
    },
    WorkspaceUpdated {
        workspace_id: Uuid,
    },
    /// Periodic health tick from the daemon. The GUI/TUI status bar
    /// listens for this to surface the daemon state to the user.
    DaemonHealth(HealthReport),
    /// Periodic resource sample for a running session. Emitted by
    /// the resource monitor every `RESOURCE_SAMPLE_INTERVAL` (10s).
    /// The GUI can render a per-session CPU/memory chart without
    /// having to poll `ListResourceSnapshots`.
    ResourceSnapshotTaken(ResourceSnapshot),
}

/// Daemon health status for the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DaemonHealthStatus {
    /// Daemon is up, responding to IPC, no recent errors.
    Healthy,
    /// Daemon is up but has logged warnings (e.g. scrollback
    /// flush failures, recoverable I/O errors). The status bar
    /// should render this in a warning color.
    Degraded,
    /// Daemon cannot reliably serve requests. The status bar
    /// should render this in an error color and the GUI should
    /// consider showing a restart daemon affordance.
    Unhealthy,
}

/// Snapshot of daemon health at a point in time. The IPC layer
/// returns this from `GetHealth` and embeds it in
/// `IpcEvent::DaemonHealth`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthReport {
    pub status: DaemonHealthStatus,
    /// Unix epoch millis when this report was generated. Lets the
    /// GUI distinguish a fresh health tick from a stale cached one.
    pub last_tick_at_ms: i64,
    /// Number of warnings emitted since the daemon started. The
    /// GUI can use this to drive a notification badge.
    pub warnings: u64,
    /// Number of errors emitted since the daemon started.
    pub errors: u64,
}

// ---------------------------------------------------------------------------
// Wire message wrapper
// ---------------------------------------------------------------------------

/// Top-level IPC wire message. Every message on the pipe is one of these,
/// serialized as newline-delimited JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcMessage {
    /// Correlation ID — responses carry the same ID as the originating request.
    pub id: Uuid,
    #[serde(flatten)]
    pub body: IpcMessageBody,
}

/// Discriminated body of an IPC message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum IpcMessageBody {
    Request(IpcRequest),
    Response(IpcResponse),
    Event(IpcEvent),
}
