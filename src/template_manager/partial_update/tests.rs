use std::fs;

use super::*;
use crate::test_support::cwd_test_guard;

/// Writes a minimal global template catalog with one language file, one language
/// skill, and one top-level skill, plus synthetic agent defaults for `bogus`.
fn setup_config(config_dir: &Path) -> anyhow::Result<()>
{
    setup_config_with_git_hook(config_dir, true)
}

/// Like `setup_config`, but optionally includes `scripts/hook.sh` in git-workflow.
fn setup_config_with_git_hook(config_dir: &Path, include_hook: bool) -> anyhow::Result<()>
{
    let yaml = "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\nlanguages:\n  Rust++:\n    files:\n      - source: \
                rpp-format.toml\n        target: '$workspace/.rpp.toml'\n    skills:\n      - source: 'skills/rpp-conventions'\n        target: \
                '$workspace'\nskills:\n  - source: 'skills/git-workflow'\n    target: '$workspace'\nintegration: {}\n";
    fs::write(config_dir.join("templates.yml"), yaml)?;
    fs::write(config_dir.join("AGENTS.md"), "<!-- SLOPCTL-TEMPLATE -->\n# Project\n")?;
    fs::write(config_dir.join("rpp-format.toml"), "max_width = 120\n")?;

    let git_skill = config_dir.join("skills/git-workflow");
    fs::create_dir_all(git_skill.join("scripts"))?;
    fs::write(git_skill.join("SKILL.md"), "# Git Workflow\n")?;
    if include_hook == true
    {
        fs::write(git_skill.join("scripts/hook.sh"), "#!/bin/sh\necho hook\n")?;
    }

    let rpp_skill = config_dir.join("skills/rpp-conventions");
    fs::create_dir_all(&rpp_skill)?;
    fs::write(rpp_skill.join("SKILL.md"), "# Rust++ Conventions\n")?;

    let defaults = "version: 1\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                    '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n";
    fs::write(config_dir.join(agent_defaults::AGENT_DEFAULTS_FILE), defaults)?;
    Ok(())
}

fn install_git_workflow_skill(manager: &TemplateManager) -> anyhow::Result<()>
{
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)
}

#[test]
fn test_update_partial_refreshes_language_file() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    let target = workspace.path().join(".rpp.toml");
    assert!(target.exists() == true);
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n");

    let tracker = FileTracker::new(workspace.path())?;
    assert!(tracker.get_metadata(&target).is_some() == true);
    Ok(())
}

#[test]
fn test_update_partial_refreshes_skill() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    let skill_md = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    assert!(skill_md.exists() == true);
    assert!(hook.exists() == true);
    Ok(())
}

#[test]
fn test_update_partial_customized_without_force_errors() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let target = workspace.path().join(".rpp.toml");
    fs::write(&target, "custom = true\n")?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let blocked = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false);
    let forced = if blocked.is_err() == true
    {
        manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, true, false)
    }
    else
    {
        Ok(())
    };
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(blocked.is_err() == true);
    let message = blocked.unwrap_err().to_string();
    assert!(message.contains("--force") == true);
    forced?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n");
    Ok(())
}

#[test]
fn test_update_partial_unknown_selector_errors() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_partial(&["nope.toml".to_string()], &["ghost".to_string()], Some("Rust++"), None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(result.is_err() == true);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("No template match") == true);
    assert!(message.contains("nope.toml") == true);
    assert!(message.contains("ghost") == true);
    Ok(())
}

#[test]
fn test_update_partial_dry_run_writes_nothing() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, true);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    assert!(workspace.path().join(".rpp.toml").exists() == false);
    Ok(())
}

#[test]
fn test_update_partial_rejects_agents_md() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_partial(&["AGENTS.md".to_string()], &[], None, None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(result.is_err() == true);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("AGENTS.md") == true);
    assert!(message.contains("merge") == true);
    Ok(())
}

#[test]
fn test_update_partial_file_inside_skill_suggests_skill_flag() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_partial(&[".agents/skills/git-workflow/SKILL.md".to_string()], &[], None, None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(result.is_err() == true);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("part of skill 'git-workflow'") == true, "error must name the owning skill: {}", message);
    assert!(message.contains("--skill git-workflow") == true, "error must suggest the skill selector: {}", message);
    Ok(())
}

#[test]
fn test_update_partial_prunes_upstream_removed_skill_file() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    install_git_workflow_skill(&manager)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    assert!(hook.exists() == true);

    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(hook.exists() == false);
    let tracker = FileTracker::new(workspace.path())?;
    assert!(tracker.get_metadata(&hook).is_none() == true);
    assert!(workspace.path().join(".agents/skills/git-workflow/SKILL.md").exists() == true);
    Ok(())
}

#[test]
fn test_update_partial_preserves_untracked_user_skill_file() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    install_git_workflow_skill(&manager)?;

    let notes = workspace.path().join(".agents/skills/git-workflow/notes.md");
    fs::write(&notes, "# My notes\n")?;

    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(notes.exists() == true);
    assert_eq!(fs::read_to_string(&notes)?, "# My notes\n");
    Ok(())
}

