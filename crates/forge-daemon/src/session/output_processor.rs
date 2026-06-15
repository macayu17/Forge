//! Output processor: scans PTY output for rate-limit and token-usage signals.
//!
//! Lives in `session/` rather than `pty/` because:
//!   - It's driven by the session lifecycle, not the raw PTY transport.
//!   - It depends on the `AgentProvider` trait to obtain its patterns.
//!   - It produces `IpcEvent` values that are routed through the session
//!     manager's broadcaster, not the PTY output stream.
//!
//! # Design
//! Pure data: no I/O, no async. The `SessionManager` reads PTY output
//! bytes, calls [`OutputProcessor::process`], and routes the returned
//! events to the rest of the system. This makes the processor trivially
//! testable and side-effect free.

use forge_shared::types::provider::TokenUsagePattern;
use regex::Regex;
use std::collections::HashMap;

/// A single observation produced by [`OutputProcessor::process`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputEvent {
    /// A rate-limit pattern was matched in this chunk. The string is the
    /// literal pattern that matched. Only emitted once per
    /// [`OutputProcessor`] instance — subsequent chunks return `None`
    /// for the rate-limit case until [`OutputProcessor::reset`] is called.
    RateLimitMatched(String),
    /// A token-usage pattern was matched. `label` and `count` come from
    /// the [`TokenUsagePattern`]. Emitted on every match.
    TokenUsage { label: String, count: u64 },
    /// Nothing interesting in this chunk.
    None,
}

/// State required for token-usage extraction.
struct CompiledTokenPattern {
    label: String,
    regex: Regex,
    capture_group: usize,
}

/// Scans a stream of PTY output bytes for rate-limit and token-usage
/// signals. Stateful: tracks whether a rate-limit has already been
/// reported for this PTY's lifetime, and accumulates the last-seen
/// token counts per label.
pub struct OutputProcessor {
    rate_limit_patterns: Vec<String>,
    compiled_token_patterns: Vec<CompiledTokenPattern>,
    rate_limit_already_reported: bool,
    last_token_counts: HashMap<String, u64>,
}

impl OutputProcessor {
    /// Build a new processor from a provider's pattern sets. Both
    /// `rate_limit_patterns` and `token_usage_patterns` are copied into
    /// the processor so the caller can drop the originals.
    pub fn new(
        rate_limit_patterns: &[&str],
        token_usage_patterns: &[TokenUsagePattern],
    ) -> Self {
        let compiled_token_patterns = token_usage_patterns
            .iter()
            .filter_map(|p| match Regex::new(&p.pattern) {
                Ok(re) => Some(CompiledTokenPattern {
                    label: p.label.clone(),
                    regex: re,
                    capture_group: p.capture_group,
                }),
                Err(e) => {
                    tracing::warn!(
                        label = %p.label,
                        pattern = %p.pattern,
                        error = %e,
                        "skipping invalid token-usage pattern"
                    );
                    None
                }
            })
            .collect();

        Self {
            rate_limit_patterns: rate_limit_patterns.iter().map(|s| s.to_string()).collect(),
            compiled_token_patterns,
            rate_limit_already_reported: false,
            last_token_counts: HashMap::new(),
        }
    }

    /// Process one chunk of PTY output. Returns the most important event
    /// detected. Rate-limit takes precedence over token-usage.
    ///
    /// The input is treated as UTF-8 lossy: invalid bytes are replaced
    /// with the Unicode replacement character. PTY output is normally
    /// text; binary frames are uncommon and not the processor's concern.
    pub fn process(&mut self, data: &[u8]) -> OutputEvent {
        let text = String::from_utf8_lossy(data);

        // Rate-limit check first: it is a hard signal, and once fired it
        // is sticky (one notification per PTY lifetime is the desired
        // UX — the user dismisses it by switching account or restarting).
        if !self.rate_limit_already_reported {
            for pat in &self.rate_limit_patterns {
                if text.contains(pat.as_str()) {
                    self.rate_limit_already_reported = true;
                    return OutputEvent::RateLimitMatched(pat.clone());
                }
            }
        }

        // Token-usage extraction. Pick the first pattern that matches and
        // return the captured number. Updates `last_token_counts` so the
        // caller can query the most recent snapshot via
        // [`OutputProcessor::last_token_counts`].
        for p in &self.compiled_token_patterns {
            if let Some(caps) = p.regex.captures(&text) {
                if let Some(m) = caps.get(p.capture_group) {
                    if let Ok(n) = m.as_str().replace('_', "").parse::<u64>() {
                        self.last_token_counts.insert(p.label.clone(), n);
                        return OutputEvent::TokenUsage {
                            label: p.label.clone(),
                            count: n,
                        };
                    }
                }
            }
        }

        OutputEvent::None
    }

