use serde::{Deserialize, Serialize};

/// Supported agent provider types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderType {
    ClaudeCode,
    Codex,
    Custom,
}

impl std::fmt::Display for ProviderType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderType::ClaudeCode => write!(f, "Claude Code"),
            ProviderType::Codex => write!(f, "Codex"),
            ProviderType::Custom => write!(f, "Custom"),
        }
    }
}

/// Pattern definition for extracting token usage from PTY output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsagePattern {
    /// Human-readable label for this pattern (e.g., "input_tokens").
    pub label: String,
    /// Regex pattern to match against PTY output.
    pub pattern: String,
    /// Capture group index containing the numeric token count.
    pub capture_group: usize,
}

/// Credential injection payload for PTY environment variables.
///
/// # Security
/// This struct intentionally does NOT implement `Debug` or `Display`
/// to prevent accidental credential leakage in logs or error messages.
/// It must only be used at PTY spawn time to inject env vars.
#[derive(Clone, Serialize, Deserialize)]
pub struct CredentialInjection {
    /// Environment variable name (e.g., "ANTHROPIC_API_KEY").
    pub key: String,
    /// The secret value — NEVER log this.
    pub value: String,
}
