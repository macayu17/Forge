pub mod claude_code;
pub mod codex;

use std::collections::HashMap;
use std::path::PathBuf;
use forge_shared::types::{
    provider::{ProviderType, TokenUsagePattern, CredentialInjection},
    session::SessionConfig,
};

pub trait AgentProvider: Send + Sync {
    fn name(&self) -> &str;
    fn provider_type(&self) -> ProviderType;
    fn detect_installed(&self) -> Option<PathBuf>;
    fn build_spawn_command(
        &self,
        session: &SessionConfig,
        credential: Option<&CredentialInjection>,
    ) -> std::process::Command;
    fn rate_limit_patterns(&self) -> &[&str];
    fn token_usage_patterns(&self) -> &[TokenUsagePattern];
    fn default_command(&self) -> &str;
    fn env_var_name(&self) -> &str;
}

pub fn create_provider_registry() -> HashMap<ProviderType, Box<dyn AgentProvider>> {
    let mut registry: HashMap<ProviderType, Box<dyn AgentProvider>> = HashMap::new();
    registry.insert(ProviderType::ClaudeCode, Box::new(claude_code::ClaudeCodeProvider));
    registry.insert(ProviderType::Codex, Box::new(codex::CodexProvider));
    registry
}
