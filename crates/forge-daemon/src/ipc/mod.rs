pub mod server;

pub use server::{IpcListener, IpcServer, IpcStream};

// Re-export the cross-platform address resolution helpers so callers
// (CLI, TUI) can read the default address without depending on
// `forge-shared::ipc::transport` directly. The single source of
// truth still lives in `forge-shared`.
pub use forge_shared::ipc::transport::{DEFAULT_PIPE_NAME, PIPE_NAME_ENV, resolve_pipe_name};
