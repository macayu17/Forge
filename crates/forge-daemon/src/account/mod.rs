pub mod credential_store;

use anyhow::{Context, Result};
use chrono::Utc;
use std::sync::Arc;
use uuid::Uuid;

use forge_shared::types::{
    account::{Account, AccountSummary},
    provider::{CredentialInjection, ProviderType},
};

use crate::db::Database;
use self::credential_store::CredentialStore;

/// Manages account credentials securely.
pub struct AccountManager {
    db: Arc<Database>,
    credential_store: Box<dyn CredentialStore>,
}

impl AccountManager {
    pub fn new(db: Arc<Database>, credential_store: Box<dyn CredentialStore>) -> Self {
        Self {
            db,
            credential_store,
        }
    }

    /// Add a new account.
    pub async fn add_account(
        &self,
        label: String,
        provider: ProviderType,
        api_key: String,
    ) -> Result<Account> {
        let id = Uuid::new_v4();
        let credential_ref = format!("FORGE.account.{:?}.{}", provider, id);

        // Store in OS keychain FIRST
        self.credential_store
            .set(&credential_ref, &id.to_string(), &api_key)
            .context("Failed to store credential in OS keychain")?;

        let account = Account {
            id,
            label,
            provider,
            credential_ref,
            is_active: true,
            fallback_order: 0,
            added_at: Utc::now(),
            last_used_at: None,
        };

        // Store metadata in SQLite
        if let Err(e) = self.db.insert_account(&account).await {
            // Rollback keychain if DB fails
            let _ = self
                .credential_store
                .delete(&account.credential_ref, &id.to_string());
            return Err(e).context("Failed to store account metadata in database");
        }

        Ok(account)
    }

    /// Delete an account.
    pub async fn delete_account(&self, id: Uuid) -> Result<()> {
        if let Some(account) = self.db.get_account(id).await? {
            // Delete from keychain
            self.credential_store
                .delete(&account.credential_ref, &id.to_string())
                .context("Failed to delete credential from OS keychain")?;

            // Delete from database
            self.db.delete_account(id).await?;
        }
        Ok(())
    }

    /// List all accounts, returning safe summaries without secrets.
    pub async fn list_accounts(&self) -> Result<Vec<AccountSummary>> {
        let accounts = self.db.list_accounts().await?;
        let mut summaries = Vec::with_capacity(accounts.len());

        for account in accounts {
            let masked_key = match self
                .credential_store
                .get(&account.credential_ref, &account.id.to_string())
            {
                Ok(Some(key)) => Self::mask_key(&key),
                Ok(None) => "MISSING_KEY".to_string(),
                Err(_) => "ERROR".to_string(),
            };

            summaries.push(AccountSummary {
                id: account.id,
                label: account.label,
                provider: account.provider,
                masked_key,
                is_active: account.is_active,
                fallback_order: account.fallback_order,
                added_at: account.added_at,
                last_used_at: account.last_used_at,
            });
        }

        Ok(summaries)
    }

    /// Update the last used timestamp for an account.
    pub async fn update_last_used(&self, id: Uuid) -> Result<()> {
        self.db.update_account_last_used(id, Utc::now()).await?;
        Ok(())
    }

    /// Get a CredentialInjection for spawning a PTY.
    /// This retrieves the raw API key. It MUST NOT be logged or persisted.
    pub async fn get_credential_injection(
        &self,
        account_id: Uuid,
    ) -> Result<Option<CredentialInjection>> {
        let account = match self.db.get_account(account_id).await? {
            Some(a) => a,
            None => return Ok(None),
        };

        let secret = match self
            .credential_store
            .get(&account.credential_ref, &account_id.to_string())?
        {
            Some(s) => s,
            None => return Ok(None),
        };

        let env_var_key = match account.provider {
            ProviderType::ClaudeCode => "ANTHROPIC_API_KEY".to_string(),
            ProviderType::Codex => "OPENAI_API_KEY".to_string(),
            ProviderType::Custom => "CUSTOM_API_KEY".to_string(),
        };

        Ok(Some(CredentialInjection {
            key: env_var_key,
            value: secret,
        }))
    }

    /// Creates a masked version of a key (e.g. `sk-ant-...7x2F`)
    fn mask_key(key: &str) -> String {
        if key.len() <= 10 {
            return "***".to_string();
        }
        let prefix = &key[0..6];
        let suffix = &key[key.len() - 4..];
        format!("{}...{}", prefix, suffix)
    }
}
