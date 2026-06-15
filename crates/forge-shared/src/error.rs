use thiserror::Error;

/// Shared error type used across all FORGE components.
#[derive(Debug, Error, Clone)]
pub enum ForgeError {
    #[error("Database error: {0}")]
    DatabaseError(String),

    #[error("I/O error: {0}")]
    IoError(String),

    #[error("IPC error: {0}")]
    IpcError(String),

    #[error("Session error: {0}")]
    SessionError(String),

    #[error("Workspace error: {0}")]
    WorkspaceError(String),

    #[error("Account error: {0}")]
    AccountError(String),

    #[error("PTY error: {0}")]
    PtyError(String),

    #[error("Provider error: {0}")]
    ProviderError(String),

    #[error("Configuration error: {0}")]
    ConfigError(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Already exists: {0}")]
    AlreadyExists(String),

    #[error("Invalid state: {0}")]
    InvalidState(String),
}
