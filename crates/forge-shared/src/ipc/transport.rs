//! Cross-platform IPC transport address resolution.
//!
//! The FORGE daemon and clients use a different transport on Windows
//! (named pipes, e.g. `\\.\pipe\forge-ipc-v1`) than on macOS / Linux
//! (Unix domain sockets, e.g. `/tmp/forge-ipc.sock`). The same daemon
//! binary must work on both, and the same `FORGE_PIPE_NAME` env var is
//! the override on both platforms (it is just resolved to whichever
//! default the platform uses when the var is absent).
//!
//! This module only owns the *address* — the actual listener and
//! client creation lives in `forge-daemon::ipc::server` and
//! `forge-cli::ipc_client`, which use Tokio's platform-conditional
//! types.

/// Environment variable used to override the default IPC address.
pub const PIPE_NAME_ENV: &str = "FORGE_PIPE_NAME";

/// Default IPC address for the current platform.
#[cfg(windows)]
pub const DEFAULT_PIPE_NAME: &str = r"\\.\pipe\forge-ipc-v1";

/// Default IPC address for the current platform.
#[cfg(not(windows))]
pub const DEFAULT_PIPE_NAME: &str = "/tmp/forge-ipc.sock";

/// Resolve the IPC address for this process, honoring the
/// `FORGE_PIPE_NAME` override.
pub fn resolve_pipe_name() -> String {
    std::env::var(PIPE_NAME_ENV).unwrap_or_else(|_| DEFAULT_PIPE_NAME.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pipe_name_is_platform_specific() {
        if cfg!(windows) {
            assert_eq!(DEFAULT_PIPE_NAME, r"\\.\pipe\forge-ipc-v1");
        } else {
            assert_eq!(DEFAULT_PIPE_NAME, "/tmp/forge-ipc.sock");
        }
    }

    #[test]
    fn resolve_pipe_name_honors_env_override() {
        // SAFETY: this is a single-threaded test that mutates process
        // env. We always restore the prior value before returning.
        let prior = std::env::var(PIPE_NAME_ENV).ok();
        let override_val = "test-pipe-override-forge";
        // SAFETY: see above.
        unsafe {
            std::env::set_var(PIPE_NAME_ENV, override_val);
        }
        assert_eq!(resolve_pipe_name(), override_val);
        match prior {
            Some(v) => unsafe { std::env::set_var(PIPE_NAME_ENV, v) },
            None => unsafe { std::env::remove_var(PIPE_NAME_ENV) },
        }
    }
}
