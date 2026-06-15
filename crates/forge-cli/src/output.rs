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
    pub fn write<T: Serialize>(&self, value: &T) -> anyhow::Result<()> {
        match self {
            Renderer::Json => {
                println!("{}", serde_json::to_string(value)?);
            }
            Renderer::Human => {
                // For --human on a structured value, fall back to pretty JSON
                // — individual subcommands print their own tables in --human.
                println!("{}", serde_json::to_string_pretty(value)?);
            }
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