//! `forge init` — scaffold a `forge.workspace.json` in the current directory.

use crate::output::Renderer;
use anyhow::Result;
use forge_shared::types::provider::ProviderType;
use serde_json::json;
use std::path::PathBuf;

pub async fn run(
    renderer: &Renderer,
    name: Option<String>,
    root: Option<String>,
    provider: Option<ProviderType>,
    force: bool,
) -> Result<()> {
    let path: PathBuf = std::env::current_dir()?.join("forge.workspace.json");
    if path.exists() && !force {
        renderer.write_human(format!(
            "{} already exists; pass --force to overwrite",
            path.display()
        ))?;
        return Err(anyhow::anyhow!("workspace file already exists"));
    }
    let root = root.unwrap_or_else(|| {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string())
    });
    let name = name.unwrap_or_else(|| {
        std::path::Path::new(&root)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "workspace".to_string())
    });

    let doc = json!({
        "name": name,
        "root_directory": root,
        "icon": "📁",
        "color": "#6366f1",
        "tags": [],
        "description": null,
        "default_provider": provider,
        "default_account_id": null,
    });

    std::fs::write(&path, serde_json::to_string_pretty(&doc)?)?;
    renderer.write_human(format!("wrote {}", path.display()))?;
    renderer.write(&doc)?;
    Ok(())
}
