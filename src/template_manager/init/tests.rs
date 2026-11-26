use std::fs;

use super::*;
use crate::{
    file_tracker::{AGENT_ALL, LANG_NONE},
    test_support::{self, RecordInstallation, setup_toplevel_skill_routing_config, write_synthetic_agent_defaults}
};

/// Installs with the catalogs a command would load
fn install_with_catalogs(manager: &TemplateManager, options: &UpdateOptions) -> Result<()>
{
    manager.install(&TemplateEngine::new(manager), options, &manager.catalogs()?)
}

fn options(lang: Option<&'static str>, agent: Option<&'static str>) -> UpdateOptions<'static>
{
    UpdateOptions { lang, agent, ..Default::default() }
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
    let result = test_support::manager(dir.path()).init(&options(Some("Rust++"), None));
    assert!(result.is_err_and(|e| e.to_string().contains("Global templates not found")) == true);
    Ok(())
}

#[test]
fn test_update_reports_an_unreadable_tracker() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = manager_with_catalog(&dir);
    test_support::break_tracker(&manager.workspace);
    assert!(manager.init(&options(Some("Rust++"), None)).is_err() == true);
    Ok(())
}

#[test]
fn test_update_rejects_invalid_and_unsupported_catalog_versions() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = manager_with_catalog(&dir);
    let templates = manager.config_dir.join("templates.yml");

    std::fs::write(&templates, "version: [not a number")?;
    assert!(manager.init(&options(Some("Rust++"), None)).is_err() == true, "invalid YAML is reported");

    std::fs::write(&templates, "version: 1\n")?;
    let v1 = manager.init(&options(Some("Rust++"), None));
    assert!(v1.is_err_and(|e| e.to_string().contains("V1 templates are no longer supported")) == true);

    std::fs::write(&templates, "version: 9\n")?;
    let future = manager.init(&options(Some("Rust++"), None));
    assert!(future.is_err_and(|e| e.to_string().contains("Unsupported template version: 9")) == true);
    Ok(())
}

#[test]
fn test_update_reports_an_invalid_agent_catalog() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = manager_with_catalog(&dir);
    std::fs::write(manager.config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "version: [broken")?;
    assert!(manager.init(&options(None, Some("bogus"))).is_err() == true);
    Ok(())
}

/// Write a minimal templates.yml with synthetic agents and languages
fn write_minimal_templates_yml(dir: &std::path::Path) -> anyhow::Result<()>
{
    let yml = r#"version: 5
main:
  source: AGENTS.md
  target: '$workspace/AGENTS.md'
agents:
  bogus:
    instructions:
      - source: bogus/instructions.md
        target: '$workspace/.bogus/instructions.md'
  fake:
    instructions:
      - source: fake/instructions.md
        target: '$workspace/.fake/instructions.md'
languages:
  Rust++:
    files:
      - source: rpp-format.toml
        target: '$workspace/.rpp.toml'
  CppScript:
    files:
      - source: cppscript-format.json
        target: '$workspace/.cppscript-format'
"#;
    fs::write(dir.join("templates.yml"), yml)?;
    fs::write(dir.join("AGENTS.md"), "<!-- SLOPCTL-TEMPLATE -->\n# Project\n")?;
    write_synthetic_agent_defaults(dir, &[("bogus", false, None), ("fake", true, None)])?;
    Ok(())
}

#[test]
fn test_update_rejects_unknown_agent() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    write_minimal_templates_yml(config_dir.path())?;

    let manager = crate::test_support::manager(config_dir.path());
    let options = UpdateOptions { agent: Some("nonexistent"), ..Default::default() };

    let result = install_with_catalogs(&manager, &options);
    assert!(result.is_err() == true);
    let err = result.unwrap_err().to_string();
    assert!(err.contains("not found in templates.yml") == true);
    assert!(err.contains("nonexistent") == true);
    assert!(err.contains("bogus") == true);
    assert!(err.contains("fake") == true);
    Ok(())
}

#[test]
fn test_update_rejects_unknown_language() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    write_minimal_templates_yml(config_dir.path())?;

    let manager = crate::test_support::manager(config_dir.path());
    let options = UpdateOptions { lang: Some("nonexistent"), ..Default::default() };

    let result = install_with_catalogs(&manager, &options);
    assert!(result.is_err() == true);
    let err = result.unwrap_err().to_string();
    assert!(err.contains("not found in templates.yml") == true);
    assert!(err.contains("nonexistent") == true);
    assert!(err.contains("Rust++") == true);
    assert!(err.contains("CppScript") == true);
    Ok(())
}

#[test]
fn test_update_accepts_known_agent() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    write_minimal_templates_yml(config_dir.path())?;

    fs::create_dir_all(config_dir.path().join("bogus"))?;
    fs::write(config_dir.path().join("bogus/instructions.md"), "test")?;

    let manager = crate::test_support::manager_in(config_dir.path(), workspace.path());
    let options = UpdateOptions { agent: Some("bogus"), dry_run: true, ..Default::default() };

    let result = install_with_catalogs(&manager, &options);
    assert!(result.is_ok() == true, "{:?}", result.err());
    Ok(())
}

#[test]
fn test_update_accepts_known_language() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    write_minimal_templates_yml(config_dir.path())?;

    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 100")?;

    let manager = crate::test_support::manager_in(config_dir.path(), workspace.path());
    let options = UpdateOptions { lang: Some("Rust++"), dry_run: true, ..Default::default() };

    let result = install_with_catalogs(&manager, &options);
    assert!(result.is_ok() == true);
    Ok(())
}

