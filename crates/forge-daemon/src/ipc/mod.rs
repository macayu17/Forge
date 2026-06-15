pub mod server;

pub use server::IpcServer;

/// Environment variable used to override the default IPC pipe name.
/// Useful for tests and for running multiple daemons in parallel.
pub const PIPE_NAME_ENV: &str = "FORGE_PIPE_NAME";

/// Default IPC pipe name on Windows.
pub const DEFAULT_PIPE_NAME: &str = r"\\.\pipe\forge-ipc-v1";