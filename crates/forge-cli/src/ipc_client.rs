//! Thin IPC client for forge-daemon.
//!
//! Used by the CLI and (later) by the TUI. The contract (see agents.md
//! Section 4.3):
//!   * connect to the pipe, send exactly one request, await the response
//!   * never auto-start the daemon
//!   * --json output is on stdout; human output is on stderr

use anyhow::Result;
use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::time::timeout;
use uuid::Uuid;

pub const DEFAULT_PIPE: &str = r"\\.\pipe\forge-ipc-v1";

/// Open a pipe, send `req`, await the matching response. Returns the daemon's
/// own error message verbatim on daemon errors so callers can surface it.
pub async fn call(req: IpcRequest) -> Result<IpcResponse, String> {
    let pipe = std::env::var("FORGE_PIPE_NAME").unwrap_or_else(|_| DEFAULT_PIPE.to_string());

    let stream = open_with_retry(&pipe)
        .await
        .map_err(|_| "forge daemon is not running. Start it with: forge daemon start".to_string())?;

    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);

    let id = Uuid::new_v4();
    let msg = IpcMessage {
        id,
        body: IpcMessageBody::Request(req),
    };
    let json = serde_json::to_string(&msg).map_err(|e| e.to_string())?;
    writer
        .write_all(format!("{}\n", json).as_bytes())
        .await
        .map_err(|e| format!("write failed: {}", e))?;
    drop(writer);

    let deadline = Duration::from_secs(15);
    let mut stray: Option<IpcResponse> = None;

    let result = timeout(deadline, async {
        let mut line = String::new();
        loop {
            line.clear();
            let n = buf
                .read_line(&mut line)
                .await
                .map_err(|e| format!("read failed: {}", e))?;
            if n == 0 {
                return Err("daemon closed pipe before responding".to_string());
            }
            let parsed: IpcMessage = match serde_json::from_str(&line) {
                Ok(p) => p,
                Err(_) => continue, // skip malformed lines, broadcasts, etc.
            };
            if let IpcMessageBody::Response(resp) = parsed.body {
                if parsed.id == id {
                    return Ok(resp);
                }
                // First non-matching response: keep it as a fallback so we
                // never silently drop a daemon answer.
                if stray.is_none() {
                    stray = Some(resp);
                }
            }
        }
    })
    .await;

    match result {
        Ok(Ok(resp)) => Ok(resp),
        Ok(Err(e)) => Err(e),
        Err(_) => match stray {
            Some(r) => Ok(r),
            None => Err("timed out waiting for daemon response".to_string()),
        },
    }
}

async fn open_with_retry(name: &str) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    let deadline = Duration::from_secs(3);
    let start = std::time::Instant::now();
    loop {
        match ClientOptions::new().open(name) {
            Ok(s) => return Ok(s),
            Err(e) => {
                if start.elapsed() >= deadline {
                    return Err(anyhow::anyhow!("pipe not available: {}", e));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}