use std::path::PathBuf;
use std::process::Command;

use forge_shared::types::{
    provider::{CredentialInjection, ProviderType, TokenUsagePattern},
    session::SessionConfig,
};

use super::AgentProvider;

pub struct ClaudeCodeProvider;

impl AgentProvider for ClaudeCodeProvider {
    fn name(&self) -> &str {
        "Claude Code"
    }

    fn provider_type(&self) -> ProviderType {
        ProviderType::ClaudeCode
    }

    fn detect_installed(&self) -> Option<PathBuf> {
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path_var)
            .map(|p| p.join("claude.exe"))
            .chain(std::env::split_paths(&path_var).map(|p| p.join("claude")))
            .find(|p| p.exists())
    }

    fn build_spawn_command(
        &self,
        session: &SessionConfig,
        credential: Option<&CredentialInjection>,
    ) -> Command {
        let mut cmd = Command::new("claude");
        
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
            "rate_limit_error",
            "429",
            "overloaded_error",
            "Too many requests",
            "Rate limit",
        ]
    }

    fn token_usage_patterns(&self) -> &[TokenUsagePattern] {
        &[] // TODO: implement later
    }

    fn default_command(&self) -> &str {
        "claude"
    }

    fn env_var_name(&self) -> &str {
        "ANTHROPIC_API_KEY"
    }
}
