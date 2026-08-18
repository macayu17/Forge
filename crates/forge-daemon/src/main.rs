pub mod account;
pub mod db;
pub mod git;
pub mod health;
pub mod ipc;
pub mod log;
pub mod monitor;
pub mod oauth;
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
use crate::ipc::{IpcServer, resolve_pipe_name};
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
    let pipe_name = resolve_pipe_name();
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

    let workspace_manager = Arc::new(WorkspaceManager::new(db_arc.clone(), event_tx.clone()));

    let snapshot_manager = Arc::new(SnapshotManager::new(
        db_arc.clone(),
        event_tx.clone(),
        app_data_dir.join("snapshots"),
    ));

    let health = crate::health::HealthMonitor::new();

    // Phase 6: emit a daemon health tick every 5s so the GUI/TUI
    // status bar can reflect the daemon state without polling.
    let _health_tick = health.spawn_emitter(event_tx.clone(), std::time::Duration::from_secs(5));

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

    // Phase 6: poll every running session every 10s and record a
    // resource snapshot (CPU + memory). The snapshot is stored in
    // the session manager ring buffer and broadcast as an
    // IpcEvent::ResourceSnapshotTaken so the GUI/TUI status bar
    // can render a live chart without polling.
    use crate::monitor::ResourceMonitor;
    let sm_resource = session_manager.clone();
    let event_tx_resource = event_tx.clone();
    tokio::spawn(async move {
        let mut monitor = ResourceMonitor::new();
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
        // Skip the first immediate tick so the monitor has time
        // to be wired in. A boot-time tick would just see no
        // running sessions.
        interval.tick().await;
        loop {
            interval.tick().await;
            let running = sm_resource.running_sessions_with_pid().await;
            for (session_id, pid) in running {
                if let Some(snapshot) = monitor.snapshot(session_id, pid) {
                    sm_resource.record_resource_snapshot(snapshot.clone());
                    let _ = event_tx_resource
                        .send(forge_shared::ipc::IpcEvent::ResourceSnapshotTaken(snapshot));
                }
            }
        }
    });

    // Auto-account fallback (FR-ACC-08, opt-in): when a session hits a
    // rate limit and the `auto_switch_accounts` setting is "on", switch
    // it to the next active account of the same provider and restart.
    let sm_switch = session_manager.clone();
    let am_switch = account_manager.clone();
    let db_switch = db_arc.clone();
    let event_tx_switch = event_tx.clone();
    let mut switch_rx = event_tx.subscribe();
    tokio::spawn(async move {
        loop {
            let event = match switch_rx.recv().await {
                Ok(e) => e,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            };
            let forge_shared::ipc::IpcEvent::RateLimitDetected { session_id, .. } = event else {
                continue;
            };
            let enabled = matches!(
                db_switch.get_setting("auto_switch_accounts").await,
                Ok(Some(s)) if s.value == serde_json::json!("on")
            );
            if !enabled {
                continue;
            }
            let Some(config) = sm_switch.get_session_config(session_id).await else {
                continue;
            };
            let fallback = match am_switch
                .pick_fallback_account(config.provider, config.account_id)
                .await
            {
                Ok(Some(acc)) => acc,
                _ => {
                    crate::forge_log!(
                        warn,
                        "auto-switch: no fallback account for {:?} on session {}",
                        config.provider,
                        session_id
                    );
                    continue;
                }
            };
            match sm_switch.switch_account(session_id, fallback.id).await {
                Ok(()) => {
                    crate::forge_log!(
                        info,
                        "auto-switched session {} to account {}",
                        session_id,
                        fallback.id
                    );
                    let _ =
                        event_tx_switch.send(forge_shared::ipc::IpcEvent::AccountAutoSwitched {
                            session_id,
                            to_account: fallback.id,
                            to_label: fallback.label,
                        });
                }
                Err(e) => {
                    crate::forge_log!(warn, "auto-switch failed for {}: {}", session_id, e);
                }
            }
        }
    });

    let oauth = Arc::new(crate::oauth::OAuthHandle::new());

    let ipc_server = IpcServer::new(
        db_arc,
        workspace_manager,
        session_manager,
        account_manager,
        pty_manager,
        snapshot_manager,
        health,
        event_tx,
        pipe_name,
        oauth,
    );

    crate::forge_log!(info, "Starting IPC server...");
    ipc_server.run().await?;
    Ok(())
}
