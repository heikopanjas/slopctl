use super::*;
use crate::{template_engine::UpdateOptions, test_support};

fn options(lang: Option<&'static str>, agent: Option<&'static str>) -> UpdateOptions<'static>
{
    UpdateOptions { lang, agent, mission: None, force: false, dry_run: false, partial: None, local_cache_only: false }
}

/// Manager on a minimal catalog with its own empty workspace
fn manager_with_catalog(dir: &tempfile::TempDir) -> TemplateManager
{
    test_support::write_minimal_catalog(&dir.path().join("cache"));
    test_support::manager_in(dir.path().join("cache"), dir.path().join("workspace"))
}

#[test]
fn test_update_requires_global_templates() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let result = test_support::manager(dir.path()).update(&options(Some("Rust++"), None));
    assert!(result.is_err_and(|e| e.to_string().contains("Global templates not found")) == true);
    Ok(())
}

#[test]
fn test_update_requires_a_language_or_an_agent() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let result = manager_with_catalog(&dir).update(&options(None, None));
    assert!(result.is_err_and(|e| e.to_string().contains("at least one of --lang or --agent")) == true);
    Ok(())
}

#[test]
fn test_update_reports_an_unreadable_tracker() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = manager_with_catalog(&dir);
    test_support::break_tracker(&manager.workspace);
    assert!(manager.update(&options(Some("Rust++"), None)).is_err() == true);
    Ok(())
}

#[test]
fn test_update_rejects_invalid_and_unsupported_catalog_versions() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = manager_with_catalog(&dir);
    let templates = manager.config_dir.join("templates.yml");

    std::fs::write(&templates, "version: [not a number")?;
    assert!(manager.update(&options(Some("Rust++"), None)).is_err() == true, "invalid YAML is reported");

    std::fs::write(&templates, "version: 1\n")?;
    let v1 = manager.update(&options(Some("Rust++"), None));
    assert!(v1.is_err_and(|e| e.to_string().contains("V1 templates are no longer supported")) == true);

    std::fs::write(&templates, "version: 9\n")?;
    let future = manager.update(&options(Some("Rust++"), None));
    assert!(future.is_err_and(|e| e.to_string().contains("Unsupported template version: 9")) == true);
    Ok(())
}

#[test]
fn test_update_reports_an_invalid_agent_catalog() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = manager_with_catalog(&dir);
    std::fs::write(manager.config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "version: [broken")?;
    assert!(manager.update(&options(None, Some("bogus"))).is_err() == true);
    Ok(())
}
