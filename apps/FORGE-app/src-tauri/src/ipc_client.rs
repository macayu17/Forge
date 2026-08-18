use anyhow::{Context, Result};
use forge_shared::ipc::transport::resolve_pipe_name;
use forge_shared::ipc::{IpcEvent, IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use serde_json;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot, Mutex};
use uuid::Uuid;

enum IpcClientStream {
    #[cfg(windows)]
    NamedPipe(tokio::net::windows::named_pipe::NamedPipeClient),
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
}

impl AsyncRead for IpcClientStream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcClientStream::NamedPipe(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            #[cfg(unix)]
            IpcClientStream::Unix(s) => std::pin::Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for IpcClientStream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcClientStream::NamedPipe(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            #[cfg(unix)]
            IpcClientStream::Unix(s) => std::pin::Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcClientStream::NamedPipe(s) => std::pin::Pin::new(s).poll_flush(cx),
            #[cfg(unix)]
            IpcClientStream::Unix(s) => std::pin::Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcClientStream::NamedPipe(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            #[cfg(unix)]
            IpcClientStream::Unix(s) => std::pin::Pin::new(s).poll_shutdown(cx),
        }
    }
}

pub struct IpcClient {
    request_tx: mpsc::Sender<(IpcRequest, oneshot::Sender<IpcResponse>)>,
}

impl IpcClient {
    pub async fn connect(app_handle: AppHandle) -> Result<Self> {
        let addr = resolve_pipe_name();
        let stream = open_once(&addr)
            .await
            .context("Failed to connect to FORGE daemon. Make sure it is running.")?;

        let (reader, mut writer) = tokio::io::split(stream);
        let mut buf_reader = BufReader::new(reader);

        let (request_tx, mut request_rx) =
            mpsc::channel::<(IpcRequest, oneshot::Sender<IpcResponse>)>(100);

        let pending_requests: Arc<Mutex<HashMap<Uuid, oneshot::Sender<IpcResponse>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        // Writer task
        let pending_requests_writer = pending_requests.clone();
        tokio::spawn(async move {
            while let Some((req, reply_tx)) = request_rx.recv().await {
                let id = Uuid::new_v4();
                {
                    let mut pending = pending_requests_writer.lock().await;
                    pending.insert(id, reply_tx);
                }

                let msg = IpcMessage {
                    id,
                    body: IpcMessageBody::Request(req),
                };

                if let Ok(json) = serde_json::to_string(&msg) {
                    if let Err(e) = writer.write_all(format!("{}\n", json).as_bytes()).await {
                        log::error!("Failed to send request: {}", e);
                    }
                }
            }
        });

        // Reader task
        let pending_requests_reader = pending_requests;
        tokio::spawn(async move {
            let mut line = String::new();
            loop {
                line.clear();
                match buf_reader.read_line(&mut line).await {
                    Ok(0) => {
                        log::warn!("IPC connection closed by daemon");
                        break;
                    }
                    Ok(_) => {
                        if let Ok(msg) = serde_json::from_str::<IpcMessage>(&line) {
                            match msg.body {
                                IpcMessageBody::Response(resp) => {
                                    let mut pending = pending_requests_reader.lock().await;
                                    if let Some(tx) = pending.remove(&msg.id) {
                                        let _ = tx.send(resp);
                                    }
                                }
                                IpcMessageBody::Event(event) => {
                                    // Forward to Tauri frontend
                                    match &event {
                                        IpcEvent::PtyOutput { pty_id: _, data: _ } => {
                                            // Handle fast-path events efficiently
                                        }
                                        _ => {}
                                    }
                                    let _ = app_handle.emit("daemon-event", event);
                                }
                                _ => {}
                            }
                        }
                    }
                    Err(e) => {
                        log::error!("IPC read error: {}", e);
                        break;
                    }
                }
            }
        });

        Ok(Self { request_tx })
    }

    pub async fn send_request(&self, req: IpcRequest) -> Result<IpcResponse> {
        let (tx, rx) = oneshot::channel();
        self.request_tx
            .send((req, tx))
            .await
            .context("Failed to send request to IPC task")?;

        match rx.await {
            Ok(resp) => Ok(resp),
            Err(_) => anyhow::bail!("Daemon connection lost while waiting for response"),
        }
    }
}

#[cfg(windows)]
async fn open_once(addr: &str) -> std::io::Result<IpcClientStream> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let s = ClientOptions::new().open(addr)?;
    Ok(IpcClientStream::NamedPipe(s))
}

#[cfg(unix)]
async fn open_once(addr: &str) -> std::io::Result<IpcClientStream> {
    use tokio::net::UnixStream;
    let s = UnixStream::connect(addr).await?;
    Ok(IpcClientStream::Unix(s))
}
