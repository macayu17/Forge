pub mod commands;
pub mod ipc_client;
pub mod sidecar;
pub mod updater;

use ipc_client::IpcClient;
use sidecar::SidecarState;
use forge_shared::ipc::transport::resolve_pipe_name;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, WindowEvent};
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
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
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

            // Wait for the sidecar to bring the named pipe up. The daemon's
            // first-time startup includes SQLite migrations and DB warmup
            // which routinely takes 3-10s; poll for up to 20s.
            let pipe_name = resolve_pipe_name();
            let wait_budget = std::time::Duration::from_secs(20);
            if let Some(elapsed) = sidecar::wait_for_pipe_listening(&pipe_name, wait_budget) {
                log::info!("forge-daemon pipe ready after {} ms", elapsed);
            } else {
                log::error!(
                    "forge-daemon pipe not reachable after {} ms; Tauri commands will fail until it is up",
                    wait_budget.as_millis()
                );
            }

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

            // System tray: closing the window hides to tray (sessions
            // keep running in the daemon, per PRD §11.4); Quit is the
            // explicit way out and also stops the sidecar daemon.
            let show = MenuItem::with_id(app, "show", "Show FORGE", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let mut tray = TrayIconBuilder::with_id("forge-tray")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("FORGE")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => {
                        if let Some(state) = app.try_state::<SidecarState>() {
                            state.shutdown();
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    use tauri::tray::TrayIconEvent;
                    if let TrayIconEvent::DoubleClick { .. } = event {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // Close-to-tray: intercept the window close and hide instead.
            if let Some(window) = app.get_webview_window("main") {
                let w = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = w.hide();
                    }
                });
            }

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
            commands::rename_session,
            commands::delete_session,
            commands::delete_workspace,
            commands::switch_account,
            commands::is_daemon_running,
            commands::list_accounts,
            commands::add_account,
            commands::delete_account,
            commands::get_settings,
            commands::update_settings,
            commands::begin_oauth,
            commands::complete_oauth,
            commands::cancel_oauth,
            commands::save_layout,
            commands::get_layout,
            commands::get_workspace_env,
            commands::set_workspace_env,
            commands::create_snapshot,
            commands::list_snapshots,
            commands::delete_snapshot,
            commands::restore_snapshot,
            commands::detect_clis,
            commands::git_branch,
            updater::check_for_updates,
            updater::install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
