use anyhow::{Context, Result};
use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::path::Path;
use uuid::Uuid;

use forge_shared::types::account::Account;
use forge_shared::types::session::{SessionConfig, SessionState, SessionStatus};
use forge_shared::types::snapshot::{SnapshotType, WorkspaceSnapshot};
use forge_shared::types::workspace::WorkspaceConfig;

/// Schema version stored in `app_settings` under key `schema_version`.
/// Bumped when a backwards-incompatible migration is added.
const SCHEMA_VERSION: i32 = 1;

/// Application settings record (key/value, JSON value).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSetting {
    pub key: String,
    pub value: serde_json::Value,
    pub updated_at: chrono::DateTime<Utc>,
}

/// Per-workspace UI layout (split-pane sizes, active session, etc.).
/// The JSON shape is owned by the frontend; the daemon just stores it
/// and returns it verbatim.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceLayout {
    pub workspace_id: Uuid,
    pub layout_json: serde_json::Value,
    pub updated_at: chrono::DateTime<Utc>,
}

/// Activity event row, used for the session history / replay log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub id: Uuid,
    pub workspace_id: Option<Uuid>,
    pub session_id: Option<Uuid>,
    pub event_type: String,
    pub payload_json: Option<String>,
    pub timestamp: chrono::DateTime<Utc>,
}

pub struct Database {
    pool: sqlx::SqlitePool,
}

