//! Command implementations grouped by subcommand.

pub mod completions;
pub mod daemon;
pub mod doctor;
pub mod init;
pub mod sessions;
pub mod start_stop;
pub mod status;
pub mod switch_account;

use std::path::PathBuf;

/// Where the CLI expects the daemon's data to live. Mirrors the daemon's
/// own resolution so we can sanity-check directory writability.
pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("FORGE_DATA_DIR") {
        return PathBuf::from(p);
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("FORGE")
}