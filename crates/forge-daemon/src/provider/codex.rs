use std::path::PathBuf;
use std::process::Command;

use forge_shared::types::{
    provider::{CredentialInjection, ProviderType, TokenUsagePattern},
    session::SessionConfig,
};

use super::AgentProvider;

pub struct CodexProvider;

impl AgentProvider for CodexProvider {
    fn name(&self) -> &str {
        "Codex CLI"
    }

    fn provider_type(&self) -> ProviderType {
        ProviderType::Codex
    }

    fn detect_installed(&self) -> Option<PathBuf> {
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path_var)
            .map(|p| p.join("codex.exe"))
            .chain(std::env::split_paths(&path_var).map(|p| p.join("codex")))
            .find(|p| p.exists())
    }

    fn build_spawn_command(
        &self,
        session: &SessionConfig,
        credential: Option<&CredentialInjection>,
    ) -> Command {
        let mut cmd = Command::new("codex");
        
        // Add arguments
        for arg in &session.args {
            cmd.arg(arg);
        }

        if let Some(cred) = credential {
            cmd.env(&cred.key, &cred.value);
        }

        cmd
    }

    fn rate_limit_patterns(&self) -> &[&str] {
        &[
            "429",
            "rate_limit_exceeded",
            "insufficient_quota",
            "Rate limit",
        ]
    }

    fn token_usage_patterns(&self) -> &[TokenUsagePattern] {
        &[] // TODO: implement later
    }

    fn default_command(&self) -> &str {
        "codex"
    }

    fn env_var_name(&self) -> &str {
        "OPENAI_API_KEY"
    }
}
