//! Tests for the `provider` module: registry creation, default commands, env
//! var names, rate-limit pattern coverage, and credential injection into
//! the spawned `Command` env.

use chrono::Utc;
use forge_daemon::provider::create_provider_registry;
use forge_shared::types::provider::{CredentialInjection, ProviderType};
use forge_shared::types::session::SessionConfig;
use std::collections::HashSet;
use uuid::Uuid;

fn dummy_session(command: &str, args: &[&str]) -> SessionConfig {
    SessionConfig {
        id: Uuid::new_v4(),
        workspace_id: Uuid::new_v4(),
        name: "test".to_string(),
        provider: ProviderType::ClaudeCode,
        account_id: None,
        command: command.to_string(),
        args: args.iter().map(|s| s.to_string()).collect(),
        working_directory: ".".to_string(),
        git_worktree: None,
        pinned: false,
        created_at: Utc::now(),
        last_active_at: None,
    }
}

#[test]
fn registry_contains_claude_and_codex() {
    let reg = create_provider_registry();
    assert!(reg.contains_key(&ProviderType::ClaudeCode));
    assert!(reg.contains_key(&ProviderType::Codex));
    assert_eq!(reg.len(), 2);
}

#[test]
fn registry_providers_have_distinct_names_and_env_vars() {
    let reg = create_provider_registry();
    let names: Vec<&str> = reg.values().map(|p| p.name()).collect();
    let env_vars: Vec<&str> = reg.values().map(|p| p.env_var_name()).collect();
    let unique_names: HashSet<&&str> = names.iter().collect();
    let unique_env: HashSet<&&str> = env_vars.iter().collect();
    assert_eq!(
        unique_names.len(),
        names.len(),
        "duplicate provider names: {:?}",
        names
    );
    assert_eq!(
        unique_env.len(),
        env_vars.len(),
        "duplicate env vars: {:?}",
        env_vars
    );
    assert!(env_vars.contains(&"ANTHROPIC_API_KEY"));
    assert!(env_vars.contains(&"OPENAI_API_KEY"));
}

#[test]
fn registry_providers_have_default_commands() {
    let reg = create_provider_registry();
    for (pt, provider) in &reg {
        let cmd = provider.default_command();
        assert!(!cmd.is_empty(), "{:?} has empty default_command", pt);
    }
}

#[test]
fn registry_providers_have_rate_limit_patterns() {
    let reg = create_provider_registry();
    for (pt, provider) in &reg {
        let patterns = provider.rate_limit_patterns();
        assert!(
            !patterns.is_empty(),
            "{:?} has no rate-limit patterns; rate limit detection will be a no-op",
            pt
        );
        let has_universal = patterns
            .iter()
            .any(|p| p.contains("429") || p.to_lowercase().contains("rate"));
        assert!(
            has_universal,
            "{:?} rate-limit patterns must include a universal 429/rate token: {:?}",
            pt, patterns
        );
    }
}

#[test]
fn registry_provider_type_matches_key() {
    let reg = create_provider_registry();
    for (pt, provider) in &reg {
        assert_eq!(
            provider.provider_type(),
            *pt,
            "registry key {:?} disagrees with provider_type() {:?}",
            pt,
            provider.provider_type()
        );
    }
}

#[test]
fn claude_provider_default_command_is_claude() {
    let reg = create_provider_registry();
    let p = reg.get(&ProviderType::ClaudeCode).unwrap();
    assert_eq!(p.default_command(), "claude");
    assert_eq!(p.env_var_name(), "ANTHROPIC_API_KEY");
}

#[test]
fn codex_provider_default_command_is_codex() {
    let reg = create_provider_registry();
    let p = reg.get(&ProviderType::Codex).unwrap();
    assert_eq!(p.default_command(), "codex");
    assert_eq!(p.env_var_name(), "OPENAI_API_KEY");
}

#[test]
fn build_spawn_command_includes_session_args() {
    let reg = create_provider_registry();
    let p = reg.get(&ProviderType::ClaudeCode).unwrap();
    let session = dummy_session("claude", &["--model", "opus-4", "--verbose"]);
    let cmd = p.build_spawn_command(&session, None);
    let program = cmd.get_program().to_string_lossy().to_string();
    let args: Vec<String> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().to_string())
        .collect();
    assert_eq!(program, "claude");
    assert_eq!(args, vec!["--model", "opus-4", "--verbose"]);
}

#[test]
fn build_spawn_command_injects_credential_env() {
    let reg = create_provider_registry();
    let p = reg.get(&ProviderType::Codex).unwrap();
    let session = dummy_session("codex", &[]);
    let cred = CredentialInjection {
        key: "OPENAI_API_KEY".to_string(),
        value: "sk-test-1234567890".to_string(),
    };
    let cmd = p.build_spawn_command(&session, Some(&cred));
    let envs: Vec<(String, String)> = cmd
        .get_envs()
        .filter_map(|(k, v)| {
            let k = k.to_string_lossy().to_string();
            let v = v
                .and_then(|vv| vv.to_str().map(|s| s.to_string()))
                .unwrap_or_default();
            if k.is_empty() { None } else { Some((k, v)) }
        })
        .collect();
    let found = envs
        .iter()
        .any(|(k, v)| k == "OPENAI_API_KEY" && v == "sk-test-1234567890");
    assert!(
        found,
        "expected OPENAI_API_KEY=sk-test-1234567890 in env, got: {:?}",
        envs
    );
}

#[test]
fn build_spawn_command_omits_credential_env_when_none() {
    let reg = create_provider_registry();
    let p = reg.get(&ProviderType::ClaudeCode).unwrap();
    let session = dummy_session("claude", &[]);
    let cmd = p.build_spawn_command(&session, None);
    let envs: Vec<String> = cmd
        .get_envs()
        .filter_map(|(k, _)| {
            let k = k.to_string_lossy().to_string();
            if k == "ANTHROPIC_API_KEY" || k == "OPENAI_API_KEY" {
                Some(k)
            } else {
                None
            }
        })
        .collect();
    assert!(
        envs.is_empty(),
        "no provider credential env vars should be set without a credential, got: {:?}",
        envs
    );
}
