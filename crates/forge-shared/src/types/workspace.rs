use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::provider::ProviderType;

/// Complete workspace configuration persisted in the database.
/// Maps to PRD Section 10.1.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceConfig {
    pub id: Uuid,
    pub name: String,
    pub root_directory: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub tags: Vec<String>,
    pub description: Option<String>,
    pub default_provider: Option<ProviderType>,
    pub default_account_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_opened_at: Option<DateTime<Utc>>,
    pub archived: bool,
}

/// Payload for creating a new workspace.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateWorkspacePayload {
    pub name: String,
    pub root_directory: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub tags: Option<Vec<String>>,
    pub description: Option<String>,
    pub default_provider: Option<ProviderType>,
    pub default_account_id: Option<Uuid>,
}
