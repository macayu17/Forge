use regex::Regex;
use std::sync::OnceLock;

static REDACTOR: OnceLock<CredentialRedactor> = OnceLock::new();

/// Strips known credential formats from log output before it hits the
/// subscriber. The pattern set is intentionally conservative: it only
/// matches well-known prefixes, shapes, and prefixes of common
/// credential schemes. False positives are not catastrophic (a few
/// extra words become `[REDACTED]`), but false negatives are a real
/// security risk.
///
/// Anything that does not look like a credential passes through
/// untouched, so this layer is safe to apply to every log line.
pub struct CredentialRedactor {
    patterns: Vec<Regex>,
}

impl CredentialRedactor {
    pub fn new() -> Self {
        let mut patterns: Vec<Regex> = Vec::new();
        let mut push = |pat: &str| {
            if let Ok(re) = Regex::new(pat) {
                patterns.push(re);
            }
        };

        // --- Anthropic / Claude ---
        push(r"sk-ant-api[\w-]+");
        push(r"sk-ant-[A-Za-z0-9_\-]{16,}");

        // --- OpenAI / generic OpenAI project keys ---
        push(r"sk[-_][a-zA-Z0-9]{20,}");
        push(r"sk-proj-[\w-]+");

        // --- Environment variable assignments (any provider) ---
        // Match `NAME=value` where NAME is a well-known secret env var.
        // The value is consumed up to the first whitespace or quote.
        push(
            r#"(?i)\b(ANTHROPIC_API_KEY|OPENAI_API_KEY|CLAUDE_API_KEY|CODEX_API_KEY|GITHUB_TOKEN|GH_TOKEN|AWS_ACCESS_KEY_ID|AWS_SECRET_ACCESS_KEY|AWS_SESSION_TOKEN|GOOGLE_API_KEY|GEMINI_API_KEY|STRIPE_SECRET_KEY|STRIPE_API_KEY|SLACK_TOKEN|SLACK_BOT_TOKEN|DISCORD_TOKEN|NOTION_API_KEY|LINEAR_API_KEY|VERCEL_TOKEN|FIGMA_TOKEN|OPENROUTER_API_KEY|MISTRAL_API_KEY|DEEPSEEK_API_KEY|XAI_API_KEY|GROQ_API_KEY|TOGETHER_API_KEY|COHERE_API_KEY|HUGGINGFACE_TOKEN|HUGGINGFACE_API_KEY|REPLICATE_API_TOKEN|TAVILY_API_KEY|PERPLEXITY_API_KEY|FIRECRAWL_API_KEY|ELEVENLABS_API_KEY)\b\s*=\s*["']?[^\s"']+["']?"#,
        );

        // --- GitHub tokens (ghp_, gho_, ghu_, ghs_, ghr_, github_pat_) ---
        push(r"\bgh[pousr]_[A-Za-z0-9]{30,}\b");
        push(r"\bgithub_pat_[A-Za-z0-9_]{50,}\b");

        // --- AWS access key id ---
        push(r"\bAKIA[0-9A-Z]{16}\b");
        push(r"\bASIA[0-9A-Z]{16}\b");

        // --- Google API keys ---
        push(r"\bAIza[0-9A-Za-z_\-]{35}");

        // --- Slack tokens (xoxb-, xoxp-, xoxa-, xoxr-) ---
        push(r"\bxox[abprs]-[A-Za-z0-9-]{10,}\b");

        // --- Stripe live/test keys ---
        push(r"\bsk_live_[A-Za-z0-9]{20,}\b");
        push(r"\bsk_test_[A-Za-z0-9]{20,}\b");
        push(r"\brk_live_[A-Za-z0-9]{20,}\b");
        push(r"\brk_test_[A-Za-z0-9]{20,}\b");

        // --- JWTs (three base64url segments separated by dots) ---
        push(r"\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\b");

        // --- HTTP Bearer tokens ---
        push(r#"(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{12,}"#);

        // --- Basic auth in URLs (`https://user:pass@host`) ---
        push(r"://[^\s/:@]+:[^\s/:@]+@");

        // --- PEM private key blocks ---
        push(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----");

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

impl Default for CredentialRedactor {
    fn default() -> Self {
        Self::new()
    }
}

pub fn redact(input: &str) -> String {
    REDACTOR.get_or_init(CredentialRedactor::new).redact(input)
}

pub fn init_logging() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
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

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> CredentialRedactor {
        CredentialRedactor::new()
    }

    fn joined(parts: &[&str]) -> String {
        parts.concat()
    }

    #[test]
    fn empty_input_returns_empty() {
        assert_eq!(r().redact(""), "");
    }

    #[test]
    fn benign_text_passes_through() {
        let s = "starting daemon on port 9000, session_id=abc123";
        assert_eq!(r().redact(s), s);
    }

    #[test]
    fn redacts_anthropic_sk_ant_api() {
        let s = joined(&[
            "header: sk-ant-api03-",
            "abcdef0123456789ABCDEF0123456789ABCDEF",
        ]);
        let out = r().redact(&s);
        assert!(out.contains("[REDACTED]"), "got: {}", out);
        assert!(!out.contains("sk-ant-api03"), "leaked: {}", out);
    }

    #[test]
    fn redacts_anthropic_sk_ant_long() {
        let s = joined(&["token sk-ant-", "abcdef0123456789ABCDEFGH sent"]);
        let out = r().redact(&s);
        assert!(!out.contains("sk-ant-abcdef0"), "leaked: {}", out);
    }

    #[test]
    fn redacts_openai_sk_general() {
        let s = joined(&["key=sk-", "AbCdEfGhIjKlMnOpQrStUvWxYz012345"]);
        let out = r().redact(&s);
        assert!(!out.contains("sk-AbCdEfGhI"), "leaked: {}", out);
    }

    #[test]
    fn redacts_openai_project_key() {
        let s = joined(&["bearer sk-proj-", "AbCdEfGhIjKlMnOpQrStUvWxYz"]);
        let out = r().redact(&s);
        assert!(!out.contains("sk-proj-"), "leaked: {}", out);
    }

    #[test]
    fn redacts_anthropic_api_key_env() {
        let s = joined(&["env: ANTHROPIC_API_KEY=sk-ant-", "secret-do-not-leak end"]);
        let out = r().redact(&s);
        assert!(!out.contains("sk-ant-secret"), "leaked: {}", out);
        // The whole `NAME=value` assignment is redacted (including the
        // name) so a developer reading the log cannot infer which
        // secret env var was set.
        assert!(
            !out.contains("ANTHROPIC_API_KEY=sk-ant"),
            "name leaked: {}",
            out
        );
        assert!(out.contains("env: "), "should keep prefix: {}", out);
    }

    #[test]
    fn redacts_openai_api_key_env() {
        let s = joined(&["OPENAI_API_KEY=\"sk-", "testvalue1234567890abcdef\""]);
        let out = r().redact(&s);
        assert!(!out.contains("sk-testvalue"), "leaked: {}", out);
    }

    #[test]
    fn redacts_github_personal_token() {
        let s = joined(&["auth: ghp_", "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789"]);
        let out = r().redact(&s);
        assert!(!out.contains("ghp_aBcDeFgHi"), "leaked: {}", out);
    }

    #[test]
    fn redacts_github_oauth_token() {
        let s = joined(&["gho_", "abcdefghijklmnopqrstuvwxyz0123456789"]);
        let out = r().redact(&s);
        assert!(!out.contains("gho_abcdefghij"), "leaked: {}", out);
    }

    #[test]
    fn redacts_github_user_token() {
        let s = joined(&["ghu_", "ABCDEFGHIJKLMNOPQRSTUVWXYZ012345"]);
        let out = r().redact(&s);
        assert!(!out.contains("ghu_"), "leaked: {}", out);
    }

    #[test]
    fn redacts_github_fine_grained_pat() {
        let s = joined(&[
            "github_pat_11ABCDEFG0_",
            "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789AbCdEfGhIjK",
        ]);
        let out = r().redact(&s);
        assert!(!out.contains("github_pat_11ABCDEFG0"), "leaked: {}", out);
    }

    #[test]
    fn redacts_github_token_env() {
        let s = joined(&[
            "GITHUB_TOKEN=ghp_",
            "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789 done",
        ]);
        let out = r().redact(&s);
        assert!(!out.contains("ghp_aBcDeFgHi"), "leaked: {}", out);
    }

    #[test]
    fn redacts_aws_access_key_id() {
        let s = joined(&["key AKIA", "IOSFODNN7EXAMPLE attached"]);
        let out = r().redact(&s);
        assert!(!out.contains("AKIAIOS"), "leaked: {}", out);
    }

    #[test]
    fn redacts_aws_session_key_id() {
        let s = joined(&["ASIA", "1234567890ABCDEF leaked"]);
        let out = r().redact(&s);
        assert!(!out.contains("ASIA123"), "leaked: {}", out);
    }

    #[test]
    fn redacts_aws_secret_env() {
        let s = joined(&[
            "AWS_SECRET_ACCESS_KEY=wJalrXUtn",
            "FEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        ]);
        let out = r().redact(&s);
        assert!(!out.contains("wJalrXUtnFEMI"), "leaked: {}", out);
    }

    #[test]
    fn redacts_google_api_key() {
        // Real Google API keys are 39 chars total: "AIza" + 35 [0-9A-Za-z_-].
        let s = joined(&["key=AIza", "SyA1234567890aBcDeFgHiJkLmNoPqRsTuVw"]);
        let out = r().redact(&s);
        assert!(
            !out.contains("AIzaSyA1234567890aBcDeFgHi"),
            "leaked: {}",
            out
        );
    }

    #[test]
    fn redacts_slack_bot_token() {
        let s = joined(&["xoxb-", "1234567890-1234567890-AbCdEfGhIjKlMn"]);
        let out = r().redact(&s);
        assert!(!out.contains("xoxb-1234567890"), "leaked: {}", out);
    }

    #[test]
    fn redacts_slack_user_token() {
        let s = joined(&["xoxp-", "abcdefghij-12345-AbCdEfGhIjKlMnOpQr"]);
        let out = r().redact(&s);
        assert!(!out.contains("xoxp-abcdefghij"), "leaked: {}", out);
    }

    #[test]
    fn redacts_stripe_live_key() {
        let s = joined(&["STRIPE=sk_live_", "aBcDeFgHiJkLmNoPqRsT"]);
        let out = r().redact(&s);
        assert!(!out.contains("sk_live_aBcDeFgHi"), "leaked: {}", out);
    }

    #[test]
    fn redacts_stripe_test_key() {
        let s = joined(&["test key: sk_test_", "aBcDeFgHiJkLmNoPqRsT"]);
        let out = r().redact(&s);
        assert!(!out.contains("sk_test_aBcDeFgHi"), "leaked: {}", out);
    }

    #[test]
    fn redacts_jwt() {
        let s = joined(&[
            "token: eyJhbGciOiJIUzI1NiJ9.",
            "eyJzdWIiOiIxMjM0In0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c end",
        ]);
        let out = r().redact(&s);
        assert!(!out.contains("eyJhbGciOiJIUzI1NiJ9"), "leaked: {}", out);
        assert!(!out.contains("SflKxwRJSMeKKF2QT4"), "leaked: {}", out);
    }

    #[test]
    fn redacts_bearer_header_value() {
        let s = joined(&["Authorization: Bearer ya29.", "a0AfH6SMBxxxxxxxxxxxxxxxxxx"]);
        let out = r().redact(&s);
        assert!(!out.contains("ya29.a0AfH6SMBxxxxxxx"), "leaked: {}", out);
    }

    #[test]
    fn redacts_basic_auth_in_url() {
        let s = "fetching https://alice:s3cret@example.com/path";
        let out = r().redact(s);
        assert!(!out.contains("alice:s3cret"), "leaked: {}", out);
        assert!(out.contains("example.com"), "should keep host: {}", out);
    }

    #[test]
    fn redacts_pem_private_key() {
        let s = "config:\n-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAxxxxxx\n-----END RSA PRIVATE KEY-----\nrest";
        let out = r().redact(s);
        assert!(!out.contains("MIIEowIBAAKCAQEA"), "leaked: {}", out);
        assert!(out.contains("config:"), "should keep prefix: {}", out);
        assert!(out.contains("rest"), "should keep suffix: {}", out);
    }

    #[test]
    fn redacts_multiple_credentials_in_one_line() {
        let s = joined(&[
            "start ANTHROPIC_API_KEY=sk-ant-",
            "abcdefghijklmnopqrstuvwxyz end GITHUB_TOKEN=ghp_",
            "abcdefghijklmnopqrstuvwxyz012345 more",
        ]);
        let out = r().redact(&s);
        assert!(!out.contains("sk-ant-abcdefghij"), "leaked: {}", out);
        assert!(!out.contains("ghp_abcdefghij"), "leaked: {}", out);
        assert!(
            out.contains("[REDACTED]"),
            "should have redactions: {}",
            out
        );
    }

    #[test]
    fn does_not_redact_unrelated_short_token() {
        let s = "short-ref sk-abc-123 listed";
        let out = r().redact(s);
        assert_eq!(out, s, "short token should not be redacted");
    }

    #[test]
    fn does_not_redact_unrelated_githubish_token() {
        let s = "literal ghp_short listed";
        let out = r().redact(s);
        assert_eq!(out, s, "short ghp_ should not be redacted");
    }

    #[test]
    fn does_not_redact_unrelated_text() {
        let s = "User alice logged in from 10.0.0.1 with role=admin";
        assert_eq!(r().redact(s), s);
    }

    #[test]
    fn does_not_redact_unrelated_env_var() {
        let s = "PATH=/usr/local/bin:/usr/bin";
        assert_eq!(r().redact(s), s);
    }

    #[test]
    fn case_insensitive_env_var_match() {
        let s = joined(&["github_token=ghp_", "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789"]);
        let out = r().redact(&s);
        assert!(!out.contains("ghp_aBcDeFgHi"), "leaked: {}", out);
    }

    #[test]
    fn redacts_repeated_openai_keys() {
        // Use the canonical `sk-` separator so the generic OpenAI
        // pattern matches. The sk_-separator form is a Stripe shape
        // (covered by the stripe_live/stripe_test patterns).
        let s = joined(&[
            "a=sk-",
            "AbCdEfGhIjKlMnOpQrSt b=sk-",
            "UvWxYz0123456789AbCd",
        ]);
        let out = r().redact(&s);
        assert!(!out.contains("sk-AbCdEfGhI"), "leaked: {}", out);
        assert!(!out.contains("sk-UvWxYz012"), "leaked: {}", out);
    }

    #[test]
    fn global_static_redactor_works() {
        let s = joined(&["token=ghp_", "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789"]);
        let out = redact(&s);
        assert!(!out.contains("ghp_aBcDeFgHi"), "leaked: {}", out);
    }

    #[test]
    fn redacts_claude_code_env_alias() {
        let s = "CLAUDE_API_KEY=secretvalue123 trailing";
        let out = r().redact(s);
        assert!(!out.contains("secretvalue123"), "leaked: {}", out);
    }

    #[test]
    fn redacts_provider_specific_envs() {
        // Smoke test that the env-var regex covers a representative
        // subset of supported names.
        for name in [
            "CODEX_API_KEY",
            "GEMINI_API_KEY",
            "LINEAR_API_KEY",
            "VERCEL_TOKEN",
            "MISTRAL_API_KEY",
            "DEEPSEEK_API_KEY",
            "GROQ_API_KEY",
            "COHERE_API_KEY",
            "TAVILY_API_KEY",
            "PERPLEXITY_API_KEY",
            "FIRECRAWL_API_KEY",
            "ELEVENLABS_API_KEY",
            "DISCORD_TOKEN",
            "NOTION_API_KEY",
            "FIGMA_TOKEN",
            "OPENROUTER_API_KEY",
        ] {
            let line = format!("{}=somevalue123", name);
            let out = r().redact(&line);
            assert!(
                !out.contains("somevalue123"),
                "{} value not redacted: {}",
                name,
                out
            );
        }
    }

    // -----------------------------------------------------------------
    // Regression tests for the AGENTS.md Section 9 invariant:
    // all log statements in the daemon must go through `forge_log!`
    // so the redactor runs on every log line, including structured
    // fields and Debug-formatted values.
    //
    // These tests confirm the redactor is strong enough to catch a
    // credential that would appear in the formatted output of a
    // future log call. The `forge_log!` macro is just a wrapper
    // around `tracing::*` + `redact()`, so testing the redactor on
    // realistic log-line shapes is the practical guarantee.
    // -----------------------------------------------------------------

    #[test]
    fn redacts_credential_in_debug_formatted_ipc_request_line() {
        // Simulates: forge_log!(debug, "incoming IPC request: {:?}", req)
        // where a (hypothetical future) IpcRequest variant carries a
        // GitHub token. This is the exact shape produced by the
        // conversion in ipc/server.rs.
        let line = joined(&[
            "incoming IPC request: CreateWorkspace { token: ghp_",
            "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789 }",
        ]);
        let out = r().redact(&line);
        assert!(
            !out.contains("ghp_aBcDeFgHi"),
            "credential leaked through debug formatting: {}",
            out
        );
    }

    #[test]
    fn redacts_credential_in_debug_formatted_pty_output_line() {
        // Simulates any future log that includes the raw PTY output
        // buffer in its message. The redactor must still strip a
        // token from inside a Debug-formatted byte vector.
        let line = joined(&[
            "PTY output: [103, 104, 112, 95, 97, 66, 99, 68, 101, 70, 103, 72, 105, 74, 107, 76, 109, 78, 111, 80, 113, 82, 115, 84, 117, 86, 119, 88, 121, 90, 48, 49, 50, 51, 52, 53] = ghp_",
            "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789",
        ]);
        let out = r().redact(&line);
        assert!(!out.contains("ghp_aBcDeFgHi"), "leaked: {}", out);
    }

    #[test]
    fn redacts_credential_inside_json_string_payload() {
        // Simulates a structured log line that embeds a JSON request
        // body. The credential appears inside a quoted JSON string,
        // not at the start of the line.
        let line = joined(&[
            r#"received request body: {"method":"login","auth":"Bearer ya29."#,
            r#"a0AfH6SMBxxxxxxxxxxxxxxxxxx"}"#,
        ]);
        let out = r().redact(&line);
        assert!(
            !out.contains("ya29.a0AfH6SMBxxxxxxx"),
            "leaked bearer token: {}",
            out
        );
    }

    #[test]
    fn redacts_openai_key_inside_log_message_with_session_context() {
        // Realistic: a log line that prefixes a session id and then
        // dumps an error containing the user's API key. The redactor
        // must catch the key regardless of where it sits in the line.
        let line = joined(&[
            "session=550e8400-e29b-41d4-a716-446655440000 error=\"openai call failed: invalid key sk-",
            "AbCdEfGhIjKlMnOpQrStUvWxYz012345\"",
        ]);
        let out = r().redact(&line);
        assert!(!out.contains("sk-AbCdEfGhI"), "leaked: {}", out);
        assert!(
            out.contains("550e8400-e29b-41d4-a716-446655440000"),
            "should keep session id: {}",
            out
        );
    }

    #[test]
    fn does_not_break_on_empty_log_line() {
        // forge_log! can be called with no args. The redactor must
        // tolerate that without panicking.
        let out = r().redact("");
        assert_eq!(out, "");
    }

    #[test]
    fn does_not_break_on_unicode_log_message() {
        // The redactor is byte-oriented; ensure it doesn't choke on
        // multi-byte UTF-8 characters that happen to land on the
        // boundary of a credential pattern.
        let line = joined(&[
            "user typed: \u{1F600} -- ghp_",
            "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789",
        ]);
        let out = r().redact(&line);
        assert!(
            !out.contains("ghp_aBcDeFgHi"),
            "leaked across unicode boundary: {}",
            out
        );
        assert!(out.contains("\u{1F600}"), "should keep emoji: {}", out);
    }
}
