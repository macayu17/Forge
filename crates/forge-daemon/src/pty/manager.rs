use anyhow::{Context, Result};
use portable_pty::{CommandBuilder, MasterPty, PtySize as PortablePtySize, native_pty_system};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock, broadcast};
use uuid::Uuid;

const PTY_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SystemRoot",
    "WINDIR",
    "ComSpec",
    "HOME",
    "USERPROFILE",
    "SHELL",
    "USER",
    "USERNAME",
    "TMP",
    "TEMP",
];

/// Terminal dimensions.
#[derive(Debug, Clone, Copy)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
}

impl Default for PtySize {
    fn default() -> Self {
        PtySize {
            cols: 120,
            rows: 40,
        }
    }
}

/// Opaque handle to a running PTY process.
pub struct PtyHandle {
    pub id: String,
    /// Master side of the PTY. We hold this for `resize`. The slave side is
    /// dropped as soon as the child is spawned (portable-pty's recommendation).
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn portable_pty::Child + Send>>>,
    /// Broadcast sender for PTY output data.
    output_tx: broadcast::Sender<Vec<u8>>,
    /// Scrollback buffer (bounded).
    scrollback: Arc<RwLock<Vec<u8>>>,
    /// Maximum scrollback size in bytes (default ~5MB).
    max_scrollback: usize,
}

impl std::fmt::Debug for PtyHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PtyHandle").field("id", &self.id).finish()
    }
}

