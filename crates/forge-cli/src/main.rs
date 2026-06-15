//! `forge` — command-line client for the FORGE daemon.
//!
//! This binary is a thin IPC client. It opens a single connection to the
//! daemon, sends one request, prints the response, and exits. It never
//! starts the daemon on its own (except for the `daemon start` subcommand).

mod commands;
mod ipc_client;
mod output;

use clap::{Parser, Subcommand};
use forge_shared::types::provider::ProviderType;
use output::Renderer;
use uuid::Uuid;

#[derive(Parser)]
#[command(name = "forge", version, about = "FORGE multi-agent workspace CLI")]
pub struct Cli {
    /// Emit machine-readable JSON on stdout.
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Print daemon connectivity + counts.
    Status,
    /// List every session across all workspaces.
    Sessions,
    /// Start a session by ID.
    Start { session_id: Uuid },
    /// Stop a session by ID.
    Stop { session_id: Uuid },
    /// Restart a session by ID.
    Restart { session_id: Uuid },
    /// Switch a session to a different account.
    SwitchAccount {
        session_id: Uuid,
        account_id: Uuid,
    },
    /// Run setup diagnostics.
    Doctor,
    /// Scaffold a forge.workspace.json in the current directory.
    Init {
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        root: Option<String>,
        #[arg(long, value_enum)]
        provider: Option<ProviderTypeArg>,
        #[arg(long)]
        force: bool,
    },
    /// Emit a shell completion script to stdout.
    Completions { shell: String },
    /// Daemon process management.
    Daemon {
        #[command(subcommand)]
        action: DaemonCmd,
    },
    /// List accounts (for parity with the GUI).
    Accounts,
    /// List workspaces.
    Workspaces,
}

#[derive(Subcommand)]
pub enum DaemonCmd {
    /// Spawn the daemon (no-op if already running).
    Start,
    /// Kill the running daemon.
    Stop,
    /// Report whether the daemon is reachable.
    Status,
}

#[derive(clap::ValueEnum, Clone)]
pub enum ProviderTypeArg {
    ClaudeCode,
    Codex,
    Custom,
}

impl From<ProviderTypeArg> for ProviderType {
    fn from(v: ProviderTypeArg) -> Self {
        match v {
            ProviderTypeArg::ClaudeCode => ProviderType::ClaudeCode,
            ProviderTypeArg::Codex => ProviderType::Codex,
            ProviderTypeArg::Custom => ProviderType::Custom,
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let cli = Cli::parse();
    let renderer = if cli.json {
        Renderer::Json
    } else {
        Renderer::Human
    };
    let res: anyhow::Result<()> = match cli.cmd {
        Cmd::Status => commands::status::run(&renderer).await,
        Cmd::Sessions => commands::sessions::run(&renderer).await,
        Cmd::Start { session_id } => commands::start_stop::start(&renderer, session_id).await,
        Cmd::Stop { session_id } => commands::start_stop::stop(&renderer, session_id).await,
        Cmd::Restart { session_id } => commands::start_stop::restart(&renderer, session_id).await,
        Cmd::SwitchAccount { session_id, account_id } => {
            commands::switch_account::run(&renderer, session_id, account_id).await
        }
        Cmd::Doctor => commands::doctor::run(&renderer).await,
        Cmd::Init { name, root, provider, force } => {
            commands::init::run(&renderer, name, root, provider.map(Into::into), force).await
        }
        Cmd::Completions { shell } => commands::completions::run(&renderer, &shell).await,
        Cmd::Daemon { action } => match action {
            DaemonCmd::Start => commands::daemon::start(&renderer).await,
            DaemonCmd::Stop => commands::daemon::stop(&renderer).await,
            DaemonCmd::Status => commands::daemon::status(&renderer).await,
        },
        Cmd::Accounts => list_accounts(&renderer).await,
        Cmd::Workspaces => list_workspaces(&renderer).await,
    };
    if let Err(e) = res {
        eprintln!("error: {}", e);
        std::process::exit(1);
    }
}

async fn list_accounts(renderer: &Renderer) -> anyhow::Result<()> {
    use forge_shared::ipc::{IpcRequest, IpcResponse};
    let resp = ipc_client::call(IpcRequest::ListAccounts)
        .await
        .map_err(anyhow::Error::msg)?;
    match resp {
        IpcResponse::Accounts(v) => {
            renderer.write(&v)?;
            renderer.write_human("")?;
            renderer.write_human(format!("{:<36}  {:<14}  {}", "ID", "PROVIDER", "LABEL"))?;
            for a in &v {
                renderer.write_human(format!(
                    "{:<36}  {:<14}  {}",
                    a.id,
                    format!("{:?}", a.provider),
                    a.label
                ))?;
            }
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

async fn list_workspaces(renderer: &Renderer) -> anyhow::Result<()> {
    use forge_shared::ipc::{IpcRequest, IpcResponse};
    let resp = ipc_client::call(IpcRequest::ListWorkspaces)
        .await
        .map_err(anyhow::Error::msg)?;
    match resp {
        IpcResponse::Workspaces(v) => {
            renderer.write(&v)?;
            renderer.write_human("")?;
            renderer.write_human(format!("{:<36}  {}", "ID", "NAME"))?;
            for w in &v {
                renderer.write_human(format!("{:<36}  {}", w.id, w.name))?;
            }
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}