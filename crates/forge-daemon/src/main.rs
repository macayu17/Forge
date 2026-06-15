pub mod account;
pub mod db;
pub mod ipc;
pub mod log;
pub mod monitor;
pub mod provider;
pub mod pty;
pub mod session;
pub mod snapshot;
pub mod workspace;

use std::sync::Arc;
use tokio::sync::broadcast;

use crate::account::AccountManager;
use crate::account::credential_store::WindowsCredentialStore;
use crate::db::Database;
use crate::ipc::{IpcServer, PIPE_NAME_ENV};
use crate::pty::PtyManager;
use crate::session::SessionManager;
use crate::snapshot::SnapshotManager;
use crate::workspace::WorkspaceManager;

fn data_dir() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("FORGE_DATA_DIR") {
        return std::path::PathBuf::from(p);
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("FORGE")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    crate::log::init_logging();
    crate::forge_log!(info, "forge-daemon starting");

    // Optional pipe name override (used by integration tests so they can run
    // multiple daemon instances in parallel).
    let pipe_name = std::env::var(PIPE_NAME_ENV).unwrap_or_else(|_| r"\\.\pipe\forge-ipc-v1".to_string());
    crate::forge_log!(info, "Using IPC pipe: {}", pipe_name);

    let app_data_dir = data_dir();
    std::fs::create_dir_all(&app_data_dir)?;
    crate::forge_log!(info, "App data dir: {:?}", app_data_dir);

    let db = Database::new(&app_data_dir).await?;
    let db_arc = Arc::new(db);

    let (event_tx, _) = broadcast::channel(1024);

    let pty_manager = Arc::new(PtyManager::new());
    let credential_store: Box<dyn crate::account::credential_store::CredentialStore> =
        Box::new(WindowsCredentialStore::new());
    let account_manager = Arc::new(AccountManager::new(db_arc.clone(), credential_store));

    let session_manager = Arc::new(SessionManager::new(
        db_arc.clone(),
        pty_manager.clone(),
        account_manager.clone(),
        event_tx.clone(),
        app_data_dir.clone(),
    ));

    session_manager.load_from_db().await?;

    let workspace_manager = Arc::new(WorkspaceManager::new(
        db_arc.clone(),
        event_tx.clone(),
    ));

    let snapshot_manager = Arc::new(SnapshotManager::new(
        db_arc.clone(),
        event_tx.clone(),
        app_data_dir.join("snapshots"),
    ));

    let sm_clone = session_manager.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(500));
        loop {
            interval.tick().await;
            sm_clone.check_exited_sessions().await;
        }
    });

    // Phase 5: flush active session scrollbacks to disk every 30s so
    // a hard crash does not lose recent output. Complements the on-stop
    // flush in `stop_session`.
    let sm_flush = session_manager.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
        // Skip the first immediate tick so the first flush happens at
        // +30s after startup rather than at boot, which would just write
        // empty scrollback files for sessions that have not emitted yet.
        interval.tick().await;
        loop {
            interval.tick().await;
            sm_flush.flush_active_scrollback().await;
        }
    });

    let ipc_server = IpcServer::new(
        db_arc,
        workspace_manager,
        session_manager,
        account_manager,
        pty_manager,
        snapshot_manager,
        event_tx,
        pipe_name,
    );

    crate::forge_log!(info, "Starting IPC server...");
    ipc_server.run().await?;
    Ok(())
}