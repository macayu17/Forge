//! `forge completions <shell>` — emit a shell completion script to stdout.

use crate::output::Renderer;
use anyhow::Result;

pub async fn run(renderer: &Renderer, shell: &str) -> Result<()> {
    use clap::CommandFactory;
    use clap_complete::{Shell, generate};
    let shell = match shell {
        "bash" => Shell::Bash,
        "zsh" => Shell::Zsh,
        "fish" => Shell::Fish,
        "powershell" | "pwsh" => Shell::PowerShell,
        "elvish" => Shell::Elvish,
        other => return Err(anyhow::anyhow!("unsupported shell: {}", other)),
    };
    let mut cmd = crate::Cli::command();
    let mut buf: Vec<u8> = Vec::new();
    generate(shell, &mut cmd, "forge", &mut buf);
    renderer.write_human(String::from_utf8_lossy(&buf).to_string())?;
    Ok(())
}