fn preflight_toplevel_cross_client_skill(
    existing_content: &str, tracked_sha: Option<String>, source_content: &str
) -> anyhow::Result<(PreflightPlan, Vec<ResolvedFile>)>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;
    fs::write(config_dir.path().join("skills/git-workflow/SKILL.md"), source_content)?;

    let target = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    fs::create_dir_all(target.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&target, existing_content)?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    if let Some(sha) = tracked_sha
    {
        tracker.record_installation(&target, sha, 5, LANG_NONE.into(), AGENT_ALL.into(), "skill".into());
    }

    let manager = crate::test_support::manager_in(config_dir.path(), workspace.path());
    let options = UpdateOptions { agent: Some("fake"), ..Default::default() };
    let resolved = TemplateEngine::new(&manager).resolve_all_files_with(&options, &manager.catalogs()?)?;
    let plan = manager.preflight_installation(&resolved.context, false, &options, &resolved.files, &resolved.directories, &tracker);
    Ok((plan?, resolved.files))
}

#[test]
fn test_preflight_cross_client_skill_same_tracked_file_refreshes_tracker() -> anyhow::Result<()>
{
    let content = "# Skill";
    let existing = tempfile::NamedTempFile::new()?;
    fs::write(existing.path(), content)?;
    let sha = FileTracker::calculate_sha256(existing.path())?;

    let (plan, files) = preflight_toplevel_cross_client_skill(content, Some(sha), content)?;
    let shared_actions: Vec<&PlannedFileAction> =
        plan.files.iter().filter(|planned| files[planned.index].target.ends_with(std::path::Path::new(".agents/skills/git-workflow/SKILL.md"))).collect();

    assert_eq!(shared_actions.len(), 1);
    assert_eq!(shared_actions[0].kind, PlannedFileActionKind::RefreshTracker);
    Ok(())
}

#[test]
fn test_execute_refresh_tracker_skips_copy() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let target = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    fs::create_dir_all(target.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&target, "# Skill")?;

    let source = config_dir.path().join("SKILL.md");
    fs::write(&source, "# Skill")?;
    let source_sha = FileTracker::calculate_sha256(&source)?;

    let files = vec![ResolvedFile::new(source, target.clone(), LANG_NONE, AGENT_ALL, "skill")];
    let plan = PreflightPlan { files: vec![PlannedFileAction { index: 0, source_sha: source_sha.clone(), kind: PlannedFileActionKind::RefreshTracker }] };
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    let manager = crate::test_support::manager(config_dir.path());

    manager.copy_files_with_tracking(&files, &plan, &mut tracker, 5)?;

    assert_eq!(fs::read_to_string(&target)?, "# Skill");
    let metadata = tracker.get_metadata(&target).ok_or_else(|| anyhow::anyhow!("expected tracker metadata"))?;
    assert_eq!(metadata.original_sha, source_sha);
    assert_eq!(metadata.template_version, 5);
    Ok(())
}

#[test]
fn test_preflight_cross_client_skill_different_tracked_file_errors() -> anyhow::Result<()>
{
    let existing = tempfile::NamedTempFile::new()?;
    fs::write(existing.path(), "# Existing")?;
    let sha = FileTracker::calculate_sha256(existing.path())?;

    let result = preflight_toplevel_cross_client_skill("# Existing", Some(sha), "# Skill");

    assert!(result.is_err() == true);
    let Err(err) = result
    else
    {
        panic!("expected preflight error");
    };
    assert!(err.to_string().contains("Installation preflight failed") == true);
    Ok(())
}

#[test]
fn test_preflight_cross_client_skill_modified_tracked_file_errors() -> anyhow::Result<()>
{
    let original = tempfile::NamedTempFile::new()?;
    fs::write(original.path(), "# Original")?;
    let sha = FileTracker::calculate_sha256(original.path())?;

    let result = preflight_toplevel_cross_client_skill("# Modified", Some(sha), "# Skill");

    assert!(result.is_err() == true);
    let Err(err) = result
    else
    {
        panic!("expected preflight error");
    };
    assert!(err.to_string().contains("local modifications") == true);
    Ok(())
}

#[test]
fn test_preflight_cross_client_skill_untracked_file_errors() -> anyhow::Result<()>
{
    let result = preflight_toplevel_cross_client_skill("# Existing", None, "# Skill");

    assert!(result.is_err() == true);
    let Err(err) = result
    else
    {
        panic!("expected preflight error");
    };
    assert!(err.to_string().contains("was not installed by slopctl") == true);
    Ok(())
}

#[test]
fn test_preflight_untracked_file_identical_to_template_is_recorded() -> anyhow::Result<()>
{
    let (plan, files) = preflight_toplevel_cross_client_skill("# Skill", None, "# Skill")?;

    let skill_action = plan
        .files
        .iter()
        .find(|action| files[action.index].target.ends_with(".agents/skills/git-workflow/SKILL.md"))
        .ok_or_else(|| anyhow::anyhow!("skill must be planned"))?;
    assert_eq!(skill_action.kind, PlannedFileActionKind::RefreshTracker, "an untracked copy of the template is recorded, not copied or rejected");
    Ok(())
}

#[test]
fn test_update_preflight_conflict_writes_nothing() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;
    let target = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    fs::create_dir_all(target.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&target, "# Untracked")?;

    let manager = crate::test_support::manager_in(config_dir.path(), workspace.path());
    let options = UpdateOptions { agent: Some("fake"), ..Default::default() };
    let result = install_with_catalogs(&manager, &options);

    assert!(result.is_err() == true);
    assert!(workspace.path().join("AGENTS.md").exists() == false);
    assert!(workspace.path().join(".fake").exists() == false);
    Ok(())
}
