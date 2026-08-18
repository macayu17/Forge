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
use forge_shared::types::snapshot::SnapshotType;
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
    /// Manage workspace snapshots.
    Snapshot {
        #[command(subcommand)]
        action: SnapshotCmd,
    },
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
    /// Force a flush of every active session scrollback to disk.
    Flush,
    /// Print the daemon current health snapshot.
    Health,
    /// Print recent resource snapshots for a session.
    Resources { session_id: Uuid },
    /// Switch a session to a different account.
    SwitchAccount { session_id: Uuid, account_id: Uuid },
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
    /// Manage workspaces on the daemon.
    Workspace {
        #[command(subcommand)]
        action: WorkspaceCmd,
    },
    /// Manage accounts (add via OAuth, list, delete).
    Account {
        #[command(subcommand)]
        action: AccountCmd,
    },
}

#[derive(Subcommand)]
pub enum WorkspaceCmd {
    /// Create a new workspace on the daemon.
    Create {
        name: String,
        #[arg(long)]
        root: String,
        #[arg(long, value_enum)]
        provider: Option<ProviderTypeArg>,
    },
    /// List all workspaces.
    List,
}

#[derive(Subcommand)]
pub enum AccountCmd {
    /// Sign in to a provider via OAuth and save the new
    /// account to the keychain. Opens your default browser.
    Login {
        #[arg(long, value_enum)]
        provider: ProviderTypeArg,
        /// Friendly label for the new account.
        #[arg(long, default_value = "")]
        label: String,
    },
    /// Delete an account by id (removes it from the keychain
    /// and from the daemon's account table).
    Logout {
        /// Account id to delete.
        account_id: Uuid,
    },
}

#[derive(Subcommand)]
pub enum SnapshotCmd {
    /// Create a snapshot of a workspace (metadata only).
    Create {
        workspace_id: Uuid,
        name: String,
        #[arg(long, default_value = "")]
        notes: String,
        #[arg(long, value_enum, default_value_t = SnapshotTypeArg::GitStash)]
        snapshot_type: SnapshotTypeArg,
    },
    /// List snapshots for a workspace.
    List { workspace_id: Uuid },
    /// Get a single snapshot by id.
    Get { snapshot_id: Uuid },
    /// Delete a snapshot by id.
    Delete { snapshot_id: Uuid },
}

#[derive(clap::ValueEnum, Clone, Debug)]
pub enum SnapshotTypeArg {
    GitStash,
    Tarball,
    Full,
}

#[derive(Subcommand)]
pub enum DaemonCmd {
    /// Spawn the daemon (no-op if already running). The new
    /// daemon process is detached from this CLI so it
    /// survives the CLI exiting.
    Start,
    /// Ask the running daemon to flush state and exit
    /// cleanly. Falls back to a forced process kill if the
    /// daemon does not respond.
    Stop,
    /// Report whether the daemon is reachable.
    Status,
    /// Send a single liveness probe. The daemon replies with
    /// its process start time. Exit 0 if the daemon is
    /// reachable, 1 otherwise.
    Ping,
}

impl From<SnapshotTypeArg> for SnapshotType {
    fn from(v: SnapshotTypeArg) -> Self {
        match v {
            SnapshotTypeArg::GitStash => SnapshotType::GitStash,
            SnapshotTypeArg::Tarball => SnapshotType::Tarball,
            SnapshotTypeArg::Full => SnapshotType::Full,
        }
    }
}

#[derive(clap::ValueEnum, Clone, Debug)]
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
        Cmd::Flush => commands::flush::run(&renderer).await,
        Cmd::Health => commands::health::run(&renderer).await,
        Cmd::Resources { session_id } => commands::resources::run(&renderer, session_id).await,
        Cmd::SwitchAccount {
            session_id,
            account_id,
        } => commands::switch_account::run(&renderer, session_id, account_id).await,
        Cmd::Doctor => commands::doctor::run(&renderer).await,
        Cmd::Init {
            name,
            root,
            provider,
            force,
        } => commands::init::run(&renderer, name, root, provider.map(Into::into), force).await,
        Cmd::Completions { shell } => commands::completions::run(&renderer, &shell).await,
        Cmd::Snapshot { action } => match action {
            SnapshotCmd::Create {
                workspace_id,
                name,
                notes,
                snapshot_type,
            } => {
                commands::snapshot::create(
                    &renderer,
                    workspace_id,
                    name,
                    notes,
                    snapshot_type.into(),
                )
                .await
            }
            SnapshotCmd::List { workspace_id } => {
                commands::snapshot::list(&renderer, workspace_id).await
            }
            SnapshotCmd::Get { snapshot_id } => {
                commands::snapshot::get(&renderer, snapshot_id).await
            }
            SnapshotCmd::Delete { snapshot_id } => {
                commands::snapshot::delete(&renderer, snapshot_id).await
            }
        },
        Cmd::Daemon { action } => match action {
            DaemonCmd::Start => commands::daemon::start(&renderer).await,
            DaemonCmd::Stop => commands::daemon::stop(&renderer).await,
            DaemonCmd::Status => commands::daemon::status(&renderer).await,
            DaemonCmd::Ping => commands::daemon::ping(&renderer).await,
        },
        Cmd::Accounts => list_accounts(&renderer).await,
        Cmd::Workspace { action } => match action {
            WorkspaceCmd::Create {
                name,
                root,
                provider,
            } => {
                commands::workspaces::create(&renderer, name, root, provider.map(Into::into)).await
            }
            WorkspaceCmd::List => list_workspaces(&renderer).await,
        },
        Cmd::Account { action } => match action {
            AccountCmd::Login { provider, label } => {
                let resolved_label = if label.is_empty() {
                    let kind_str = format!("{:?}", provider).to_lowercase();
                    format!("oauth {}", kind_str)
                } else {
                    label
                };
                commands::account::login(&renderer, provider.into(), resolved_label).await
            }
            AccountCmd::Logout { account_id } => {
                commands::account::logout(&renderer, account_id).await
            }
        },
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
            renderer.write_human("ID                                   PROVIDER        LABEL")?;
            for a in &v {
                let provider_dbg = format!("{:?}", a.provider);
                renderer.write_human(format!("{}  {}  {}", a.id, provider_dbg, a.label))?;
            }
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::Error::msg(message)),
        _ => Err(anyhow::Error::msg("")),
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
            renderer.write_human("ID                                   NAME")?;
            for w in &v {
                renderer.write_human(format!("{}  {}", w.id, w.name))?;
            }
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::Error::msg(message)),
        _ => Err(anyhow::Error::msg("")),
    }
}
