use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

use forge_shared::ipc::IpcEvent;
use forge_shared::types::workspace::{CreateWorkspacePayload, WorkspaceConfig};

use crate::db::{Database, WorkspaceLayout};
use tokio::sync::broadcast;

/// Manages workspace lifecycle (create, load, save, list).
pub struct WorkspaceManager {
    db: Arc<Database>,
    event_tx: broadcast::Sender<IpcEvent>,
}

impl WorkspaceManager {
    pub fn new(db: Arc<Database>, event_tx: broadcast::Sender<IpcEvent>) -> Self {
        Self { db, event_tx }
    }

    /// Create a new workspace.
    pub async fn create_workspace(
        &self,
        payload: CreateWorkspacePayload,
    ) -> Result<WorkspaceConfig> {
        let config = WorkspaceConfig {
            id: Uuid::new_v4(),
            name: payload.name,
            root_directory: payload.root_directory,
            icon: payload.icon,
            color: payload.color,
            tags: payload.tags.unwrap_or_default(),
            description: payload.description,
            default_provider: payload.default_provider,
            default_account_id: payload.default_account_id,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            last_opened_at: Some(Utc::now()),
            archived: false,
        };

        self.db
            .insert_workspace(&config)
            .await
            .context("Failed to insert workspace into DB")?;

        // Broadcast event
        let _ = self.event_tx.send(IpcEvent::WorkspaceUpdated {
            workspace_id: config.id,
        });

        Ok(config)
    }

    /// Update an existing workspace.
    pub async fn update_workspace(
        &self,
        id: Uuid,
        payload: CreateWorkspacePayload,
    ) -> Result<WorkspaceConfig> {
        let mut config = self
            .db
            .get_workspace(id)
            .await?
            .context("Workspace not found")?;

        config.name = payload.name;
        config.root_directory = payload.root_directory;
        config.icon = payload.icon;
        config.color = payload.color;
        if let Some(tags) = payload.tags {
            config.tags = tags;
        }
        config.description = payload.description;
        config.default_provider = payload.default_provider;
        config.default_account_id = payload.default_account_id;
        config.updated_at = Utc::now();

        self.db.update_workspace(&config).await?;

        let _ = self.event_tx.send(IpcEvent::WorkspaceUpdated {
            workspace_id: config.id,
        });

        Ok(config)
    }

    /// Delete a workspace.
    pub async fn delete_workspace(&self, id: Uuid, force: bool) -> Result<()> {
        if !force {
            // Check for running sessions
            let sessions = self.db.list_sessions(id).await?;
            for session in sessions {
                let state = self.db.get_session_state(session.id).await?;
                if let Some(state) = state
                    && state.status == forge_shared::types::session::SessionStatus::Running
                {
                    anyhow::bail!(
                        "Cannot delete workspace: it has running sessions. Use force=true to override."
                    );
                }
            }
        }

        self.db.delete_workspace(id).await?;
        // CASCADE on the foreign key removes the layout row too.
        let _ = self.db.delete_layout(id).await;

        Ok(())
    }

    /// Get a workspace.
    pub async fn get_workspace(&self, id: Uuid) -> Result<Option<WorkspaceConfig>> {
        self.db.get_workspace(id).await
    }

    /// List all workspaces.
    pub async fn list_workspaces(&self) -> Result<Vec<WorkspaceConfig>> {
        self.db.list_workspaces().await
    }

    // --- Layout persistence ---

    /// Save the layout JSON for a workspace. The JSON shape is owned
    /// by the frontend (split-pane sizes, active session id, etc.) and
    /// is stored verbatim.
    pub async fn save_layout(&self, workspace_id: Uuid, layout: Value) -> Result<()> {
        // Touch last_opened_at so workspaces the user actively uses
        // float to the top of the sidebar.
        if let Some(mut ws) = self.db.get_workspace(workspace_id).await? {
            ws.last_opened_at = Some(Utc::now());
            let _ = self.db.update_workspace(&ws).await;
        }
        self.db.upsert_layout(workspace_id, &layout).await
    }

    /// Load the saved layout for a workspace, if any.
    pub async fn get_layout(&self, workspace_id: Uuid) -> Result<Option<WorkspaceLayout>> {
        self.db.get_layout(workspace_id).await
    }
}