#[test]
fn test_update_partial_modified_stale_skill_file_requires_force() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    install_git_workflow_skill(&manager)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    fs::write(&hook, "#!/bin/sh\necho customized\n")?;

    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    let blocked = manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false);
    assert!(blocked.is_err() == true);
    assert!(blocked.unwrap_err().to_string().contains("--force") == true);
    assert!(hook.exists() == true);

    manager.update_partial(&[], &["git-workflow".to_string()], None, None, true, false)?;
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(hook.exists() == false);
    Ok(())
}

#[test]
fn test_update_partial_dry_run_reports_stale_without_deleting() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    install_git_workflow_skill(&manager)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, true)?;
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(hook.exists() == true);
    let tracker = FileTracker::new(workspace.path())?;
    assert!(tracker.get_metadata(&hook).is_some() == true);
    Ok(())
}

#[test]
fn test_update_partial_skill_only_leaves_language_file_untouched() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let lang_file = workspace.path().join(".rpp.toml");
    fs::write(&lang_file, "custom = true\n")?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert_eq!(fs::read_to_string(&lang_file)?, "custom = true\n");
    Ok(())
}

#[test]
fn test_update_partial_skill_only_does_not_install_other_skills() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(workspace.path().join(".agents/skills/git-workflow/SKILL.md").exists() == true);
    assert!(workspace.path().join(".agents/skills/rpp-conventions/SKILL.md").exists() == false);
    Ok(())
}

#[test]
fn test_update_partial_missing_cached_skill_errors() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    fs::remove_dir_all(config_dir.path().join("skills/git-workflow"))?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    assert!(result.is_err() == true);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("templates --update") == true);
    Ok(())
}

#[test]
fn test_update_partial_local_cache_only_no_github_hook() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let _hook = crate::github::set_test_hooks(
        Box::new(|_| panic!("update must not call GitHub list_directory_contents")),
        Box::new(|_| panic!("update must not call GitHub download_file"))
    );

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;
    let _ = std::env::set_current_dir(std::env::temp_dir());
    Ok(())
}

// -- update_full --

#[test]
fn test_update_full_refreshes_unmodified_files() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_full(Some("Rust++"), None, false, false)?;
    let target = workspace.path().join(".rpp.toml");
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n");

    // Upstream template change: an unmodified installed file is refreshed.
    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 140\n")?;
    let result = manager.update_full(Some("Rust++"), None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 140\n");
    Ok(())
}

#[test]
fn test_update_full_skips_modified_file_without_error() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_full(Some("Rust++"), None, false, false)?;

    let target = workspace.path().join(".rpp.toml");
    fs::write(&target, "max_width = 99\n")?;
    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 140\n")?;

    let result = manager.update_full(Some("Rust++"), None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 99\n", "modified file must be kept without an error");
    Ok(())
}

#[test]
fn test_update_full_force_overwrites_modified_file() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_full(Some("Rust++"), None, false, false)?;

    let target = workspace.path().join(".rpp.toml");
    fs::write(&target, "max_width = 99\n")?;

    let result = manager.update_full(Some("Rust++"), None, true, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n", "with --force the template must overwrite the modified file");
    Ok(())
}

#[test]
fn test_update_full_restores_deleted_file() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_full(Some("Rust++"), None, false, false)?;

    let target = workspace.path().join(".rpp.toml");
    fs::remove_file(&target)?;

    let result = manager.update_full(Some("Rust++"), None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    assert!(target.exists() == true, "deleted tracked file must be restored");
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n");
    Ok(())
}

#[test]
fn test_update_full_prunes_stale_skill_file() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    manager.update_full(None, None, false, false)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    assert!(hook.exists() == true, "hook must be installed initially");

    // Upstream removed the hook from the skill; full update prunes the tracked copy.
    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    let result = manager.update_full(None, None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    assert!(hook.exists() == false, "upstream-removed tracked skill file must be pruned");
    Ok(())
}

#[test]
fn test_update_full_dry_run_writes_nothing() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_full(Some("Rust++"), None, false, true);
    let _ = std::env::set_current_dir(std::env::temp_dir());

    result?;
    assert!(workspace.path().join(".rpp.toml").exists() == false, "dry run must not create files");
    assert!(workspace.path().join(".agents").exists() == false, "dry run must not create skill dirs");
    Ok(())
}

#[test]
fn test_update_full_local_cache_only_no_github_hook() -> anyhow::Result<()>
{
    let _guard = cwd_test_guard();
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    std::env::set_current_dir(workspace.path())?;

    let _hook = crate::github::set_test_hooks(
        Box::new(|_| panic!("update must not call GitHub list_directory_contents")),
        Box::new(|_| panic!("update must not call GitHub download_file"))
    );

    let manager = TemplateManager { config_dir: config_dir.path().to_path_buf(), global_dir: None };
    let result = manager.update_full(Some("Rust++"), None, false, false);
    let _ = std::env::set_current_dir(std::env::temp_dir());
    result?;
    Ok(())
}
