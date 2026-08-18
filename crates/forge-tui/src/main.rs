//! FORGE TUI: a Ratatui frontend connected to forge-daemon.
//!
//! Phase 7: live PTY rendering. The TUI holds one persistent IPC
//! connection; a reader task routes responses back to callers by
//! correlation id and fans events out to the UI loop. The selected
//! session's PTY output is fed through a vt100 parser and rendered
//! as a live terminal pane; input mode forwards keystrokes to the
//! PTY via PtyWrite.
//!
//! The TUI is a thin IPC client: it does not own any PTY state. All
//! data comes from the daemon via the same `IpcRequest` types the GUI
//! uses, so the daemon stays the single source of truth.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use forge_shared::ipc::transport::{DEFAULT_PIPE_NAME, resolve_pipe_name};
use forge_shared::ipc::{IpcEvent, IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use forge_shared::types::session::{SessionConfig, SessionState, SessionStatus};
use forge_shared::types::workspace::WorkspaceConfig;
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex, mpsc, oneshot};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// IPC stream (platform-conditional transport)
// ---------------------------------------------------------------------------

/// Connected IPC stream abstraction. The concrete stream is
/// platform-conditional: a `NamedPipeClient` on Windows, a
/// `UnixStream` on macOS / Linux.
pub enum IpcStream {
    #[cfg(windows)]
    NamedPipe(tokio::net::windows::named_pipe::NamedPipeClient),
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
}

impl AsyncRead for IpcStream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcStream::NamedPipe(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            #[cfg(unix)]
            IpcStream::Unix(s) => std::pin::Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for IpcStream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcStream::NamedPipe(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            #[cfg(unix)]
            IpcStream::Unix(s) => std::pin::Pin::new(s).poll_write(cx, buf),
        }
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcStream::NamedPipe(s) => std::pin::Pin::new(s).poll_flush(cx),
            #[cfg(unix)]
            IpcStream::Unix(s) => std::pin::Pin::new(s).poll_flush(cx),
        }
    }
    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(windows)]
            IpcStream::NamedPipe(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            #[cfg(unix)]
            IpcStream::Unix(s) => std::pin::Pin::new(s).poll_shutdown(cx),
        }
    }
}

/// Open a connection to the daemon. Tries every 100ms for 5 seconds.
async fn connect(pipe_name: &str) -> Result<IpcStream> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match open_once(pipe_name).await {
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

#[cfg(windows)]
async fn open_once(pipe_name: &str) -> std::io::Result<IpcStream> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let s = ClientOptions::new().open(pipe_name)?;
    Ok(IpcStream::NamedPipe(s))
}

#[cfg(unix)]
async fn open_once(pipe_name: &str) -> std::io::Result<IpcStream> {
    use tokio::net::UnixStream;
    let s = UnixStream::connect(pipe_name).await?;
    Ok(IpcStream::Unix(s))
}

// ---------------------------------------------------------------------------
// Persistent IPC client: one writer, one reader task, correlation map
// ---------------------------------------------------------------------------

type PendingMap = Arc<Mutex<HashMap<Uuid, oneshot::Sender<IpcResponse>>>>;

/// Cloneable handle for issuing requests over the shared connection.
#[derive(Clone)]
struct IpcHandle {
    out_tx: mpsc::Sender<String>,
    pending: PendingMap,
}

impl IpcHandle {
    async fn request(&self, req: IpcRequest) -> Result<IpcResponse> {
        let id = Uuid::new_v4();
        let msg = IpcMessage {
            id,
            body: IpcMessageBody::Request(req),
        };
        let json = serde_json::to_string(&msg).context("encode request")?;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        self.out_tx
            .send(json)
            .await
            .map_err(|_| anyhow::anyhow!("daemon connection closed"))?;
        match tokio::time::timeout(Duration::from_secs(10), rx).await {
            Ok(Ok(resp)) => Ok(resp),
            Ok(Err(_)) => anyhow::bail!("daemon connection closed"),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                anyhow::bail!("timeout waiting for daemon response")
            }
        }
    }
}

