//! `forge health` — print the daemon current health snapshot.
//!
//! Backed by `IpcRequest::GetHealth`, which returns a `HealthReport`
//! the daemon has cached from its most recent 5s tick. Without a
//! running daemon the command exits 1 with a helpful error.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{DaemonHealthStatus, IpcRequest, IpcResponse};

pub async fn run(renderer: &Renderer) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::GetHealth)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Health(report) => {
            let status_str = match report.status {
                DaemonHealthStatus::Healthy => "healthy",
                DaemonHealthStatus::Degraded => "degraded",
                DaemonHealthStatus::Unhealthy => "unhealthy",
            };
            renderer.write_human(format!(
                "daemon: {} (warnings: {}, errors: {}, last tick: {} ms ago)",
                status_str,
                report.warnings,
                report.errors,
                now_ms().saturating_sub(report.last_tick_at_ms)
            ))?;
            renderer.write(&serde_json::json!({
                "status": status_str,
                "warnings": report.warnings,
                "errors": report.errors,
                "last_tick_at_ms": report.last_tick_at_ms,
            }))?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
