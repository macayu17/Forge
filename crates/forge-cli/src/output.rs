//! Human and JSON output renderers for the CLI.
//!
//! Implemented as an enum rather than a trait so it is dyn-friendly and so
//! that generic `write<T>` works without `boxed` allocations at every callsite.

use serde::Serialize;
use std::fmt::Display;

pub enum Renderer {
    Human,
    Json,
}

impl Renderer {
    /// Emit the structured value on the `--json` path. A no-op in
    /// human mode — every subcommand prints its own human output via
    /// `write_human`, so printing JSON here too would duplicate it.
    pub fn write<T: Serialize>(&self, value: &T) -> anyhow::Result<()> {
        if matches!(self, Renderer::Json) {
            println!("{}", serde_json::to_string(value)?);
        }
        Ok(())
    }

    pub fn write_human(&self, line: impl Display) -> anyhow::Result<()> {
        if matches!(self, Renderer::Human) {
            println!("{}", line);
        }
        Ok(())
    }

    pub fn write_human_blank(&self) -> anyhow::Result<()> {
        if matches!(self, Renderer::Human) {
            println!();
        }
        Ok(())
    }
}
