use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::types::{
    account::AccountSummary,
    provider::ProviderType,
    session::{CreateSessionPayload, SessionConfig, SessionState, SessionStatus},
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

    // -- Global --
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

    // -- Snapshots --
    CreateSnapshot(CreateSnapshotPayload),
    ListSnapshots {
        workspace_id: Uuid,
    },
    GetSnapshot {
        snapshot_id: Uuid,
    },
    DeleteSnapshot {
        snapshot_id: Uuid,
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
    Snapshot(WorkspaceSnapshot),
    Snapshots(Vec<WorkspaceSnapshot>),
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
    DaemonHealth {
        status: DaemonHealthStatus,
    },
}

/// Daemon health status for the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DaemonHealthStatus {
    Healthy,
    Degraded,
    Unhealthy,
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
