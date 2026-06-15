pub mod commands;
pub mod ipc_client;
pub mod sidecar;

use ipc_client::IpcClient;
use sidecar::SidecarState;
use tauri::{Listener, Manager};
use tokio::sync::Mutex;

pub struct AppState {
    ipc: Mutex<Option<IpcClient>>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::new().build())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let app_handle = app.handle().clone();

            // Spawn the forge-daemon sidecar (best-effort) BEFORE we try
            // to connect to the IPC pipe, so the pipe is up by the time
            // IpcClient::connect runs.
            let sidecar_state = SidecarState::new();
            match sidecar::try_spawn() {
                Ok(Some(child)) => {
                    log::info!("forge-daemon sidecar launched");
                    *sidecar_state.child.lock().unwrap() = Some(child);
                }
                Ok(None) => {
                    log::info!(
                        "forge-daemon sidecar not started (binary missing or daemon already running)"
                    );
                }
                Err(e) => {
                    log::error!("forge-daemon sidecar failed to start: {}", e);
                }
            }

            // Give the sidecar a brief moment to bind the named pipe.
            // The daemon is fast but the pipe bind is not instant.
            std::thread::sleep(std::time::Duration::from_millis(300));

            // Connect to IPC daemon in background
            let connect_handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                match IpcClient::connect(connect_handle.clone()).await {
                    Ok(client) => {
                        let state = connect_handle.state::<AppState>();
                        *state.ipc.lock().await = Some(client);
                        log::info!("Connected to FORGE daemon");
                    }
                    Err(e) => {
                        log::error!("Failed to connect to FORGE daemon: {}", e);
                    }
                }
            });

            // Make sure the sidecar is killed when the last window closes.
            // We need two clones of the handle: one to register the
            // listener (which holds onto the second via `move`).
            let close_target = app.handle().clone();
            let close_for_handler = close_target.clone();
            close_target.listen("tauri://close-requested", move |_event| {
                if let Some(state) = close_for_handler.try_state::<SidecarState>() {
                    state.shutdown();
                }
            });

            // Keep the SidecarState alive by managing it (so Drop runs on shutdown).
            app.manage(sidecar_state);
            app.manage(AppState {
                ipc: Mutex::new(None),
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_full_state,
            commands::list_workspaces,
            commands::create_workspace,
            commands::list_sessions,
            commands::create_session,
            commands::start_session,
            commands::stop_session,
            commands::pty_write,
            commands::pty_get_scrollback,
            commands::pty_resize,
            commands::restart_session,
            commands::switch_account,
            commands::is_daemon_running,
            commands::list_accounts,
            commands::add_account,
            commands::delete_account,
            commands::save_layout,
            commands::get_layout,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