/// Split the stream and spawn the writer + reader tasks. Events are
/// delivered on the returned channel; responses resolve pending
/// requests by correlation id.
fn spawn_ipc(stream: IpcStream) -> (IpcHandle, mpsc::Receiver<IpcEvent>) {
    let (reader, mut writer) = tokio::io::split(stream);
    let (out_tx, mut out_rx) = mpsc::channel::<String>(64);
    let (event_tx, event_rx) = mpsc::channel::<IpcEvent>(256);
    let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));

    tokio::spawn(async move {
        while let Some(line) = out_rx.recv().await {
            if writer
                .write_all(format!("{}\n", line).as_bytes())
                .await
                .is_err()
            {
                break;
            }
        }
    });

    let pending_reader = pending.clone();
    tokio::spawn(async move {
        let mut buf = BufReader::new(reader);
        let mut line = String::new();
        loop {
            line.clear();
            match buf.read_line(&mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let Ok(msg) = serde_json::from_str::<IpcMessage>(&line) else {
                continue;
            };
            match msg.body {
                IpcMessageBody::Response(resp) => {
                    if let Some(tx) = pending_reader.lock().await.remove(&msg.id) {
                        let _ = tx.send(resp);
                    }
                }
                IpcMessageBody::Event(ev) => {
                    if event_tx.send(ev).await.is_err() {
                        break;
                    }
                }
                IpcMessageBody::Request(_) => {}
            }
        }
        // Connection gone: fail all pending requests.
        pending_reader.lock().await.clear();
    });

    (IpcHandle { out_tx, pending }, event_rx)
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusPane {
    Workspaces,
    Sessions,
    /// Keystrokes are forwarded to the attached PTY (Ctrl+Q leaves).
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionAction {
    Start,
    Stop,
    Restart,
}

struct App {
    ipc: IpcHandle,
    workspaces: Vec<WorkspaceConfig>,
    sessions: Vec<SessionConfig>,
    states: HashMap<Uuid, SessionState>,
    ws_state: ListState,
    sess_state: ListState,
    focus: FocusPane,
    status_line: String,
    /// Session + pty this TUI is currently rendering live.
    attached: Option<(Uuid, String)>,
    parser: Option<vt100::Parser>,
    /// Inner size of the terminal pane at last draw (cols, rows).
    term_size: (u16, u16),
}

impl App {
    fn selected_workspace(&self) -> Option<&WorkspaceConfig> {
        self.ws_state
            .selected()
            .and_then(|i| self.workspaces.get(i))
    }

    fn selected_session(&self) -> Option<&SessionConfig> {
        self.sess_state
            .selected()
            .and_then(|i| self.sessions.get(i))
    }

    fn workspace_sessions(&self) -> Vec<&SessionConfig> {
        let Some(ws) = self.selected_workspace() else {
            return Vec::new();
        };
        self.sessions
            .iter()
            .filter(|s| s.workspace_id == ws.id)
            .collect()
    }

    async fn refresh(&mut self) -> Result<()> {
        match self.ipc.request(IpcRequest::GetFullState).await? {
            IpcResponse::FullState(fs) => {
                self.workspaces = fs.workspaces;
                self.sessions = fs.sessions;
                self.states = fs
                    .session_states
                    .into_iter()
                    .map(|st| (st.session_id, st))
                    .collect();
                if self.ws_state.selected().is_none() && !self.workspaces.is_empty() {
                    self.ws_state.select(Some(0));
                }
                Ok(())
            }
            IpcResponse::Error { message } => anyhow::bail!("GetFullState: {}", message),
            _ => anyhow::bail!("unexpected response to GetFullState"),
        }
    }

    /// Attach the terminal pane to a session's live PTY: replay
    /// scrollback into a fresh parser and size the PTY to the pane.
    async fn attach(&mut self, session_id: Uuid) {
        let Some(pty_id) = self
            .states
            .get(&session_id)
            .and_then(|st| st.pty_id.clone())
        else {
            self.status_line = "session has no live PTY — press s to start it".into();
            return;
        };

        let (cols, rows) = self.term_size;
        let mut parser = vt100::Parser::new(rows.max(2), cols.max(2), 5000);
        match self
            .ipc
            .request(IpcRequest::PtyGetScrollback {
                pty_id: pty_id.clone(),
            })
            .await
        {
            Ok(IpcResponse::Scrollback { data, .. }) => parser.process(&data),
            Ok(IpcResponse::Error { message }) => {
                self.status_line = format!("scrollback: {}", message);
            }
            _ => {}
        }
        let _ = self
            .ipc
            .request(IpcRequest::PtyResize {
                pty_id: pty_id.clone(),
                cols: cols.max(2),
                rows: rows.max(2),
            })
            .await;
        self.attached = Some((session_id, pty_id));
        self.parser = Some(parser);
        self.focus = FocusPane::Terminal;
        self.status_line = "input mode — keys go to the session (Ctrl+Q to leave)".into();
    }

    fn detach(&mut self) {
        self.attached = None;
        self.parser = None;
        if self.focus == FocusPane::Terminal {
            self.focus = FocusPane::Sessions;
        }
    }

    async fn run_session_action(&mut self, action: SessionAction) {
        let Some(session) = self.selected_session() else {
            return;
        };
        let (id, name) = (session.id, session.name.clone());
        let req = match action {
            SessionAction::Start => IpcRequest::StartSession { session_id: id },
            SessionAction::Stop => IpcRequest::StopSession { session_id: id },
            SessionAction::Restart => IpcRequest::RestartSession { session_id: id },
        };
        match self.ipc.request(req).await {
            Ok(IpcResponse::Success) => {
                self.status_line = format!("{:?}: {}", action, name);
            }
            Ok(IpcResponse::Error { message }) => {
                self.status_line = format!("{:?} error: {}", action, message);
            }
            Err(e) => self.status_line = format!("{:?} error: {}", action, e),
            _ => {}
        }
        let _ = self.refresh().await;
    }

    async fn handle_daemon_event(&mut self, ev: IpcEvent) {
        match ev {
            IpcEvent::PtyOutput { pty_id, data } => {
                if let (Some((_, attached_pty)), Some(parser)) =
                    (&self.attached, self.parser.as_mut())
                    && *attached_pty == pty_id
                {
                    parser.process(&data);
                }
            }
            IpcEvent::SessionStatusChanged { session_id, .. }
            | IpcEvent::SessionStopped { session_id, .. } => {
                let _ = self.refresh().await;
                // Re-attach on restart (new pty), detach on stop.
                if let Some((attached_id, attached_pty)) = self.attached.clone()
                    && attached_id == session_id
                {
                    match self
                        .states
                        .get(&session_id)
                        .and_then(|st| st.pty_id.clone())
                    {
                        Some(new_pty) if new_pty != attached_pty => {
                            self.attach(session_id).await;
                        }
                        Some(_) => {}
                        None => {
                            self.detach();
                            self.status_line = "session stopped".into();
                        }
                    }
                }
            }
            IpcEvent::AccountAutoSwitched { to_label, .. } => {
                self.status_line = format!("auto-switched account to {}", to_label);
                let _ = self.refresh().await;
            }
            IpcEvent::RateLimitDetected { .. } | IpcEvent::WorkspaceUpdated { .. } => {
                let _ = self.refresh().await;
            }
            _ => {}
        }
    }

    /// Keep the parser and remote PTY in sync with the pane size.
    async fn sync_term_size(&mut self, cols: u16, rows: u16) {
        let (cols, rows) = (cols.max(2), rows.max(2));
        if self.term_size == (cols, rows) {
            return;
        }
        self.term_size = (cols, rows);
        if let Some(parser) = self.parser.as_mut() {
            parser.set_size(rows, cols);
        }
        if let Some((_, pty_id)) = self.attached.clone() {
            let ipc = self.ipc.clone();
            tokio::spawn(async move {
                let _ = ipc
                    .request(IpcRequest::PtyResize { pty_id, cols, rows })
                    .await;
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Input handling
// ---------------------------------------------------------------------------

/// Translate a key event into the byte sequence a terminal would send.
fn key_to_bytes(key: &crossterm::event::KeyEvent) -> Option<Vec<u8>> {
    use crossterm::event::{KeyCode, KeyModifiers};
    match key.code {
        KeyCode::Char(c) => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                if c.is_ascii_alphabetic() {
                    Some(vec![(c.to_ascii_lowercase() as u8) - b'a' + 1])
                } else {
                    None
                }
            } else {
                let mut buf = [0u8; 4];
                Some(c.encode_utf8(&mut buf).as_bytes().to_vec())
            }
        }
        KeyCode::Enter => Some(b"\r".to_vec()),
        KeyCode::Backspace => Some(vec![0x7f]),
        KeyCode::Tab => Some(b"\t".to_vec()),
        KeyCode::Esc => Some(vec![0x1b]),
        KeyCode::Up => Some(b"\x1b[A".to_vec()),
        KeyCode::Down => Some(b"\x1b[B".to_vec()),
        KeyCode::Right => Some(b"\x1b[C".to_vec()),
        KeyCode::Left => Some(b"\x1b[D".to_vec()),
        KeyCode::Home => Some(b"\x1b[H".to_vec()),
        KeyCode::End => Some(b"\x1b[F".to_vec()),
        KeyCode::PageUp => Some(b"\x1b[5~".to_vec()),
        KeyCode::PageDown => Some(b"\x1b[6~".to_vec()),
        KeyCode::Delete => Some(b"\x1b[3~".to_vec()),
        _ => None,
    }
}

fn session_action_for_key(code: crossterm::event::KeyCode) -> Option<SessionAction> {
    match code {
        crossterm::event::KeyCode::Char('s') => Some(SessionAction::Start),
        crossterm::event::KeyCode::Char('x') => Some(SessionAction::Stop),
        crossterm::event::KeyCode::Char('r') => Some(SessionAction::Restart),
        _ => None,
    }
}

fn next_selection(selected: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(selected.map(|i| (i + 1) % len).unwrap_or(0))
}

fn previous_selection(selected: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(
        selected
            .map(|i| i.checked_sub(1).unwrap_or(len - 1))
            .unwrap_or(0),
    )
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn vt_color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Render the vt100 screen into styled lines for the terminal pane.
fn screen_lines(screen: &vt100::Screen) -> Vec<Line<'static>> {
    let (rows, cols) = screen.size();
    let mut lines = Vec::with_capacity(rows as usize);
    for row in 0..rows {
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut run = String::new();
        let mut run_style = Style::default();
        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            let mut style = Style::default()
                .fg(vt_color(cell.fgcolor()))
                .bg(vt_color(cell.bgcolor()));
            if cell.bold() {
                style = style.add_modifier(Modifier::BOLD);
            }
            if cell.italic() {
                style = style.add_modifier(Modifier::ITALIC);
            }
            if cell.underline() {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            if cell.inverse() {
                style = style.add_modifier(Modifier::REVERSED);
            }
            let contents = cell.contents();
            let text: &str = if contents.is_empty() { " " } else { &contents };
            if style == run_style {
                run.push_str(text);
            } else {
                if !run.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut run), run_style));
                }
                run_style = style;
                run.push_str(text);
            }
        }
        if !run.is_empty() {
            spans.push(Span::styled(run, run_style));
        }
        lines.push(Line::from(spans));
    }
    lines
}

fn status_char(status: SessionStatus) -> &'static str {
    match status {
        SessionStatus::Running => "●",
        SessionStatus::Idle | SessionStatus::Waiting => "◐",
        SessionStatus::RateLimited => "◑",
        SessionStatus::Error => "✗",
        SessionStatus::Stopped | SessionStatus::Suspended => "○",
    }
}