/// Manages all live PTY processes.
///
/// This module has NO knowledge of sessions, workspaces, or accounts.
/// It only knows about PTY processes and their I/O.
pub struct PtyManager {
    handles: Arc<RwLock<HashMap<String, Arc<PtyHandle>>>>,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyManager {
    pub fn new() -> Self {
        PtyManager {
            handles: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Spawn a new PTY process.
    ///
    /// Returns the PTY ID and a broadcast receiver for output data.
    pub async fn spawn(
        &self,
        command: &str,
        args: &[String],
        env: Vec<(String, String)>,
        cwd: &str,
        size: PtySize,
    ) -> Result<(String, broadcast::Receiver<Vec<u8>>)> {
        let pty_system = native_pty_system();
        let pty_size = PortablePtySize {
            rows: size.rows,
            cols: size.cols,
            pixel_width: 0,
            pixel_height: 0,
        };

        let pair = pty_system
            .openpty(pty_size)
            .map_err(|e| anyhow::anyhow!("Failed to open PTY: {}", e))?;

        let mut cmd = CommandBuilder::new(command);
        apply_clean_environment(&mut cmd);
        for arg in args {
            cmd.arg(arg);
        }

        // Set working directory
        let cwd_path = Path::new(cwd);
        if cwd_path.exists() {
            cmd.cwd(cwd_path);
        }

        // Set TERM variable for proper terminal emulation
        cmd.env("TERM", "xterm-256color");

        // Inject environment variables (including credentials at spawn time)
        for (key, value) in &env {
            cmd.env(key, value);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| anyhow::anyhow!("Failed to spawn PTY process: {}", e))?;

        // Drop the slave — child holds the open handle on its end.
        drop(pair.slave);

        let pty_id = Uuid::new_v4().to_string();
        let (output_tx, output_rx) = broadcast::channel::<Vec<u8>>(1024);

        let writer = pair
            .master
            .take_writer()
            .map_err(|e| anyhow::anyhow!("Failed to take PTY writer: {}", e))?;

        let handle = Arc::new(PtyHandle {
            id: pty_id.clone(),
            master: Arc::new(Mutex::new(pair.master)),
            writer: Arc::new(Mutex::new(writer)),
            child: Arc::new(Mutex::new(child)),
            output_tx: output_tx.clone(),
            scrollback: Arc::new(RwLock::new(Vec::with_capacity(1024 * 1024))),
            max_scrollback: 5 * 1024 * 1024, // 5MB
        });

        // Start the output reader task
        let reader_handle = handle.clone();
        tokio::task::spawn_blocking(move || {
            let mut reader = match reader_handle.master.blocking_lock().try_clone_reader() {
                Ok(r) => r,
                Err(e) => {
                    crate::forge_log!(error, "Failed to clone PTY reader: {}", e);
                    return;
                }
            };

            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => {
                        // EOF — process exited
                        crate::forge_log!(info, "PTY reader EOF: {}", reader_handle.id);
                        break;
                    }
                    Ok(n) => {
                        let data = buf[..n].to_vec();

                        // Append to scrollback buffer (best-effort)
                        {
                            let scrollback = reader_handle.scrollback.clone();
                            let max = reader_handle.max_scrollback;
                            let data_clone = data.clone();
                            // Use try_write to avoid blocking forever; the reader loop should not stall.
                            if let Ok(mut sb) = scrollback.try_write() {
                                sb.extend_from_slice(&data_clone);
                                if sb.len() > max {
                                    let drop_n = sb.len() - max;
                                    sb.drain(0..drop_n);
                                }
                            }
                        }

                        // Broadcast to subscribers (PTY output stream)
                        let _ = reader_handle.output_tx.send(data);
                    }
                    Err(e) => {
                        crate::forge_log!(error, "PTY read error: {} ({})", reader_handle.id, e);
                        break;
                    }
                }
            }
        });

        // Store the handle
        let mut handles = self.handles.write().await;
        handles.insert(pty_id.clone(), handle);

        Ok((pty_id, output_rx))
    }

    /// Write data to a PTY's stdin.
    pub async fn write(&self, pty_id: &str, data: &[u8]) -> Result<()> {
        let handles = self.handles.read().await;
        let handle = handles
            .get(pty_id)
            .context(format!("PTY not found: {}", pty_id))?;

        let mut writer = handle.writer.lock().await;
        writer.write_all(data).context("Failed to write to PTY")?;
        writer.flush().context("Failed to flush PTY writer")?;
        Ok(())
    }

    /// Resize a PTY.
    pub async fn resize(&self, pty_id: &str, size: PtySize) -> Result<()> {
        let handles = self.handles.read().await;
        let handle = handles
            .get(pty_id)
            .context(format!("PTY not found: {}", pty_id))?;

        let master = handle.master.lock().await;
        master
            .resize(PortablePtySize {
                rows: size.rows,
                cols: size.cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| anyhow::anyhow!("Failed to resize PTY: {}", e))?;
        Ok(())
    }

    /// Kill a PTY process.
    pub async fn kill(&self, pty_id: &str) -> Result<Option<i32>> {
        let mut handles = self.handles.write().await;
        if let Some(handle) = handles.remove(pty_id) {
            let mut child = handle.child.lock().await;
            child
                .kill()
                .map_err(|e| anyhow::anyhow!("Failed to kill PTY process: {}", e))?;
            let status = child
                .wait()
                .map_err(|e| anyhow::anyhow!("Failed to wait for PTY process: {}", e))?;
            let exit_code = status.exit_code() as i32;
            Ok(Some(exit_code))
        } else {
            Ok(None)
        }
    }

    /// Get a broadcast receiver for a PTY's output.
    pub async fn subscribe(&self, pty_id: &str) -> Result<broadcast::Receiver<Vec<u8>>> {
        let handles = self.handles.read().await;
        let handle = handles
            .get(pty_id)
            .context(format!("PTY not found: {}", pty_id))?;
        Ok(handle.output_tx.subscribe())
    }

    /// Get the scrollback buffer for a PTY.
    pub async fn get_scrollback(&self, pty_id: &str) -> Result<Vec<u8>> {
        let handles = self.handles.read().await;
        let handle = handles
            .get(pty_id)
            .context(format!("PTY not found: {}", pty_id))?;
        let scrollback = handle.scrollback.read().await;
        Ok(scrollback.clone())
    }

    /// Check if a PTY process is still running.
    pub async fn is_alive(&self, pty_id: &str) -> bool {
        let handles = self.handles.read().await;
        if let Some(handle) = handles.get(pty_id) {
            let mut child = handle.child.lock().await;
            match child.try_wait() {
                Ok(Some(_)) => false,
                Ok(None) => true,
                Err(_) => false,
            }
        } else {
            false
        }
    }

    /// Get the PID of a PTY process.
    pub async fn get_pid(&self, pty_id: &str) -> Option<u32> {
        let handles = self.handles.read().await;
        if let Some(handle) = handles.get(pty_id) {
            let child = handle.child.lock().await;
            child.process_id()
        } else {
            None
        }
    }

    /// List all active PTY IDs.
    pub async fn list_pty_ids(&self) -> Vec<String> {
        let handles = self.handles.read().await;
        handles.keys().cloned().collect()
    }

    /// Get the number of active PTYs.
    pub async fn active_count(&self) -> usize {
        let handles = self.handles.read().await;
        handles.len()
    }

    /// Flush scrollback buffer to disk for a given PTY.
    pub async fn flush_scrollback_to_disk(&self, pty_id: &str, path: &Path) -> Result<()> {
        let handles = self.handles.read().await;
        let handle = handles
            .get(pty_id)
            .context(format!("PTY not found: {}", pty_id))?;

        let scrollback = handle.scrollback.read().await;
        tokio::fs::write(path, &*scrollback)
            .await
            .context("Failed to write scrollback to disk")?;
        Ok(())
    }

    /// Read the persisted scrollback file from disk and replace the
    /// in-memory buffer for the given PTY with its contents. Used on
    /// `start_session` to restore the prior history before the new
    /// PTY starts producing output.
    ///
    /// If the file does not exist, this is a no-op. If the PTY id is
    /// unknown, returns an error.
    pub async fn restore_scrollback_from_disk(&self, pty_id: &str, path: &Path) -> Result<usize> {
        let handles = self.handles.read().await;
        let handle = handles
            .get(pty_id)
            .context(format!("PTY not found: {}", pty_id))?;

        match tokio::fs::read(path).await {
            Ok(bytes) => {
                let len = bytes.len();
                let mut sb = handle.scrollback.write().await;
                // Respect the per-PTY max scrollback cap: keep the
                // most recent `max_scrollback` bytes.
                if len > handle.max_scrollback {
                    sb.extend_from_slice(&bytes[len - handle.max_scrollback..]);
                } else {
                    sb.clear();
                    sb.extend_from_slice(&bytes);
                }
                Ok(len)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(anyhow::anyhow!(
                "Failed to read scrollback from disk: {}",
                e
            )),
        }
    }
}

fn apply_clean_environment(cmd: &mut CommandBuilder) {
    cmd.env_clear();
    for key in PTY_ENV_ALLOWLIST {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn pty_command_env_is_allowlisted() {
        let mut cmd = CommandBuilder::new("dummy");
        apply_clean_environment(&mut cmd);
        cmd.env("TERM", "xterm-256color");

        let allowed: HashSet<String> = PTY_ENV_ALLOWLIST
            .iter()
            .map(|s| s.to_ascii_uppercase())
            .chain(std::iter::once("TERM".to_string()))
            .collect();
        let leaked: Vec<String> = cmd
            .iter_full_env_as_str()
            .map(|(k, _)| k.to_ascii_uppercase())
            .filter(|k| !allowed.contains(k))
            .collect();

        assert!(leaked.is_empty(), "unexpected env keys leaked: {leaked:?}");
    }
}
