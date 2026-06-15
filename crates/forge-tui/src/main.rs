//! FORGE TUI: a minimal Ratatui-based terminal UI that connects to the
//! same daemon as the GUI. The full Phase 7 plan includes multi-pane
//! session rendering with xterm-style cell buffers; this initial
//! implementation covers the connection / navigation layer so the
//! daemon multi-client story is end-to-end exercised.
//!
//! The TUI is a thin IPC client: it does not own any PTY state. All
//! data is fetched on demand from the daemon via the same `IpcRequest`
//! types the GUI uses. This keeps the daemon as the single source of
//! truth and lets the TUI and GUI target the same backing store.

use anyhow::{Context, Result};
use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use forge_shared::types::session::SessionConfig;
use forge_shared::types::workspace::WorkspaceConfig;
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Terminal,
};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::time::timeout;
use uuid::Uuid;

const DEFAULT_PIPE: &str = r"\\.\pipe\forge-ipc-v1";

/// Open a connection to the daemon's named pipe.
async fn connect(pipe_name: &str) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match ClientOptions::new().open(pipe_name) {
            Ok(s) => return Ok(s),
            Err(_) => {
                if std::time::Instant::now() >= deadline {
                    anyhow::bail!("could not connect to daemon at {}", pipe_name);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// Send one request and read the matching response.
async fn call_once(
    stream: &mut tokio::net::windows::named_pipe::NamedPipeClient,
    req: IpcRequest,
) -> Result<IpcResponse> {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);
    let id = Uuid::new_v4();
    let msg = IpcMessage {
        id,
        body: IpcMessageBody::Request(req),
    };
    let json = serde_json::to_string(&msg).context("encode request")?;
    writer
        .write_all(format!("{}\n", json).as_bytes())
        .await
        .context("write request")?;
    drop(writer);

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let mut line = String::new();
        let n = match timeout(Duration::from_millis(500), buf.read_line(&mut line)).await {
            Ok(Ok(n)) => n,
            _ => continue,
        };
        if n == 0 {
            continue;
        }
        let parsed: IpcMessage = serde_json::from_str(&line).context("decode response")?;
        if let IpcMessageBody::Response(resp) = parsed.body {
            if parsed.id == id {
                return Ok(resp);
            }
        }
    }
    anyhow::bail!("timeout waiting for response");
}

/// Open + GuiAttach (so the daemon treats this client as a GUI).
async fn bootstrap(pipe_name: &str) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    let mut s = connect(pipe_name).await?;
    let _ = call_once(&mut s, IpcRequest::GuiAttach).await?;
    Ok(s)
}

fn pipe_name() -> String {
    std::env::var("FORGE_PIPE_NAME").unwrap_or_else(|_| DEFAULT_PIPE.to_string())
}

#[tokio::main]
async fn main() -> Result<()> {
    let pipe = pipe_name();
    eprintln!("forge-tui: connecting to {} ...", pipe);

    let mut stream = match bootstrap(&pipe).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("forge-tui: failed to connect to daemon: {}", e);
            eprintln!("start the daemon first: cargo run -p forge-daemon");
            std::process::exit(1);
        }
    };

    // Fetch initial workspaces list.
    let workspaces = match call_once(&mut stream, IpcRequest::ListWorkspaces).await? {
        IpcResponse::Workspaces(ws) => ws,
        IpcResponse::Error { message } => {
            eprintln!("forge-tui: ListWorkspaces error: {}", message);
            std::process::exit(1);
        }
        _ => {
            eprintln!("forge-tui: unexpected response to ListWorkspaces");
            std::process::exit(1);
        }
    };

    // Terminal init.
    crossterm::terminal::enable_raw_mode().context("enable raw mode")?;
    let mut stdout = std::io::stdout();
    crossterm::execute!(
        stdout,
        crossterm::terminal::EnterAlternateScreen,
        crossterm::event::EnableMouseCapture
    )
    .context("enter alt screen")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("terminal init")?;

    let mut ws_state = ListState::default();
    if !workspaces.is_empty() {
        ws_state.select(Some(0));
    }
    let mut sessions: Vec<SessionConfig> = Vec::new();

    let result = run_app(
        &mut terminal,
        &mut stream,
        &workspaces,
        &mut ws_state,
        &mut sessions,
    )
    .await;

    // Detach on exit.
    let _ = call_once(&mut stream, IpcRequest::GuiDetach).await;

    // Restore terminal.
    crossterm::terminal::disable_raw_mode().ok();
    crossterm::execute!(
        terminal.backend_mut(),
        crossterm::terminal::LeaveAlternateScreen,
        crossterm::event::DisableMouseCapture
    )
    .ok();
    terminal.show_cursor().ok();

    result
}

async fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    stream: &mut tokio::net::windows::named_pipe::NamedPipeClient,
    workspaces: &[WorkspaceConfig],
    ws_state: &mut ListState,
    sessions: &mut Vec<SessionConfig>,
) -> Result<()> {
    loop {
        terminal.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(40), Constraint::Percentage(60)].as_ref())
                .split(f.size());

            let ws_items: Vec<ListItem> = workspaces
                .iter()
                .map(|w| {
                    ListItem::new(format!(
                        "{} {}",
                        w.icon.as_deref().unwrap_or("\u{1F4C1}"),
                        w.name
                    ))
                })
                .collect();
            let ws_list = List::new(ws_items)
                .block(Block::default().borders(Borders::ALL).title("Workspaces"))
                .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White))
                .highlight_symbol("> ");
            f.render_stateful_widget(ws_list, chunks[0], ws_state);

            let sess_items: Vec<ListItem> = sessions
                .iter()
                .map(|s| {
                    ListItem::new(format!(
                        "{} [{}] {}",
                        s.name,
                        format!("{:?}", s.provider),
                        s.id
                    ))
                })
                .collect();
            let title = match ws_state.selected() {
                Some(i) => format!("Sessions ({})", workspaces[i].name),
                None => "Sessions".to_string(),
            };
            let sess_list = List::new(sess_items)
                .block(Block::default().borders(Borders::ALL).title(title));
            f.render_widget(sess_list, chunks[1]);

            // Render a small help footer at the bottom of the left pane.
            let help = Paragraph::new("up/dn move | Enter load | q quit")
                .style(Style::default().fg(Color::DarkGray));
            let left_inner = chunks[0];
            if left_inner.height > 3 {
                let help_area = ratatui::layout::Rect {
                    x: left_inner.x,
                    y: left_inner.y + left_inner.height - 1,
                    width: left_inner.width,
                    height: 1,
                };
                f.render_widget(help, help_area);
            }
        })?;

        if crossterm::event::poll(Duration::from_millis(200))? {
            if let crossterm::event::Event::Key(k) = crossterm::event::read()? {
                if k.code == crossterm::event::KeyCode::Char('q') {
                    return Ok(());
                }
                if k.code == crossterm::event::KeyCode::Down {
                    let next = ws_state.selected().map(|i| (i + 1) % workspaces.len()).unwrap_or(0);
                    ws_state.select(Some(next));
                }
                if k.code == crossterm::event::KeyCode::Up {
                    let next = ws_state
                        .selected()
                        .map(|i| i.checked_sub(1).unwrap_or(workspaces.len() - 1))
                        .unwrap_or(0);
                    ws_state.select(Some(next));
                }
                if k.code == crossterm::event::KeyCode::Enter {
                    if let Some(i) = ws_state.selected() {
                        let ws_id = workspaces[i].id;
                        match call_once(stream, IpcRequest::ListSessions { workspace_id: ws_id }).await? {
                            IpcResponse::Sessions(s) => *sessions = s,
                            IpcResponse::Error { message } => {
                                eprintln!("ListSessions error: {}", message);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

//! same daemon as the GUI. The full Phase 7 plan includes multi-pane
//! session rendering with xterm-style cell buffers; this initial
//! implementation covers the connection / navigation layer so the
//! daemon multi-client story is end-to-end exercised.
//!
//! The TUI is a thin IPC client: it does not own any PTY state. All
//! data is fetched on demand from the daemon via the same `IpcRequest`
//! types the GUI uses. This keeps the daemon as the single source of
//! truth and lets the TUI and GUI target the same backing store.

use anyhow::{Context, Result};
use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use forge_shared::types::session::SessionConfig;
use forge_shared::types::workspace::WorkspaceConfig;
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Terminal,
};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::time::timeout;
use uuid::Uuid;

const DEFAULT_PIPE: &str = r"\\.\pipe\forge-ipc-v1";

/// Open a connection to the daemon's named pipe.
async fn connect(pipe_name: &str) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match ClientOptions::new().open(pipe_name) {
            Ok(s) => return Ok(s),
            Err(_) => {
                if std::time::Instant::now() >= deadline {
                    anyhow::bail!("could not connect to daemon at {}", pipe_name);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// Send one request and read the matching response.
async fn call_once(
    stream: &mut tokio::net::windows::named_pipe::NamedPipeClient,
    req: IpcRequest,
) -> Result<IpcResponse> {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);
    let id = Uuid::new_v4();
    let msg = IpcMessage {
        id,
        body: IpcMessageBody::Request(req),
    };
    let json = serde_json::to_string(&msg).context("encode request")?;
    writer
        .write_all(format!("{}\n", json).as_bytes())
        .await
        .context("write request")?;
    drop(writer);

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let mut line = String::new();
        let n = match timeout(Duration::from_millis(500), buf.read_line(&mut line)).await {
            Ok(Ok(n)) => n,
            _ => continue,
        };
        if n == 0 {
            continue;
        }
        let parsed: IpcMessage = serde_json::from_str(&line).context("decode response")?;
        if let IpcMessageBody::Response(resp) = parsed.body {
            if parsed.id == id {
                return Ok(resp);
            }
        }
    }
    anyhow::bail!("timeout waiting for response");
}

/// Open + GuiAttach (so the daemon treats this client as a GUI).
async fn bootstrap(pipe_name: &str) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    let mut s = connect(pipe_name).await?;
    let _ = call_once(&mut s, IpcRequest::GuiAttach).await?;
    Ok(s)
}

fn pipe_name() -> String {
    std::env::var("FORGE_PIPE_NAME").unwrap_or_else(|_| DEFAULT_PIPE.to_string())
}

#[tokio::main]
async fn main() -> Result<()> {
    let pipe = pipe_name();
    eprintln!("forge-tui: connecting to {} ...", pipe);

    let mut stream = match bootstrap(&pipe).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("forge-tui: failed to connect to daemon: {}", e);
            eprintln!("start the daemon first: cargo run -p forge-daemon");
            std::process::exit(1);
        }
    };

    // Fetch initial workspaces list.
    let workspaces = match call_once(&mut stream, IpcRequest::ListWorkspaces).await? {
        IpcResponse::Workspaces(ws) => ws,
        IpcResponse::Error { message } => {
            eprintln!("forge-tui: ListWorkspaces error: {}", message);
            std::process::exit(1);
        }
        _ => {
            eprintln!("forge-tui: unexpected response to ListWorkspaces");
            std::process::exit(1);
        }
    };

    // Terminal init.
    crossterm::terminal::enable_raw_mode().context("enable raw mode")?;
    let mut stdout = std::io::stdout();
    crossterm::execute!(
        stdout,
        crossterm::terminal::EnterAlternateScreen,
        crossterm::event::EnableMouseCapture
    )
    .context("enter alt screen")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("terminal init")?;

    let mut ws_state = ListState::default();
    if !workspaces.is_empty() {
        ws_state.select(Some(0));
    }
    let mut sessions: Vec<SessionConfig> = Vec::new();

    let result = run_app(
        &mut terminal,
        &mut stream,
        &workspaces,
        &mut ws_state,
        &mut sessions,
    )
    .await;

    // Detach on exit.
    let _ = call_once(&mut stream, IpcRequest::GuiDetach).await;

    // Restore terminal.
    crossterm::terminal::disable_raw_mode().ok();
    crossterm::execute!(
        terminal.backend_mut(),
        crossterm::terminal::LeaveAlternateScreen,
        crossterm::event::DisableMouseCapture
    )
    .ok();
    terminal.show_cursor().ok();

    result
}

async fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    stream: &mut tokio::net::windows::named_pipe::NamedPipeClient,
    workspaces: &[WorkspaceConfig],
    ws_state: &mut ListState,
    sessions: &mut Vec<SessionConfig>,
) -> Result<()> {
    loop {
        terminal.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(40), Constraint::Percentage(60)].as_ref())
                .split(f.size());

            let ws_items: Vec<ListItem> = workspaces
                .iter()
                .map(|w| {
                    ListItem::new(format!(
                        "{} {}",
                        w.icon.as_deref().unwrap_or("\u{1F4C1}"),
                        w.name
                    ))
                })
                .collect();
            let ws_list = List::new(ws_items)
                .block(Block::default().borders(Borders::ALL).title("Workspaces"))
                .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White))
                .highlight_symbol("> ");
            f.render_stateful_widget(ws_list, chunks[0], ws_state);

            let sess_items: Vec<ListItem> = sessions
                .iter()
                .map(|s| {
                    ListItem::new(format!(
                        "{} [{}] {}",
                        s.name,
                        format!("{:?}", s.provider),
                        s.id
                    ))
                })
                .collect();
            let title = match ws_state.selected() {
                Some(i) => format!("Sessions ({})", workspaces[i].name),
                None => "Sessions".to_string(),
            };
            let sess_list = List::new(sess_items)
                .block(Block::default().borders(Borders::ALL).title(title));
            f.render_widget(sess_list, chunks[1]);

            // Render a small help footer at the bottom of the left pane.
            let help = Paragraph::new("up/dn move | Enter load | q quit")
                .style(Style::default().fg(Color::DarkGray));
            let left_inner = chunks[0];
            if left_inner.height > 3 {
                let help_area = ratatui::layout::Rect {
                    x: left_inner.x,
                    y: left_inner.y + left_inner.height - 1,
                    width: left_inner.width,
                    height: 1,
                };
                f.render_widget(help, help_area);
            }
        })?;

        if crossterm::event::poll(Duration::from_millis(200))? {
            if let crossterm::event::Event::Key(k) = crossterm::event::read()? {
                if k.code == crossterm::event::KeyCode::Char('q') {
                    return Ok(());
                }
                if k.code == crossterm::event::KeyCode::Down {
                    let next = ws_state.selected().map(|i| (i + 1) % workspaces.len()).unwrap_or(0);
                    ws_state.select(Some(next));
                }
                if k.code == crossterm::event::KeyCode::Up {
                    let next = ws_state
                        .selected()
                        .map(|i| i.checked_sub(1).unwrap_or(workspaces.len() - 1))
                        .unwrap_or(0);
                    ws_state.select(Some(next));
                }
                if k.code == crossterm::event::KeyCode::Enter {
                    if let Some(i) = ws_state.selected() {
                        let ws_id = workspaces[i].id;
                        match call_once(stream, IpcRequest::ListSessions { workspace_id: ws_id }).await? {
                            IpcResponse::Sessions(s) => *sessions = s,
                            IpcResponse::Error { message } => {
                                eprintln!("ListSessions error: {}", message);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