    /// Reset all state. Call this when the session is restarted so a new
    /// rate-limit detection is possible.
    pub fn reset(&mut self) {
        self.rate_limit_already_reported = false;
        self.last_token_counts.clear();
    }

    /// Read-only view of the most recent token counts observed.
    pub fn last_token_counts(&self) -> &HashMap<String, u64> {
        &self.last_token_counts
    }

    /// True once a rate-limit pattern has been matched and not yet reset.
    pub fn is_rate_limited(&self) -> bool {
        self.rate_limit_already_reported
    }

    /// True when the processor has no rate-limit patterns and no
    /// token-usage patterns. A processor in this state is a no-op: it
    /// can be skipped entirely by callers.
    pub fn is_empty(&self) -> bool {
        self.rate_limit_patterns.is_empty() && self.compiled_token_patterns.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc_with_rate_limits(patterns: &[&str]) -> OutputProcessor {
        OutputProcessor::new(patterns, &[])
    }

    #[test]
    fn empty_chunk_yields_none() {
        let mut p = proc_with_rate_limits(&["rate_limit_error"]);
        assert_eq!(p.process(b""), OutputEvent::None);
    }

    #[test]
    fn benign_chunk_yields_none() {
        let mut p = proc_with_rate_limits(&["rate_limit_error", "429"]);
        assert_eq!(
            p.process(b"hello world, everything is fine\n"),
            OutputEvent::None
        );
    }

    #[test]
    fn rate_limit_pattern_fires() {
        let mut p = proc_with_rate_limits(&["429", "rate_limit_error"]);
        let ev = p.process(b"API responded with 429 (rate_limit_error)\n");
        assert_eq!(ev, OutputEvent::RateLimitMatched("429".to_string()));
    }

    #[test]
    fn rate_limit_match_is_sticky() {
        let mut p = proc_with_rate_limits(&["429"]);
        assert!(matches!(
            p.process(b"got 429\n"),
            OutputEvent::RateLimitMatched(_)
        ));
        // Subsequent chunks must not re-fire.
        assert_eq!(p.process(b"got 429 again\n"), OutputEvent::None);
        assert_eq!(p.process(b"and another 429\n"), OutputEvent::None);
    }

    #[test]
    fn rate_limit_check_takes_precedence_over_token_usage() {
        let mut p = OutputProcessor::new(
            &["429"],
            &[TokenUsagePattern {
                label: "input_tokens".into(),
                pattern: r"input_tokens=(\d+)".into(),
                capture_group: 1,
            }],
        );
        let ev = p.process(b"input_tokens=42 status=429\n");
        // 429 is the first pattern in the rate-limit set, and it appears
        // in the chunk, so it wins over the token-usage pattern.
        assert!(matches!(ev, OutputEvent::RateLimitMatched(_)));
    }

    #[test]
    fn reset_clears_rate_limit_state() {
        let mut p = proc_with_rate_limits(&["429"]);
        assert!(matches!(
            p.process(b"got 429\n"),
            OutputEvent::RateLimitMatched(_)
        ));
        p.reset();
        assert!(!p.is_rate_limited());
        assert!(matches!(
            p.process(b"got 429\n"),
            OutputEvent::RateLimitMatched(_)
        ));
    }

    #[test]
    fn is_rate_limited_reflects_state() {
        let mut p = proc_with_rate_limits(&["429"]);
        assert!(!p.is_rate_limited());
        let _ = p.process(b"got 429\n");
        assert!(p.is_rate_limited());
    }

    #[test]
    fn token_usage_pattern_extracted() {
        let mut p = OutputProcessor::new(
            &[],
            &[TokenUsagePattern {
                label: "input_tokens".into(),
                pattern: r"input_tokens=(\d+)".into(),
                capture_group: 1,
            }],
        );
        let ev = p.process(b"usage: input_tokens=1234 output_tokens=56\n");
        assert_eq!(
            ev,
            OutputEvent::TokenUsage {
                label: "input_tokens".into(),
                count: 1234
            }
        );
        assert_eq!(p.last_token_counts().get("input_tokens"), Some(&1234));
    }

    #[test]
    fn token_usage_pattern_with_underscore_separator() {
        let mut p = OutputProcessor::new(
            &[],
            &[TokenUsagePattern {
                label: "input".into(),
                pattern: r"input=([\d_]+)".into(),
                capture_group: 1,
            }],
        );
        let ev = p.process(b"input=1_234_567\n");
        assert_eq!(
            ev,
            OutputEvent::TokenUsage {
                label: "input".into(),
                count: 1234567
            }
        );
    }

    #[test]
    fn token_usage_pattern_no_match_yields_none() {
        let mut p = OutputProcessor::new(
            &[],
            &[TokenUsagePattern {
                label: "input_tokens".into(),
                pattern: r"input_tokens=(\d+)".into(),
                capture_group: 1,
            }],
        );
        assert_eq!(p.process(b"nothing relevant here\n"), OutputEvent::None);
        // last_token_counts stays empty.
        assert!(p.last_token_counts().is_empty());
    }

    #[test]
    fn invalid_token_pattern_is_skipped_at_construction() {
        // An unparseable regex should be dropped, not panic.
        let p = OutputProcessor::new(
            &[],
            &[TokenUsagePattern {
                label: "bad".into(),
                pattern: r"(unclosed".into(),
                capture_group: 1,
            }],
        );
        assert_eq!(p.compiled_token_patterns.len(), 0);
    }

    #[test]
    fn non_utf8_bytes_dont_panic() {
        // PTY output may contain invalid UTF-8 sequences (e.g. raw
        // terminal escape responses from old programs). The processor
        // should not panic; it should just lossy-decode and continue.
        let mut p = proc_with_rate_limits(&["429"]);
        let bytes: &[u8] = &[0xff, 0xfe, 0xfd, b'4', b'2', b'9', 0x00];
        let ev = p.process(bytes);
        // We can't assert on the lossy decoding, but it should not panic
        // and should still match the literal "429" substring in the
        // lossy-decoded text.
        assert!(matches!(ev, OutputEvent::RateLimitMatched(_)));
    }

    #[test]
    fn non_utf8_bytes_with_no_pattern_dont_panic() {
        // A chunk full of invalid bytes with no recognizable pattern
        // must also be safe: no panic, no spurious event.
        let mut p = proc_with_rate_limits(&["rate_limit_error"]);
        let bytes: &[u8] = &[0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0x00];
        let ev = p.process(bytes);
        assert_eq!(ev, OutputEvent::None);
    }

    #[test]
    fn rate_limit_search_is_substring_not_anchored() {
        // The original implementation used `text.contains(pattern)` and
        // we preserve that semantic: a pattern that appears anywhere in
        // the chunk triggers the match.
        let mut p = proc_with_rate_limits(&["Too many requests"]);
        let ev = p.process(b"{\"error\": \"Too many requests, slow down\"}\n");
        assert_eq!(
            ev,
            OutputEvent::RateLimitMatched("Too many requests".to_string())
        );
    }

    #[test]
    fn no_rate_limit_patterns_means_no_rate_limit_event() {
        // An empty pattern set must not match anything, even if the
        // chunk looks alarming.
        let mut p = proc_with_rate_limits(&[]);
        let ev = p.process(b"429 rate_limit_error Too many requests\n");
        assert_eq!(ev, OutputEvent::None);
    }

    #[test]
    fn is_empty_true_when_no_patterns() {
        let p = OutputProcessor::new(&[], &[]);
        assert!(p.is_empty());
    }

    #[test]
    fn is_empty_false_with_rate_limit_pattern() {
        let p = OutputProcessor::new(&["429"], &[]);
        assert!(!p.is_empty());
    }

    #[test]
    fn is_empty_false_with_token_pattern() {
        let p = OutputProcessor::new(
            &[],
            &[TokenUsagePattern {
                label: "x".into(),
                pattern: r"x=(\d+)".into(),
                capture_group: 1,
            }],
        );
        assert!(!p.is_empty());
    }
}
