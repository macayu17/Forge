//! Auto-update commands (NFR-13). Thin wrappers over
//! `tauri-plugin-updater`; the endpoint and signing pubkey live in
//! `tauri.conf.json`. When no release endpoint is reachable the check
//! fails with a plain error string the UI can show — never a crash.

use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

/// Check the release endpoint for a newer version. Returns the new
/// version string, or None when already up to date.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<Option<String>, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(Some(update)) => Ok(Some(update.version.clone())),
        Ok(None) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Download and install the pending update. The app must be restarted
/// afterwards for the new version to take effect; the UI prompts.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No update available".to_string())?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}
