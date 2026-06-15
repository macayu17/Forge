use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::provider::ProviderType;

/// Session lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionStatus {
    Running,
    Idle,
    Waiting,
    RateLimited,
    Stopped,
    Error,
    Suspended,
}

impl std::fmt::Display for SessionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionStatus::Running => write!(f, "Running"),
            SessionStatus::Idle => write!(f, "Idle"),
            SessionStatus::Waiting => write!(f, "Waiting"),
            SessionStatus::RateLimited => write!(f, "Rate Limited"),
            SessionStatus::Stopped => write!(f, "Stopped"),
            SessionStatus::Error => write!(f, "Error"),
            SessionStatus::Suspended => write!(f, "Suspended"),
        }
    }
}

/// Immutable session configuration set at creation time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionConfig {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub provider: ProviderType,
    pub account_id: Option<Uuid>,
    pub command: String,
    pub args: Vec<String>,
    pub working_directory: String,
    pub git_worktree: Option<String>,
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
    pub last_active_at: Option<DateTime<Utc>>,
}

/// Live session state tracked by the daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub session_id: Uuid,
    pub status: SessionStatus,
    pub pid: Option<u32>,
    pub pty_id: Option<String>,
    pub scrollback_size: u64,
    pub last_exit_code: Option<i32>,
    pub token_usage: Option<TokenUsage>,
}

/// Accumulated token usage for a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

/// Payload for creating a new session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSessionPayload {
    pub workspace_id: Uuid,
    pub name: String,
    pub provider: ProviderType,
    pub account_id: Option<Uuid>,
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub working_directory: Option<String>,
    pub git_worktree: Option<String>,
    pub pinned: Option<bool>,
}

/// Point-in-time resource usage snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceSnapshot {
    pub session_id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
}
