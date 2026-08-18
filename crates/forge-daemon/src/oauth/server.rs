//! Tiny in-process HTTP server used as the OAuth redirect target.
//!
//! Providers like OpenAI's `auth.openai.com` redirect the user's
//! browser to a `redirect_uri` that the OAuth client (us) must own.
//! Rather than depend on an external `http` crate, we run a minimal
//! `tokio::net::TcpListener` on `127.0.0.1` and parse just the
//! request line + query string. The handler is a single
//! `GET /callback?code=...&state=...` (or `error=...`) request;
//! everything else gets a 404.
//!
//! The server is started in the background when the daemon receives
//! `IpcRequest::BeginOAuth`. The port is bound to a random free
//! number (`TcpListener::bind("127.0.0.1:0")`) and reported back to
//! the caller. The server self-terminates after a configurable
//! timeout (default 5 minutes) or when a successful callback fires.

use anyhow::{Context, Result};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// What the server learned from the redirect. Either a successful
/// auth code or a provider-reported error.
#[derive(Debug, Clone)]
pub enum CallbackOutcome {
    Success {
        code: String,
        state: String,
    },
    Error {
        error: String,
        error_description: Option<String>,
        state: Option<String>,
    },
}

/// Awaits the browser's redirect. The future resolves on the first
/// matching `GET /callback` request, or on a hard error.
pub struct CallbackServer {
    listener: TcpListener,
    local_addr: SocketAddr,
}

impl CallbackServer {
    /// Bind a new server on a random free port. Returns the
    /// server plus the address the caller should hand to the
    /// provider as the redirect target.
    pub async fn bind() -> Result<(Self, SocketAddr)> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("failed to bind OAuth callback server on 127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        Ok((
            Self {
                listener,
                local_addr: addr,
            },
            addr,
        ))
    }

    /// The local address the server is bound to. The provider
    /// redirect should target `http://<local_addr>/callback`.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Wait for the browser to redirect to this server. Times out
    /// after `timeout`. On timeout returns an error; the caller
    /// should then decide whether to cancel the in-flight flow.
    pub async fn wait_for_callback(self, timeout: Duration) -> Result<CallbackOutcome> {
        let server = Arc::new(self);
        let server_for_task = Arc::clone(&server);
        let task = tokio::spawn(async move {
            loop {
                match server_for_task.listener.accept().await {
                    Ok((mut stream, _peer)) => {
                        // Hand the request to a small read routine
                        // and short-circuit the accept loop as
                        // soon as we have a result. The
                        // background task is then dropped
                        // (closing the listener) on success; on
                        // a non-matching request we keep listening
                        // until timeout.
                        match handle_request(&mut stream).await {
                            Ok(Some(outcome)) => {
                                // Send a friendly HTML body so the
                                // user sees something in the
                                // browser. A real OAuth UX is
                                // out of scope; the daemon will
                                // tell the GUI to close the
                                // window.
                                let body = "<!doctype html><html><body style=\"font-family: system-ui; padding: 2rem;\"><h2>FORGE</h2><p>You are signed in. You can close this tab and return to the app.</p></body></html>";
                                let resp = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                                let _ = stream.write_all(resp.as_bytes()).await;
                                let _ = stream.shutdown().await;
                                return Ok(outcome);
                            }
                            Ok(None) => {
                                // Non-matching request (e.g. favicon
                                // probe). 404 and keep listening.
                                let _body = b"not found";
                                let resp = b"HTTP/1.1 404 Not Found\r\nContent-Length: 12\r\nConnection: close\r\n\r\nnot found";
                                let _ = stream.write_all(resp).await;
                                let _ = stream.shutdown().await;
                            }
                            Err(_e) => {
                                // Read error or malformed request;
                                // we cannot recover, so just
                                // keep listening until the
                                // timeout.
                            }
                        }
                    }
                    Err(_e) => {
                        // accept() errored; the listener is in
                        // an unknown state. Surface the error
                        // so the caller can clean up.
                        return Err(anyhow::anyhow!("OAuth callback listener accept failed"));
                    }
                }
            }
        });

        match tokio::time::timeout(timeout, task).await {
            Ok(Ok(Ok(outcome))) => Ok(outcome),
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(join_err)) => Err(anyhow::anyhow!(
                "OAuth callback task panicked: {}",
                join_err
            )),
            Err(_) => Err(anyhow::anyhow!(
                "OAuth callback timed out after {:?}",
                timeout
            )),
        }
    }
}

/// Handle a single HTTP request. Returns `Ok(Some(outcome))` for
/// a recognized `GET /callback?code=&state=` (or `error=`) request,
/// `Ok(None)` for any other request, and `Err(_)` for malformed
/// HTTP we could not parse.
async fn handle_request(stream: &mut tokio::net::TcpStream) -> Result<Option<CallbackOutcome>> {
    // Read the request head. We do not care about the body (an
    // OAuth callback never has one), so 8 KiB is plenty for the
    // request line + headers.
    let mut buf = [0u8; 8192];
    let mut total = 0;
    while total < buf.len() {
        let n = stream.read(&mut buf[total..]).await?;
        if n == 0 {
            break;
        }
        total += n;
        if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let raw = std::str::from_utf8(&buf[..total]).context("non-utf8 HTTP request")?;

    // Parse the request line. We accept only `GET /callback...`
    // and return None for anything else.
    let mut lines = raw.split("\r\n");
    let request_line = lines.next().context("empty HTTP request")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" {
        return Ok(None);
    }
    // Split target into path + query.
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    if path != "/callback" {
        return Ok(None);
    }

    // Parse the query string. We only care about code, state,
    // error, error_description.
    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;
    let mut error_description: Option<String> = None;
    for kv in query.split('&') {
        if kv.is_empty() {
            continue;
        }
        let (k, v) = match kv.split_once('=') {
            Some(pair) => pair,
            None => (kv, ""),
        };
        let v = url_decode(v);
        match k {
            "code" => code = Some(v),
            "state" => state = Some(v),
            "error" => error = Some(v),
            "error_description" => error_description = Some(v),
            _ => {}
        }
    }

    if let Some(err) = error {
        return Ok(Some(CallbackOutcome::Error {
            error: err,
            error_description,
            state,
        }));
    }
    match (code, state) {
        (Some(c), Some(s)) => Ok(Some(CallbackOutcome::Success { code: c, state: s })),
        _ => Ok(Some(CallbackOutcome::Error {
            error: "invalid_callback".to_string(),
            error_description: Some(
                "callback was missing code or state query parameter".to_string(),
            ),
            state: None,
        })),
    }
}

/// Minimal URL-decode for the query string. We only handle
/// percent-encoded bytes; the OAuth state and code are base64url
/// so this is sufficient.
fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'+' {
            out.push(b' ');
            i += 1;
        } else if b == b'%' && i + 2 < bytes.len() {
            let hi = hex_nibble(bytes[i + 1]);
            let lo = hex_nibble(bytes[i + 2]);
            match (hi, lo) {
                (Some(h), Some(l)) => {
                    out.push((h << 4) | l);
                    i += 3;
                }
                _ => {
                    out.push(b);
                    i += 1;
                }
            }
        } else {
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