impl Database {
    pub async fn new(data_dir: &Path) -> Result<Self> {
        let db_path = data_dir.join("FORGE.db");
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).context("Failed to create data directory")?;
        }
        let opts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(db_path.clone())
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .synchronous(sqlx::sqlite::SqliteSynchronous::Normal)
            .busy_timeout(std::time::Duration::from_secs(5));
        let pool = sqlx::SqlitePool::connect_with(opts)
            .await
            .context("Failed to open FORGE.db")?;
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("Failed to run migrations")?;
        // Record the schema version we migrated to so we can detect drift
        // on next launch.
        sqlx::query(
            "INSERT OR REPLACE INTO app_settings (key, value_json, updated_at) VALUES (?, ?, ?)",
        )
        .bind("schema_version")
        .bind(serde_json::json!(SCHEMA_VERSION).to_string())
        .bind(Utc::now().timestamp_millis())
        .execute(&pool)
        .await?;
        Ok(Self { pool })
    }

    // --- Workspaces ---

    pub async fn insert_workspace(&self, config: &WorkspaceConfig) -> Result<()> {
        let tags_json = serde_json::to_string(&config.tags)?;
        let default_provider = config
            .default_provider
            .as_ref()
            .map(|p| serde_json::to_string(p).unwrap_or_default());
        let default_account_id = config
            .default_account_id
            .map(|id| id.to_string());
        sqlx::query(
            r#"
            INSERT INTO workspaces (
                id, name, root_directory, icon, color, tags_json, description,
                default_provider, default_account_id,
                git_config_json, snapshot_policy_json, resource_limits_json,
                config_prev, created_at, updated_at, last_opened_at, archived
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(config.id.to_string())
        .bind(&config.name)
        .bind(&config.root_directory)
        .bind(config.icon.as_deref().unwrap_or("📁"))
        .bind(config.color.as_deref().unwrap_or("#6366f1"))
        .bind(&tags_json)
        .bind(config.description.as_deref().unwrap_or(""))
        .bind(default_provider)
        .bind(default_account_id)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(config.created_at.timestamp_millis())
        .bind(config.updated_at.timestamp_millis())
        .bind(config.last_opened_at.map(|t| t.timestamp_millis()).unwrap_or(0))
        .bind(if config.archived { 1 } else { 0 })
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_workspace(&self, id: Uuid) -> Result<Option<WorkspaceConfig>> {
        let row = sqlx::query("SELECT * FROM workspaces WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(workspace_from_row).transpose()?)
    }

    pub async fn list_workspaces(&self) -> Result<Vec<WorkspaceConfig>> {
        let rows = sqlx::query("SELECT * FROM workspaces ORDER BY last_opened_at DESC")
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(workspace_from_row).collect()
    }

    pub async fn update_workspace(&self, config: &WorkspaceConfig) -> Result<()> {
        // Backup old config
        let prev_json = serde_json::to_string(config)?;
        let tags_json = serde_json::to_string(&config.tags)?;
        let default_provider = config
            .default_provider
            .as_ref()
            .map(|p| serde_json::to_string(p).unwrap_or_default());
        let default_account_id = config.default_account_id.map(|id| id.to_string());
        sqlx::query(
            r#"
            UPDATE workspaces SET
                name = ?, root_directory = ?, icon = ?, color = ?, tags_json = ?,
                description = ?, default_provider = ?, default_account_id = ?,
                config_prev = ?, updated_at = ?, last_opened_at = ?, archived = ?
            WHERE id = ?
            "#,
        )
        .bind(&config.name)
        .bind(&config.root_directory)
        .bind(config.icon.as_deref().unwrap_or("📁"))
        .bind(config.color.as_deref().unwrap_or("#6366f1"))
        .bind(&tags_json)
        .bind(config.description.as_deref().unwrap_or(""))
        .bind(default_provider)
        .bind(default_account_id)
        .bind(prev_json)
        .bind(config.updated_at.timestamp_millis())
        .bind(config.last_opened_at.map(|t| t.timestamp_millis()).unwrap_or(0))
        .bind(if config.archived { 1 } else { 0 })
        .bind(config.id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete_workspace(&self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM workspaces WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // --- Layout persistence ---

    /// Save the layout JSON for a workspace. The JSON shape is owned
    /// by the frontend (split-pane sizes, active session id, etc.) and
    /// is stored verbatim.
    pub async fn upsert_layout(
        &self,
        workspace_id: Uuid,
        layout_json: &serde_json::Value,
    ) -> Result<()> {
        let layout_str = serde_json::to_string(layout_json)?;
        sqlx::query(
            r#"
            INSERT INTO layout_configs (workspace_id, layout_json, updated_at)
            VALUES (?, ?, ?)
            ON CONFLICT(workspace_id) DO UPDATE SET
                layout_json = excluded.layout_json,
                updated_at  = excluded.updated_at
            "#,
        )
        .bind(workspace_id.to_string())
        .bind(&layout_str)
        .bind(Utc::now().timestamp_millis())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_layout(&self, workspace_id: Uuid) -> Result<Option<WorkspaceLayout>> {
        let row = sqlx::query("SELECT * FROM layout_configs WHERE workspace_id = ?")
            .bind(workspace_id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        let row = match row {
            Some(r) => r,
            None => return Ok(None),
        };
        let id_str: String = row.get("workspace_id");
        let id = Uuid::parse_str(&id_str).context("Invalid workspace_id in layout_configs")?;
        let layout_str: String = row.get("layout_json");
        let layout_json: serde_json::Value =
            serde_json::from_str(&layout_str).context("Invalid layout JSON in DB")?;
        let updated_millis: i64 = row.get("updated_at");
        Ok(Some(WorkspaceLayout {
            workspace_id: id,
            layout_json,
            updated_at: Utc
                .timestamp_millis_opt(updated_millis)
                .single()
                .unwrap_or_else(Utc::now),
        }))
    }

    pub async fn delete_layout(&self, workspace_id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM layout_configs WHERE workspace_id = ?")
            .bind(workspace_id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // --- Sessions ---

    pub async fn insert_session(&self, config: &SessionConfig) -> Result<()> {
        let args_json = serde_json::to_string(&config.args)?;
        sqlx::query(
            r#"
            INSERT INTO sessions (
                id, workspace_id, name, provider, account_id, command, args_json,
                working_directory, env_overrides_ref, git_worktree, pinned,
                created_at, last_active_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(config.id.to_string())
        .bind(config.workspace_id.to_string())
        .bind(&config.name)
        .bind(serde_json::to_string(&config.provider).unwrap_or_default())
        .bind(config.account_id.map(|id| id.to_string()))
        .bind(&config.command)
        .bind(&args_json)
        .bind(&config.working_directory)
        .bind(Option::<String>::None)
        .bind(config.git_worktree.as_deref())
        .bind(if config.pinned { 1 } else { 0 })
        .bind(config.created_at.timestamp_millis())
        .bind(config.last_active_at.map(|t| t.timestamp_millis()).unwrap_or(0))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn update_session(&self, config: &SessionConfig) -> Result<()> {
        let args_json = serde_json::to_string(&config.args)?;
        sqlx::query(
            r#"
            UPDATE sessions SET
                name = ?, provider = ?, account_id = ?, command = ?,
                args_json = ?, working_directory = ?, env_overrides_ref = ?,
                git_worktree = ?, pinned = ?, last_active_at = ?
            WHERE id = ?
            "#,
        )
        .bind(&config.name)
        .bind(serde_json::to_string(&config.provider).unwrap_or_default())
        .bind(config.account_id.map(|id| id.to_string()))
        .bind(&config.command)
        .bind(&args_json)
        .bind(&config.working_directory)
        .bind(Option::<String>::None)
        .bind(config.git_worktree.as_deref())
        .bind(if config.pinned { 1 } else { 0 })
        .bind(config.last_active_at.map(|t| t.timestamp_millis()).unwrap_or(0))
        .bind(config.id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_session(&self, id: Uuid) -> Result<Option<SessionConfig>> {
        let row = sqlx::query("SELECT * FROM sessions WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        let row = match row {
            Some(r) => r,
            None => return Ok(None),
        };
        session_from_row(row).map(Some)
    }

    pub async fn list_sessions(&self, workspace_id: Uuid) -> Result<Vec<SessionConfig>> {
        let rows = sqlx::query("SELECT * FROM sessions WHERE workspace_id = ? ORDER BY pinned DESC, created_at ASC")
            .bind(workspace_id.to_string())
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(session_from_row).collect()
    }

    pub async fn list_all_sessions(&self) -> Result<Vec<SessionConfig>> {
        let rows = sqlx::query("SELECT * FROM sessions ORDER BY workspace_id, pinned DESC, created_at ASC")
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(session_from_row).collect()
    }

    pub async fn delete_session(&self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // --- Session state ---

    pub async fn upsert_session_state(&self, state: &SessionState) -> Result<()> {
        let token_usage = state
            .token_usage
            .as_ref()
            .map(|t| serde_json::to_string(t).unwrap_or_default());
        sqlx::query(
            r#"
            INSERT INTO session_states (
                session_id, status, pid, pty_id, scrollback_path,
                last_exit_code, account_last_used, cpu_percent, memory_mb,
                token_usage_json, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(session_id) DO UPDATE SET
                status = excluded.status,
                pid = excluded.pid,
                pty_id = excluded.pty_id,
                scrollback_path = excluded.scrollback_path,
                last_exit_code = excluded.last_exit_code,
                account_last_used = excluded.account_last_used,
                cpu_percent = excluded.cpu_percent,
                memory_mb = excluded.memory_mb,
                token_usage_json = excluded.token_usage_json,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(state.session_id.to_string())
        .bind(serde_json::to_string(&state.status).unwrap_or_default())
        .bind(state.pid)
        .bind(state.pty_id.as_deref())
        .bind(Option::<String>::None)
        .bind(state.last_exit_code)
        .bind(Option::<String>::None)
        .bind(None::<f64>)
        .bind(None::<i64>)
        .bind(token_usage)
        .bind(Utc::now().timestamp_millis())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_session_state(&self, session_id: Uuid) -> Result<Option<SessionState>> {
        let row = sqlx::query("SELECT * FROM session_states WHERE session_id = ?")
            .bind(session_id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        let row = match row {
            Some(r) => r,
            None => return Ok(None),
        };
        session_state_from_row(row).map(Some)
    }

    pub async fn list_session_states(&self) -> Result<Vec<SessionState>> {
        let rows = sqlx::query("SELECT * FROM session_states")
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(session_state_from_row).collect()
    }

    // --- Accounts ---

    pub async fn insert_account(&self, account: &Account) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO accounts (
                id, label, provider, credential_ref, is_active,
                fallback_order, added_at, last_used_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(account.id.to_string())
        .bind(&account.label)
        .bind(serde_json::to_string(&account.provider).unwrap_or_default())
        .bind(&account.credential_ref)
        .bind(if account.is_active { 1 } else { 0 })
        .bind(account.fallback_order)
        .bind(account.added_at.timestamp_millis())
        .bind(account.last_used_at.map(|t| t.timestamp_millis()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_account(&self, id: Uuid) -> Result<Option<Account>> {
        let row = sqlx::query("SELECT * FROM accounts WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        let row = match row {
            Some(r) => r,
            None => return Ok(None),
        };
        account_from_row(row).map(Some)
    }

    pub async fn list_accounts(&self) -> Result<Vec<Account>> {
        let rows = sqlx::query("SELECT * FROM accounts ORDER BY fallback_order ASC, added_at ASC")
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(account_from_row).collect()
    }

    pub async fn update_account_last_used(&self, id: Uuid, at: chrono::DateTime<Utc>) -> Result<()> {
        sqlx::query("UPDATE accounts SET last_used_at = ? WHERE id = ?")
            .bind(at.timestamp_millis())
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_account(&self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM accounts WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // --- App settings ---

    pub async fn get_setting(&self, key: &str) -> Result<Option<AppSetting>> {
        let row = sqlx::query("SELECT * FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        let row = match row {
            Some(r) => r,
            None => return Ok(None),
        };
        let value_str: String = row.get("value_json");
        let value: serde_json::Value = serde_json::from_str(&value_str)
            .context("Invalid value_json in app_settings")?;
        let updated_millis: i64 = row.get("updated_at");
        Ok(Some(AppSetting {
            key: row.get("key"),
            value,
            updated_at: Utc
                .timestamp_millis_opt(updated_millis)
                .single()
                .unwrap_or_else(Utc::now),
        }))
    }

    pub async fn set_setting(&self, key: &str, value: &serde_json::Value) -> Result<()> {
        let value_str = serde_json::to_string(value)?;
        sqlx::query(
            r#"
            INSERT INTO app_settings (key, value_json, updated_at)
            VALUES (?, ?, ?)
            ON CONFLICT(key) DO UPDATE SET
                value_json = excluded.value_json,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(key)
        .bind(&value_str)
        .bind(Utc::now().timestamp_millis())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_settings(&self) -> Result<Vec<AppSetting>> {
        let rows = sqlx::query("SELECT * FROM app_settings")
            .fetch_all(&self.pool)
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let value_str: String = row.get("value_json");
            let value: serde_json::Value = serde_json::from_str(&value_str)
                .context("Invalid value_json in app_settings")?;
            let updated_millis: i64 = row.get("updated_at");
            out.push(AppSetting {
                key: row.get("key"),
                value,
                updated_at: Utc
                    .timestamp_millis_opt(updated_millis)
                    .single()
                    .unwrap_or_else(Utc::now),
            });
        }
        Ok(out)
    }

    // --- Activity Events ---

    pub async fn insert_event(&self, event: &ActivityEvent) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO activity_events (
                id, workspace_id, session_id, event_type, payload_json, timestamp
            ) VALUES (?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(event.id.to_string())
        .bind(event.workspace_id.map(|id| id.to_string()))
        .bind(event.session_id.map(|id| id.to_string()))
        .bind(&event.event_type)
        .bind(&event.payload_json)
        .bind(event.timestamp.timestamp_millis())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
    // --- Snapshots ---

    pub async fn insert_snapshot(&self, snap: &WorkspaceSnapshot) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO workspace_snapshots (
                id, workspace_id, name, notes, snapshot_type, snapshot_path, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(snap.id.to_string())
        .bind(snap.workspace_id.to_string())
        .bind(&snap.name)
        .bind(&snap.notes)
        .bind(snap.snapshot_type.to_string())
        .bind(snap.snapshot_path.as_deref())
        .bind(snap.created_at.timestamp_millis())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_snapshots(&self, workspace_id: Uuid) -> Result<Vec<WorkspaceSnapshot>> {
        let rows = sqlx::query(
            r#"
            SELECT id, workspace_id, name, notes, snapshot_type, snapshot_path, created_at
            FROM workspace_snapshots
            WHERE workspace_id = ?
            ORDER BY created_at DESC
            "#,
        )
        .bind(workspace_id.to_string())
        .fetch_all(&self.pool)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(snapshot_from_row(&row)?);
        }
        Ok(out)
    }

    pub async fn get_snapshot(&self, id: Uuid) -> Result<Option<WorkspaceSnapshot>> {
        let row = sqlx::query(
            r#"
            SELECT id, workspace_id, name, notes, snapshot_type, snapshot_path, created_at
            FROM workspace_snapshots
            WHERE id = ?
            "#,
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        match row {
            Some(r) => Ok(Some(snapshot_from_row(&r)?)),
            None => Ok(None),
        }
    }

    pub async fn delete_snapshot(&self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM workspace_snapshots WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn workspace_from_row(row: sqlx::sqlite::SqliteRow) -> Result<WorkspaceConfig> {
    let id: String = row.get("id");
    let id = Uuid::parse_str(&id).context("Invalid workspace id in DB")?;
    let tags_str: String = row.get("tags_json");
    let tags: Vec<String> = serde_json::from_str(&tags_str).unwrap_or_default();
    let default_provider: Option<String> = row.get("default_provider");
    let default_provider = default_provider
        .and_then(|s| serde_json::from_str::<forge_shared::types::provider::ProviderType>(&s).ok());
    let default_account_id: Option<String> = row.get("default_account_id");
    let default_account_id = default_account_id.and_then(|s| Uuid::parse_str(&s).ok());
    let created_millis: i64 = row.get("created_at");
    let updated_millis: i64 = row.get("updated_at");
    let last_opened_millis: i64 = row.get("last_opened_at");
    let icon: Option<String> = row.get("icon");
    let color: Option<String> = row.get("color");
    Ok(WorkspaceConfig {
        id,
        name: row.get("name"),
        root_directory: row.get("root_directory"),
        icon: icon.filter(|s| !s.is_empty()),
        color: color.filter(|s| !s.is_empty()),
        tags,
        description: row
            .get::<Option<String>, _>("description")
            .filter(|s| !s.is_empty()),
        default_provider,
        default_account_id,
        created_at: Utc
            .timestamp_millis_opt(created_millis)
            .single()
            .unwrap_or_else(Utc::now),
        updated_at: Utc
            .timestamp_millis_opt(updated_millis)
            .single()
            .unwrap_or_else(Utc::now),
        last_opened_at: Utc
            .timestamp_millis_opt(last_opened_millis)
            .single(),
        archived: row.get::<i32, _>("archived") != 0,
    })
}
fn session_from_row(row: sqlx::sqlite::SqliteRow) -> Result<SessionConfig> {
    let id: String = row.get("id");
    let id = Uuid::parse_str(&id).context("Invalid session id in DB")?;
    let workspace_id: String = row.get("workspace_id");
    let workspace_id =
        Uuid::parse_str(&workspace_id).context("Invalid workspace_id in DB")?;
    let account_id: Option<String> = row.get("account_id");
    let account_id = account_id.and_then(|s| Uuid::parse_str(&s).ok());
    let args_str: String = row.get("args_json");
    let args: Vec<String> = serde_json::from_str(&args_str).unwrap_or_default();
    let provider_str: String = row.get("provider");
    let provider = serde_json::from_str(&provider_str)
        .unwrap_or(forge_shared::types::provider::ProviderType::Custom);
    let created_millis: i64 = row.get("created_at");
    let last_active_millis: i64 = row.get("last_active_at");
    Ok(SessionConfig {
        id,
        workspace_id,
        name: row.get("name"),
        provider,
        account_id,
        command: row.get("command"),
        args,
        working_directory: row.get("working_directory"),
        git_worktree: row.get("git_worktree"),
        pinned: row.get::<i32, _>("pinned") != 0,
        created_at: Utc
            .timestamp_millis_opt(created_millis)
            .single()
            .unwrap_or_else(Utc::now),
        last_active_at: Utc.timestamp_millis_opt(last_active_millis).single(),
    })
}

fn session_state_from_row(row: sqlx::sqlite::SqliteRow) -> Result<SessionState> {
    let session_id: String = row.get("session_id");
    let session_id =
        Uuid::parse_str(&session_id).context("Invalid session_id in DB")?;
    let status_str: String = row.get("status");
    let status: SessionStatus = serde_json::from_str(&status_str)
        .unwrap_or(SessionStatus::Stopped);
    let token_usage_str: Option<String> = row.get("token_usage_json");
    let token_usage = token_usage_str.and_then(|s| serde_json::from_str(&s).ok());
    Ok(SessionState {
        session_id,
        status,
        pid: row.get("pid"),
        pty_id: row.get("pty_id"),
        scrollback_size: 0,
        last_exit_code: row.get("last_exit_code"),
        token_usage,
    })
}

fn account_from_row(row: sqlx::sqlite::SqliteRow) -> Result<Account> {
    let id: String = row.get("id");
    let id = Uuid::parse_str(&id).context("Invalid account id in DB")?;
    let provider_str: String = row.get("provider");
    let provider = serde_json::from_str(&provider_str)
        .unwrap_or(forge_shared::types::provider::ProviderType::Custom);
    let added_at_millis: i64 = row.get("added_at");
    let last_used_at_millis: Option<i64> = row.get("last_used_at");
    Ok(Account {
        id,
        label: row.get("label"),
        provider,
        credential_ref: row.get("credential_ref"),
        is_active: row.get::<i32, _>("is_active") != 0,
        fallback_order: row.get("fallback_order"),
        added_at: Utc
            .timestamp_millis_opt(added_at_millis)
            .single()
            .unwrap_or_else(Utc::now),
        last_used_at: last_used_at_millis
            .and_then(|t| Utc.timestamp_millis_opt(t).single()),
    })
}

fn snapshot_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<WorkspaceSnapshot> {
    let id: String = row.get("id");
    let id = Uuid::parse_str(&id).context("Invalid snapshot id in DB")?;
    let workspace_id: String = row.get("workspace_id");
    let workspace_id = Uuid::parse_str(&workspace_id).context("Invalid workspace_id in DB")?;
    let type_str: String = row.get("snapshot_type");
    let snapshot_type: SnapshotType = type_str.parse().unwrap_or(SnapshotType::GitStash);
    let created_at_millis: i64 = row.get("created_at");
    Ok(WorkspaceSnapshot {
        id,
        workspace_id,
        name: row.get("name"),
        notes: row.get("notes"),
        snapshot_type,
        snapshot_path: row.get("snapshot_path"),
        created_at: Utc
            .timestamp_millis_opt(created_at_millis)
            .single()
            .unwrap_or_else(Utc::now),
    })
}
