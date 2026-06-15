use regex::Regex;
use std::sync::OnceLock;

static REDACTOR: OnceLock<CredentialRedactor> = OnceLock::new();

pub struct CredentialRedactor {
    patterns: Vec<Regex>,
}

impl CredentialRedactor {
    pub fn new() -> Self {
        let mut patterns = Vec::new();
        // Common API key patterns
        if let Ok(re) = Regex::new(r"sk-ant-api[\w-]+") { patterns.push(re); }
        if let Ok(re) = Regex::new(r"sk-[a-zA-Z0-9]{20,}") { patterns.push(re); }
        if let Ok(re) = Regex::new(r"ANTHROPIC_API_KEY=\S+") { patterns.push(re); }
        if let Ok(re) = Regex::new(r"OPENAI_API_KEY=\S+") { patterns.push(re); }
        if let Ok(re) = Regex::new(r"sk-proj-[\w-]+") { patterns.push(re); }

        Self { patterns }
    }

    pub fn redact(&self, input: &str) -> String {
        let mut output = input.to_string();
        for pattern in &self.patterns {
            output = pattern.replace_all(&output, "[REDACTED]").to_string();
        }
        output
    }
}

pub fn redact(input: &str) -> String {
    REDACTOR.get_or_init(CredentialRedactor::new).redact(input)
}

pub fn init_logging() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env().add_directive(tracing::Level::INFO.into()))
        .init();
}

#[macro_export]
macro_rules! forge_log {
    (info, $($arg:tt)*) => {
        let msg = format!($($arg)*);
        tracing::info!("{}", $crate::log::redact(&msg));
    };
    (warn, $($arg:tt)*) => {
        let msg = format!($($arg)*);
        tracing::warn!("{}", $crate::log::redact(&msg));
    };
    (error, $($arg:tt)*) => {
        let msg = format!($($arg)*);
        tracing::error!("{}", $crate::log::redact(&msg));
    };
    (debug, $($arg:tt)*) => {
        let msg = format!($($arg)*);
        tracing::debug!("{}", $crate::log::redact(&msg));
    };
    (trace, $($arg:tt)*) => {
        let msg = format!($($arg)*);
        tracing::trace!("{}", $crate::log::redact(&msg));
    };
}
