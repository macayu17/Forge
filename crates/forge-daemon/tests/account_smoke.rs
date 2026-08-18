//! Tests for `AccountManager`: full add / list / delete / get-injection cycle
//! using an in-process fake credential store. This avoids touching the real
//! Windows credential store (which is per-user, persistent, and noisy in CI).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use forge_daemon::account::AccountManager;
use forge_daemon::account::credential_store::CredentialStore;
use forge_daemon::db::Database;
use forge_shared::types::provider::ProviderType;
use uuid::Uuid;

#[derive(Default)]
struct FakeCredentialStore {
    inner: Mutex<HashMap<(String, String), String>>,
}

impl CredentialStore for FakeCredentialStore {
    fn set(&self, service: &str, account: &str, secret: &str) -> Result<()> {
        self.inner.lock().unwrap().insert(
            (service.to_string(), account.to_string()),
            secret.to_string(),
        );
        Ok(())
    }
    fn get(&self, service: &str, account: &str) -> Result<Option<String>> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .get(&(service.to_string(), account.to_string()))
            .cloned())
    }
    fn delete(&self, service: &str, account: &str) -> Result<()> {
        self.inner
            .lock()
            .unwrap()
            .remove(&(service.to_string(), account.to_string()));
        Ok(())
    }
}

#[tokio::test]
async fn add_account_stores_credential_and_metadata() {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let fake = Arc::new(FakeCredentialStore::default());
    // We need both the manager (which owns a Box<dyn>) AND a way to inspect
    // the same backing map. The manager gets a boxed trait object that points
    // at the same inner Mutex<HashMap> via the Arc. Easiest: have the trait
    // impl hold the Arc, not be the Arc itself.
    let store_handle = Arc::clone(&fake);
    struct SharedStore(Arc<FakeCredentialStore>);
    impl CredentialStore for SharedStore {
        fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
            self.0.set(s, a, v)
        }
        fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
            self.0.get(s, a)
        }
        fn delete(&self, s: &str, a: &str) -> Result<()> {
            self.0.delete(s, a)
        }
    }
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(SharedStore(store_handle)));

    let acc = mgr
        .add_account(
            "primary".to_string(),
            ProviderType::ClaudeCode,
            "sk-ant-test-1234567890".to_string(),
        )
        .await
        .expect("add_account");
    assert_eq!(acc.label, "primary");
    assert_eq!(acc.provider, ProviderType::ClaudeCode);
    assert!(acc.is_active);

    // Credential is in the fake store
    let stored = fake.get(&acc.credential_ref, &acc.id.to_string()).unwrap();
    assert_eq!(stored.as_deref(), Some("sk-ant-test-1234567890"));

    // List shows the account with a masked key
    let summaries = mgr.list_accounts().await.unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].id, acc.id);
    assert!(
        summaries[0].masked_key.contains("sk-ant"),
        "expected mask to keep prefix, got: {}",
        summaries[0].masked_key
    );
    // And the secret should NOT be in the summary
    assert!(
        !summaries[0].masked_key.contains("1234567890"),
        "secret leaked into summary: {}",
        summaries[0].masked_key
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn get_credential_injection_returns_correct_env_var_per_provider() {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let fake = Arc::new(FakeCredentialStore::default());
    struct SharedStore(Arc<FakeCredentialStore>);
    impl CredentialStore for SharedStore {
        fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
            self.0.set(s, a, v)
        }
        fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
            self.0.get(s, a)
        }
        fn delete(&self, s: &str, a: &str) -> Result<()> {
            self.0.delete(s, a)
        }
    }
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(SharedStore(Arc::clone(&fake))));

    let claude = mgr
        .add_account(
            "claude".to_string(),
            ProviderType::ClaudeCode,
            "sk-ant-x".to_string(),
        )
        .await
        .unwrap();
    let codex = mgr
        .add_account(
            "codex".to_string(),
            ProviderType::Codex,
            "sk-oai-y".to_string(),
        )
        .await
        .unwrap();

    let claude_inj = mgr
        .get_credential_injection(claude.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claude_inj.key, "ANTHROPIC_API_KEY");
    assert_eq!(claude_inj.value, "sk-ant-x");

    let codex_inj = mgr
        .get_credential_injection(codex.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(codex_inj.key, "OPENAI_API_KEY");
    assert_eq!(codex_inj.value, "sk-oai-y");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn get_credential_injection_returns_none_for_unknown_id() {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let fake = Arc::new(FakeCredentialStore::default());
    struct SharedStore(Arc<FakeCredentialStore>);
    impl CredentialStore for SharedStore {
        fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
            self.0.set(s, a, v)
        }
        fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
            self.0.get(s, a)
        }
        fn delete(&self, s: &str, a: &str) -> Result<()> {
            self.0.delete(s, a)
        }
    }
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(SharedStore(Arc::clone(&fake))));

    let res = mgr.get_credential_injection(Uuid::new_v4()).await.unwrap();
    assert!(res.is_none(), "expected None for unknown account id");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_account_removes_credential_and_metadata() {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let fake = Arc::new(FakeCredentialStore::default());
    struct SharedStore(Arc<FakeCredentialStore>);
    impl CredentialStore for SharedStore {
        fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
            self.0.set(s, a, v)
        }
        fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
            self.0.get(s, a)
        }
        fn delete(&self, s: &str, a: &str) -> Result<()> {
            self.0.delete(s, a)
        }
    }
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(SharedStore(Arc::clone(&fake))));

    let acc = mgr
        .add_account(
            "to-delete".to_string(),
            ProviderType::ClaudeCode,
            "sk-del".to_string(),
        )
        .await
        .unwrap();
    assert_eq!(mgr.list_accounts().await.unwrap().len(), 1);

    mgr.delete_account(acc.id).await.unwrap();

    assert_eq!(mgr.list_accounts().await.unwrap().len(), 0);
    let still = fake.get(&acc.credential_ref, &acc.id.to_string()).unwrap();
    assert!(still.is_none(), "credential should be removed from store");

    // Deleting an already-deleted id is a no-op (not an error).
    mgr.delete_account(acc.id).await.unwrap();

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn update_last_used_does_not_change_credential() {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let fake = Arc::new(FakeCredentialStore::default());
    struct SharedStore(Arc<FakeCredentialStore>);
    impl CredentialStore for SharedStore {
        fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
            self.0.set(s, a, v)
        }
        fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
            self.0.get(s, a)
        }
        fn delete(&self, s: &str, a: &str) -> Result<()> {
            self.0.delete(s, a)
        }
    }
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(SharedStore(Arc::clone(&fake))));

    let acc = mgr
        .add_account(
            "use-me".to_string(),
            ProviderType::Codex,
            "sk-z".to_string(),
        )
        .await
        .unwrap();
    let before = mgr.list_accounts().await.unwrap();
    assert!(
        before[0].last_used_at.is_none(),
        "freshly added account has no last_used_at"
    );

    mgr.update_last_used(acc.id).await.unwrap();
    let after = mgr.list_accounts().await.unwrap();
    assert!(
        after[0].last_used_at.is_some(),
        "last_used_at should be set after update"
    );
    // Credential still retrievable
    let inj = mgr.get_credential_injection(acc.id).await.unwrap().unwrap();
    assert_eq!(inj.value, "sk-z");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn masked_key_hides_secret() {
    // This is a regression test against accidentally logging/leaking the key
    // in the summary that goes over IPC to clients.
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let fake = Arc::new(FakeCredentialStore::default());
    struct SharedStore(Arc<FakeCredentialStore>);
    impl CredentialStore for SharedStore {
        fn set(&self, s: &str, a: &str, v: &str) -> Result<()> {
            self.0.set(s, a, v)
        }
        fn get(&self, s: &str, a: &str) -> Result<Option<String>> {
            self.0.get(s, a)
        }
        fn delete(&self, s: &str, a: &str) -> Result<()> {
            self.0.delete(s, a)
        }
    }
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(SharedStore(Arc::clone(&fake))));

    let secret = "sk-ant-verylongkeythatshouldbepartiallyhidden-1234567890ABCDEF";
    let _acc = mgr
        .add_account(
            "mask-test".to_string(),
            ProviderType::ClaudeCode,
            secret.to_string(),
        )
        .await
        .unwrap();
    let summaries = mgr.list_accounts().await.unwrap();
    let masked = &summaries[0].masked_key;
    assert!(
        masked.contains("..."),
        "masked key should contain ellipsis: {}",
        masked
    );
    assert!(
        !masked.contains(&secret[10..]),
        "masked key should not contain secret substring: {}",
        masked
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn workspace_env_set_get_delete_round_trip() {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(FakeCredentialStore::default()));
    let ws_id = Uuid::new_v4();

    // Unset workspace -> empty map.
    assert!(mgr.get_workspace_env(ws_id).is_empty());

    let mut env = HashMap::new();
    env.insert("NODE_ENV".to_string(), "development".to_string());
    env.insert("RUST_LOG".to_string(), "debug".to_string());
    mgr.set_workspace_env(ws_id, &env).expect("set env");

    let back = mgr.get_workspace_env(ws_id);
    assert_eq!(back, env);

    // Another workspace is unaffected.
    assert!(mgr.get_workspace_env(Uuid::new_v4()).is_empty());

    // Setting an empty map deletes the entry.
    mgr.set_workspace_env(ws_id, &HashMap::new())
        .expect("clear env");
    assert!(mgr.get_workspace_env(ws_id).is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn pick_fallback_account_respects_order_and_exclusion() {
    let mut dir = std::env::temp_dir();
    dir.push(format!("FORGE-acct-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Database::new(&dir).await.unwrap());
    let mgr = AccountManager::new(Arc::clone(&db), Box::new(FakeCredentialStore::default()));

    let first = mgr
        .add_account("first".into(), ProviderType::ClaudeCode, "sk-a".into())
        .await
        .unwrap();
    // added_at is stored at millisecond resolution; land the second
    // account in a later millisecond so the tiebreak is deterministic.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = mgr
        .add_account("second".into(), ProviderType::ClaudeCode, "sk-b".into())
        .await
        .unwrap();
    // A Codex account must never be picked for a ClaudeCode session.
    mgr.add_account("other".into(), ProviderType::Codex, "sk-c".into())
        .await
        .unwrap();

    // Same fallback_order (0): added_at breaks the tie -> "first".
    let pick = mgr
        .pick_fallback_account(ProviderType::ClaudeCode, None)
        .await
        .unwrap()
        .expect("some candidate");
    assert_eq!(pick.id, first.id);

    // Excluding the rate-limited account yields the other one.
    let pick = mgr
        .pick_fallback_account(ProviderType::ClaudeCode, Some(first.id))
        .await
        .unwrap()
        .expect("some candidate");
    assert_eq!(pick.id, second.id);

    // No candidates at all -> None.
    let pick = mgr
        .pick_fallback_account(ProviderType::Custom, None)
        .await
        .unwrap();
    assert!(pick.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
