use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::provider::ProviderType;

/// Full account record stored in the database.
/// The `credential_ref` is a keychain reference, NOT the raw secret.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub label: String,
    pub provider: ProviderType,
    /// Keychain reference key — used to look up the actual secret
    /// from the OS credential store. Format: "FORGE.account.{provider}.{id}"
    pub credential_ref: String,
    pub is_active: bool,
    pub fallback_order: i32,
    pub added_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// Account summary safe to send to the frontend.
/// Contains a masked key preview instead of the credential reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountSummary {
    pub id: Uuid,
    pub label: String,
    pub provider: ProviderType,
    /// Masked key preview, e.g., "sk-ant-...7x2F"
    pub masked_key: String,
    pub is_active: bool,
    pub fallback_order: i32,
    pub added_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}