fn draw(f: &mut ratatui::Frame, app: &App) -> Rect {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(1)])
        .split(f.area());
    let main = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(32), Constraint::Min(10)])
        .split(outer[0]);
    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(main[0]);

    // Workspaces.
    let ws_items: Vec<ListItem> = app
        .workspaces
        .iter()
        .map(|w| ListItem::new(w.name.clone()))
        .collect();
    let ws_title = if app.focus == FocusPane::Workspaces {
        "Workspaces ◆"
    } else {
        "Workspaces"
    };
    let ws_list = List::new(ws_items)
        .block(Block::default().borders(Borders::ALL).title(ws_title))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White))
        .highlight_symbol("> ");
    let mut ws_state = app.ws_state.clone();
    f.render_stateful_widget(ws_list, left[0], &mut ws_state);

    // Sessions of the selected workspace.
    let ws_sessions = app.workspace_sessions();
    let sess_items: Vec<ListItem> = ws_sessions
        .iter()
        .map(|s| {
            let status = app
                .states
                .get(&s.id)
                .map(|st| st.status)
                .unwrap_or(SessionStatus::Stopped);
            ListItem::new(format!("{} {}", status_char(status), s.name))
        })
        .collect();
    let sess_title = if app.focus == FocusPane::Sessions {
        "Sessions ◆"
    } else {
        "Sessions"
    };
    let sess_list = List::new(sess_items)
        .block(Block::default().borders(Borders::ALL).title(sess_title))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White))
        .highlight_symbol("> ");
    let mut sess_state = app.sess_state.clone();
    f.render_stateful_widget(sess_list, left[1], &mut sess_state);

    // Terminal pane.
    let term_title = match (&app.attached, app.focus) {
        (Some((sid, _)), FocusPane::Terminal) => {
            let name = app
                .sessions
                .iter()
                .find(|s| s.id == *sid)
                .map(|s| s.name.as_str())
                .unwrap_or("session");
            format!("{} — input mode (Ctrl+Q to leave) ◆", name)
        }
        (Some((sid, _)), _) => app
            .sessions
            .iter()
            .find(|s| s.id == *sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "session".into()),
        (None, _) => "Terminal — Enter on a session to attach".into(),
    };
    let term_block = Block::default().borders(Borders::ALL).title(term_title);
    let term_inner = term_block.inner(main[1]);
    if let Some(parser) = &app.parser {
        let screen = parser.screen();
        let para = Paragraph::new(screen_lines(screen));
        f.render_widget(term_block, main[1]);
        f.render_widget(para, term_inner);
        if app.focus == FocusPane::Terminal && !screen.hide_cursor() {
            let (crow, ccol) = screen.cursor_position();
            if ccol < term_inner.width && crow < term_inner.height {
                f.set_cursor_position((term_inner.x + ccol, term_inner.y + crow));
            }
        }
    } else {
        let placeholder = Paragraph::new("no session attached")
            .style(Style::default().fg(Color::DarkGray))
            .block(term_block);
        f.render_widget(placeholder, main[1]);
    }

    // Footer.
    let help = match app.focus {
        FocusPane::Terminal => "Ctrl+Q leave input | q (after leaving) quit",
        _ => "Tab focus | ↑↓ move | Enter attach | s start | x stop | r restart | q quit",
    };
    let footer = Line::from(vec![
        Span::styled(help, Style::default().fg(Color::DarkGray)),
        Span::raw("  "),
        Span::styled(app.status_line.clone(), Style::default().fg(Color::Gray)),
    ]);
    f.render_widget(Paragraph::new(footer), outer[1]);

    term_inner
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> Result<()> {
    let _ = DEFAULT_PIPE_NAME; // keep the symbol reachable across cfgs
    let pipe = resolve_pipe_name();
    eprintln!("forge-tui: connecting to {} ...", pipe);

    let stream = match connect(&pipe).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("forge-tui: failed to connect to daemon: {}", e);
            eprintln!("start the daemon first: forge start (or cargo run -p forge-daemon)");
            std::process::exit(1);
        }
    };
    let (ipc, mut events) = spawn_ipc(stream);
    let _ = ipc.request(IpcRequest::GuiAttach).await;

    let mut app = App {
        ipc: ipc.clone(),
        workspaces: Vec::new(),
        sessions: Vec::new(),
        states: HashMap::new(),
        ws_state: ListState::default(),
        sess_state: ListState::default(),
        focus: FocusPane::Workspaces,
        status_line: String::new(),
        attached: None,
        parser: None,
        term_size: (80, 24),
    };
    if let Err(e) = app.refresh().await {
        eprintln!("forge-tui: {}", e);
        std::process::exit(1);
    }

    // Blocking thread feeding crossterm events into the async loop.
    let (key_tx, mut key_rx) = mpsc::channel::<crossterm::event::Event>(64);
    std::thread::spawn(move || {
        while let Ok(ev) = crossterm::event::read() {
            if key_tx.blocking_send(ev).is_err() {
                break;
            }
        }
    });

    // Terminal init.
    crossterm::terminal::enable_raw_mode().context("enable raw mode")?;
    let mut stdout = std::io::stdout();
    crossterm::execute!(stdout, crossterm::terminal::EnterAlternateScreen)
        .context("enter alt screen")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("terminal init")?;

    let result = run_app(&mut terminal, &mut app, &mut key_rx, &mut events).await;

    // Detach + restore terminal.
    let _ = ipc.request(IpcRequest::GuiDetach).await;
    crossterm::terminal::disable_raw_mode().ok();
    crossterm::execute!(
        terminal.backend_mut(),
        crossterm::terminal::LeaveAlternateScreen
    )
    .ok();
    terminal.show_cursor().ok();

    result
}

async fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    keys: &mut mpsc::Receiver<crossterm::event::Event>,
    events: &mut mpsc::Receiver<IpcEvent>,
) -> Result<()> {
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        let mut term_inner = Rect::default();
        terminal.draw(|f| {
            term_inner = draw(f, app);
        })?;
        app.sync_term_size(term_inner.width, term_inner.height)
            .await;

        tokio::select! {
            maybe_key = keys.recv() => {
                let Some(ev) = maybe_key else { return Ok(()); };
                if let crossterm::event::Event::Key(k) = ev {
                    if k.kind != crossterm::event::KeyEventKind::Press {
                        continue;
                    }
                    if handle_key(app, k).await? {
                        return Ok(());
                    }
                }
            }
            maybe_ev = events.recv() => {
                let Some(ev) = maybe_ev else {
                    app.status_line = "daemon connection lost".into();
                    continue;
                };
                app.handle_daemon_event(ev).await;
                // Drain any burst of buffered events before redrawing.
                while let Ok(ev) = events.try_recv() {
                    app.handle_daemon_event(ev).await;
                }
            }
            _ = tick.tick() => {}
        }
    }
}

/// Handle one key press. Returns Ok(true) when the app should quit.
async fn handle_key(app: &mut App, k: crossterm::event::KeyEvent) -> Result<bool> {
    use crossterm::event::{KeyCode, KeyModifiers};

    // Terminal input mode: everything except Ctrl+Q goes to the PTY.
    if app.focus == FocusPane::Terminal {
        if k.code == KeyCode::Char('q') && k.modifiers.contains(KeyModifiers::CONTROL) {
            app.focus = FocusPane::Sessions;
            app.status_line = "left input mode".into();
            return Ok(false);
        }
        if let (Some((_, pty_id)), Some(bytes)) = (app.attached.clone(), key_to_bytes(&k)) {
            let ipc = app.ipc.clone();
            tokio::spawn(async move {
                let _ = ipc
                    .request(IpcRequest::PtyWrite {
                        pty_id,
                        data: bytes,
                    })
                    .await;
            });
        }
        return Ok(false);
    }

    match k.code {
        KeyCode::Char('q') => return Ok(true),
        KeyCode::Tab => {
            app.focus = match app.focus {
                FocusPane::Workspaces => FocusPane::Sessions,
                _ => FocusPane::Workspaces,
            };
        }
        KeyCode::Down | KeyCode::Up => {
            let forward = k.code == KeyCode::Down;
            match app.focus {
                FocusPane::Workspaces => {
                    let len = app.workspaces.len();
                    let sel = app.ws_state.selected();
                    app.ws_state.select(if forward {
                        next_selection(sel, len)
                    } else {
                        previous_selection(sel, len)
                    });
                    app.sess_state.select(None);
                }
                _ => {
                    // Selection indexes into the *filtered* workspace list;
                    // map through to the global sessions vec.
                    let ws_sessions = app.workspace_sessions();
                    let len = ws_sessions.len();
                    let current = app.sess_state.selected().and_then(|i| {
                        let id = app.sessions.get(i)?.id;
                        ws_sessions.iter().position(|s| s.id == id)
                    });
                    let next = if forward {
                        next_selection(current, len)
                    } else {
                        previous_selection(current, len)
                    };
                    let global = next.and_then(|i| {
                        let id = ws_sessions.get(i)?.id;
                        app.sessions.iter().position(|s| s.id == id)
                    });
                    app.sess_state.select(global);
                }
            }
        }
        KeyCode::Enter => match app.focus {
            FocusPane::Workspaces => {
                app.focus = FocusPane::Sessions;
                let first = app
                    .workspace_sessions()
                    .first()
                    .and_then(|s| app.sessions.iter().position(|g| g.id == s.id));
                app.sess_state.select(first);
            }
            FocusPane::Sessions => {
                if let Some(session) = app.selected_session() {
                    let id = session.id;
                    app.attach(id).await;
                }
            }
            FocusPane::Terminal => {}
        },
        code => {
            if app.focus == FocusPane::Sessions
                && let Some(action) = session_action_for_key(code)
            {
                app.run_session_action(action).await;
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_selection_handles_empty_list() {
        assert_eq!(next_selection(None, 0), None);
        assert_eq!(next_selection(Some(0), 0), None);
    }

    #[test]
    fn previous_selection_handles_empty_list() {
        assert_eq!(previous_selection(None, 0), None);
        assert_eq!(previous_selection(Some(0), 0), None);
    }

    #[test]
    fn selection_helpers_wrap_non_empty_lists() {
        assert_eq!(next_selection(None, 3), Some(0));
        assert_eq!(next_selection(Some(0), 3), Some(1));
        assert_eq!(next_selection(Some(2), 3), Some(0));

        assert_eq!(previous_selection(None, 3), Some(0));
        assert_eq!(previous_selection(Some(2), 3), Some(1));
        assert_eq!(previous_selection(Some(0), 3), Some(2));
    }

    #[test]
    fn session_action_keys_are_mapped() {
        assert_eq!(
            session_action_for_key(crossterm::event::KeyCode::Char('s')),
            Some(SessionAction::Start)
        );
        assert_eq!(
            session_action_for_key(crossterm::event::KeyCode::Char('x')),
            Some(SessionAction::Stop)
        );
        assert_eq!(
            session_action_for_key(crossterm::event::KeyCode::Char('r')),
            Some(SessionAction::Restart)
        );
        assert_eq!(
            session_action_for_key(crossterm::event::KeyCode::Enter),
            None
        );
    }

    #[test]
    fn key_to_bytes_maps_control_and_navigation_keys() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let plain = |code| KeyEvent::new(code, KeyModifiers::NONE);

        assert_eq!(
            key_to_bytes(&plain(KeyCode::Char('a'))),
            Some(b"a".to_vec())
        );
        assert_eq!(key_to_bytes(&plain(KeyCode::Enter)), Some(b"\r".to_vec()));
        assert_eq!(key_to_bytes(&plain(KeyCode::Backspace)), Some(vec![0x7f]));
        assert_eq!(key_to_bytes(&plain(KeyCode::Up)), Some(b"\x1b[A".to_vec()));
        assert_eq!(
            key_to_bytes(&KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(vec![0x03])
        );
        // Unicode passes through as UTF-8.
        assert_eq!(
            key_to_bytes(&plain(KeyCode::Char('é'))),
            Some("é".as_bytes().to_vec())
        );
    }

    #[test]
    fn vt100_screen_renders_processed_output() {
        let mut parser = vt100::Parser::new(4, 20, 0);
        parser.process(b"hello \x1b[31mred\x1b[m");
        let lines = screen_lines(parser.screen());
        assert_eq!(lines.len(), 4);
        let first: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(first.starts_with("hello red"));
    }
}
