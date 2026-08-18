//! Minimal git process runner shared by the worktree and snapshot
//! code. Always invoked with explicit args and `-C <dir>` — never
//! through a shell (agents.md §9.4).

use anyhow::{Context, Result};

/// Run a git command in `dir`. Returns stdout on success, the stderr
/// text as the error otherwise.
pub fn run_git(dir: &str, args: &[&str]) -> Result<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().context("failed to run git")?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
}

/// Whether `dir` is inside a git working tree.
pub fn is_git_repo(dir: &str) -> bool {
    run_git(dir, &["rev-parse", "--is-inside-work-tree"])
        .map(|s| s.trim() == "true")
        .unwrap_or(false)
}
