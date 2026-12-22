use std::fs;

use super::*;
use crate::{agent_defaults, test_support::RecordInstallation};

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

    let defaults = "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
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
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    let result = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false);

    result?;
    let target = workspace.path().join(".rpp.toml");
    assert!(target.exists() == true);
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&target).is_some() == true);
    Ok(())
}

#[test]
fn test_update_partial_refreshes_skill() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let result = manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false);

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
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let target = workspace.path().join(".rpp.toml");
    fs::write(&target, "custom = true\n")?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    let blocked = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false);
    let forced = if blocked.is_err() == true
    {
        manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, true, false)
    }
    else
    {
        Ok(())
    };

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
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    let result = manager.update_partial(&["nope.toml".to_string()], &["ghost".to_string()], Some("Rust++"), None, false, false);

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
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    let result = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, true);

    result?;
    assert!(workspace.path().join(".rpp.toml").exists() == false);
    Ok(())
}

#[test]
fn test_update_partial_rejects_agents_md() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let result = manager.update_partial(&["AGENTS.md".to_string()], &[], None, None, false, false);

    assert!(result.is_err() == true);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("AGENTS.md") == true);
    assert!(message.contains("Run 'slopctl update' without --file to sync its sections") == true, "{message}");
    Ok(())
}

#[test]
fn test_update_partial_file_inside_skill_suggests_skill_flag() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let result = manager.update_partial(&[".agents/skills/git-workflow/SKILL.md".to_string()], &[], None, None, false, false);

    assert!(result.is_err() == true);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("part of skill 'git-workflow'") == true, "error must name the owning skill: {}", message);
    assert!(message.contains("--skill git-workflow") == true, "error must suggest the skill selector: {}", message);
    Ok(())
}

#[test]
fn test_update_partial_prunes_upstream_removed_skill_file() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_git_workflow_skill(&manager)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    assert!(hook.exists() == true);

    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;

    assert!(hook.exists() == false);
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&hook).is_none() == true);
    assert!(workspace.path().join(".agents/skills/git-workflow/SKILL.md").exists() == true);
    Ok(())
}

#[test]
fn test_update_partial_preserves_untracked_user_skill_file() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_git_workflow_skill(&manager)?;

    let notes = workspace.path().join(".agents/skills/git-workflow/notes.md");
    fs::write(&notes, "# My notes\n")?;

    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;

    assert!(notes.exists() == true);
    assert_eq!(fs::read_to_string(&notes)?, "# My notes\n");
    Ok(())
}

#[test]
fn test_update_partial_modified_stale_skill_file_requires_force() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_git_workflow_skill(&manager)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    fs::write(&hook, "#!/bin/sh\necho customized\n")?;

    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    let blocked = manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false);
    assert!(blocked.is_err() == true);
    assert!(blocked.unwrap_err().to_string().contains("--force") == true);
    assert!(hook.exists() == true);

    manager.update_partial(&[], &["git-workflow".to_string()], None, None, true, false)?;

    assert!(hook.exists() == false);
    Ok(())
}

#[test]
fn test_update_partial_dry_run_reports_stale_without_deleting() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_git_workflow_skill(&manager)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, true)?;

    assert!(hook.exists() == true);
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&hook).is_some() == true);
    Ok(())
}

#[test]
fn test_update_partial_skill_only_leaves_language_file_untouched() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let lang_file = workspace.path().join(".rpp.toml");
    fs::write(&lang_file, "custom = true\n")?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;

    assert_eq!(fs::read_to_string(&lang_file)?, "custom = true\n");
    Ok(())
}

#[test]
fn test_update_partial_skill_only_does_not_install_other_skills() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;

    assert!(workspace.path().join(".agents/skills/git-workflow/SKILL.md").exists() == true);
    assert!(workspace.path().join(".agents/skills/rpp-conventions/SKILL.md").exists() == false);
    Ok(())
}

#[test]
fn test_update_partial_missing_cached_skill_errors() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    fs::remove_dir_all(config_dir.path().join("skills/git-workflow"))?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let result = manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false);

    assert!(result.is_err() == true);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("templates --update") == true);
    Ok(())
}

#[test]
fn test_update_partial_makes_no_network_requests() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let mut server = mockito::Server::new();
    let no_network = server.mock("GET", mockito::Matcher::Any).expect(0).create();
    let mut manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    manager.github = crate::test_support::mock_github(&server);
    manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false)?;
    no_network.assert();
    Ok(())
}

// -- update_full --

#[test]
fn test_update_full_refreshes_unmodified_files() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    manager.update_full(Some("Rust++"), None, false, false)?;
    let target = workspace.path().join(".rpp.toml");
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n");

    // Upstream template change: an unmodified installed file is refreshed.
    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 140\n")?;
    let result = manager.update_full(Some("Rust++"), None, false, false);

    result?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 140\n");
    Ok(())
}

#[test]
fn test_update_full_reports_a_directory_at_a_target() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    fs::create_dir_all(workspace.path().join(".rpp.toml"))?;

    let result = manager.update_full(Some("Rust++"), None, false, false);
    assert!(result.is_err_and(|e| e.to_string().contains(".rpp.toml' exists as a directory") == true) == true);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_update_full_reports_an_unreadable_target() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    manager.update_full(Some("Rust++"), None, false, false)?;
    let target = workspace.path().join(".rpp.toml");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o000))?;

    let result = manager.update_full(Some("Rust++"), None, false, false);
    fs::set_permissions(&target, fs::Permissions::from_mode(0o644))?;
    assert!(result.is_err() == true, "a target that cannot be hashed is an error");
    Ok(())
}

#[test]
fn test_update_full_skips_modified_file_without_error() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    manager.update_full(Some("Rust++"), None, false, false)?;

    let target = workspace.path().join(".rpp.toml");
    fs::write(&target, "max_width = 99\n")?;
    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 140\n")?;

    let result = manager.update_full(Some("Rust++"), None, false, false);

    result?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 99\n", "modified file must be kept without an error");
    Ok(())
}

#[test]
fn test_update_full_force_overwrites_modified_file() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    manager.update_full(Some("Rust++"), None, false, false)?;

    let target = workspace.path().join(".rpp.toml");
    fs::write(&target, "max_width = 99\n")?;

    let result = manager.update_full(Some("Rust++"), None, true, false);

    result?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n", "with --force the template must overwrite the modified file");
    Ok(())
}

#[test]
fn test_update_full_restores_deleted_file() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    manager.update_full(Some("Rust++"), None, false, false)?;

    let target = workspace.path().join(".rpp.toml");
    fs::remove_file(&target)?;

    let result = manager.update_full(Some("Rust++"), None, false, false);

    result?;
    assert!(target.exists() == true, "deleted tracked file must be restored");
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n");
    Ok(())
}

#[test]
fn test_update_full_prunes_stale_skill_file() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    manager.update_full(None, None, false, false)?;

    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    assert!(hook.exists() == true, "hook must be installed initially");

    // Upstream removed the hook from the skill; full update prunes the tracked copy.
    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    let result = manager.update_full(None, None, false, false);

    result?;
    assert!(hook.exists() == false, "upstream-removed tracked skill file must be pruned");
    Ok(())
}

#[test]
fn test_update_full_dry_run_writes_nothing() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let mut manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    let captured = crate::test_support::capture(&mut manager);
    let result = manager.update_full(Some("Rust++"), None, false, true);

    result?;
    let output = captured.out.text();
    assert!(
        output.contains("→ Files that would be refreshed:\n") == true && output.ends_with(&format!("\n✓ {}\n", crate::ui::DRY_RUN_COMPLETE)) == true,
        "{}",
        output
    );
    assert!(workspace.path().join(".rpp.toml").exists() == false, "dry run must not create files");
    assert!(workspace.path().join(".agents").exists() == false, "dry run must not create skill dirs");
    Ok(())
}

#[test]
fn test_update_full_makes_no_network_requests() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;

    let mut server = mockito::Server::new();
    let no_network = server.mock("GET", mockito::Matcher::Any).expect(0).create();
    let mut manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    manager.github = crate::test_support::mock_github(&server);
    let result = manager.update_full(Some("Rust++"), None, false, false);
    result?;
    no_network.assert();
    Ok(())
}

// -- error paths and less common scopes --

/// Config dir with the standard catalog and a manager for an empty workspace
fn fixture() -> anyhow::Result<(tempfile::TempDir, tempfile::TempDir, TemplateManager)>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    install_rpp(workspace.path())?;
    Ok((config_dir, workspace, manager))
}

/// Records `Rust++` as installed the way `init` leaves it: an AGENTS.md entry owned by the language
///
/// Only `init` installs a language (SPEC-31), and `update` never touches AGENTS.md, so this
/// entry makes `--lang Rust++` a valid scope without writing any file the tests inspect.
fn install_rpp(workspace: &Path) -> anyhow::Result<()>
{
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.record_installation(&workspace.join("AGENTS.md"), "sha".into(), 5, "Rust++".into(), crate::file_tracker::AGENT_ALL.into(), "main".into());
    tracker.save()
}

/// Installs the `Rust++` language file `.rpp.toml` and returns its path
fn install_language_file(manager: &TemplateManager) -> anyhow::Result<PathBuf>
{
    manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false)?;
    Ok(manager.workspace.join(".rpp.toml"))
}

#[test]
fn test_update_commands_need_global_templates() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());

    let partial = manager.update_partial(&[".rpp.toml".to_string()], &[], None, None, false, false);
    assert!(partial.is_err_and(|e| e.to_string().contains("Global templates not found")) == true);
    let full = manager.update_full(None, None, false, false);
    assert!(full.is_err_and(|e| e.to_string().contains("Global templates not found")) == true);
    Ok(())
}

#[test]
fn test_update_commands_report_broken_catalogs_and_trackers() -> anyhow::Result<()>
{
    let (config_dir, workspace, manager) = fixture()?;
    crate::test_support::break_tracker(workspace.path());
    assert!(manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false).is_err() == true);
    assert!(manager.update_full(None, None, false, false).is_err() == true);

    fs::write(config_dir.path().join("templates.yml"), "version: [broken")?;
    assert!(manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false).is_err() == true);
    Ok(())
}

#[test]
fn test_update_commands_never_install_a_language_or_agent() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    setup_config(config_dir.path())?;
    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let lang_hint = "Language 'Rust++' is not installed in this workspace.\nUse 'slopctl init --lang Rust++' to install it.";

    let full = manager.update_full(Some("Rust++"), None, false, false);
    assert!(full.is_err_and(|e| e.to_string() == lang_hint) == true, "a catalog language that is not installed is rejected (SPEC-31)");
    let partial = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false);
    assert!(partial.is_err_and(|e| e.to_string() == lang_hint) == true, "partial update rejects it the same way");
    let agent = manager.update_full(None, Some("bogus"), false, false);
    assert!(agent.is_err_and(|e| e.to_string() == "Agent 'bogus' is not installed in this workspace.\nUse 'slopctl init --agent bogus' to install it.") == true);
    assert!(workspace.path().join(".rpp.toml").exists() == false, "no language file is written");
    Ok(())
}

#[test]
fn test_update_commands_reject_unknown_languages_and_agents() -> anyhow::Result<()>
{
    let (_config_dir, workspace, manager) = fixture()?;

    let partial_lang = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Cobol"), None, false, false);
    assert!(partial_lang.is_err_and(|e| e.to_string().contains("Available languages: Rust++")) == true);
    let full_lang = manager.update_full(Some("Cobol"), None, false, false);
    assert!(full_lang.is_err_and(|e| e.to_string().contains("Language 'Cobol' not found")) == true);
    assert!(manager.update_partial(&[".rpp.toml".to_string()], &[], None, Some("ghost"), false, false).is_err() == true);

    // An agent installed earlier that the catalog no longer knows passes the install check but cannot be resolved.
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&workspace.path().join("GONE.md"), "sha".into(), 5, crate::file_tracker::LANG_NONE.into(), "gone".into(), "agent".into());
    tracker.save()?;
    assert!(manager.update_full(None, Some("gone"), false, false).is_err() == true);
    Ok(())
}

#[test]
fn test_update_partial_defaults_to_the_installed_language_and_takes_absolute_paths() -> anyhow::Result<()>
{
    let (config_dir, workspace, manager) = fixture()?;
    let target = install_language_file(&manager)?;
    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 140\n")?;

    manager.update_partial(&[target.to_string_lossy().into_owned()], &[], None, None, false, false)?;
    assert_eq!(fs::read_to_string(workspace.path().join(".rpp.toml"))?, "max_width = 140\n");
    Ok(())
}

#[test]
fn test_update_partial_refreshes_several_skills_at_once() -> anyhow::Result<()>
{
    let (_config_dir, workspace, manager) = fixture()?;

    manager.update_partial(&[], &["git-workflow".to_string(), "rpp-conventions".to_string()], Some("Rust++"), None, false, false)?;
    assert!(workspace.path().join(".agents/skills/git-workflow/SKILL.md").is_file() == true);
    assert!(workspace.path().join(".agents/skills/rpp-conventions/SKILL.md").is_file() == true);
    Ok(())
}

#[test]
fn test_update_partial_lists_available_targets_for_unmatched_selectors() -> anyhow::Result<()>
{
    let (_config_dir, _workspace, manager) = fixture()?;

    let result = manager.update_partial(&[".rpp.toml".to_string(), "nope.toml".to_string()], &[], Some("Rust++"), None, false, false);
    let message = result.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(message.contains("Available files:\n  .rpp.toml") == true, "{}", message);
    assert!(message.contains("Available skills:\n  (none)") == true, "{}", message);
    Ok(())
}

#[test]
fn test_update_partial_needs_every_installed_skill_in_the_cache() -> anyhow::Result<()>
{
    let (config_dir, _workspace, manager) = fixture()?;
    install_language_file(&manager)?;
    fs::remove_dir_all(config_dir.path().join("skills/rpp-conventions"))?;

    let result = manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false);
    assert!(result.is_err_and(|e| e.to_string().contains("templates --update")) == true);
    Ok(())
}

#[test]
fn test_update_commands_report_unreadable_tracked_targets() -> anyhow::Result<()>
{
    let (_config_dir, _workspace, manager) = fixture()?;
    let target = install_language_file(&manager)?;
    fs::remove_file(&target)?;
    fs::create_dir_all(&target)?;

    assert!(manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), None, false, false).is_err() == true);
    assert!(manager.update_full(Some("Rust++"), None, false, false).is_err() == true);
    Ok(())
}

#[test]
fn test_update_commands_report_unwritable_targets() -> anyhow::Result<()>
{
    let (_config_dir, workspace, manager) = fixture()?;
    let skills = workspace.path().join(".agents/skills");
    fs::create_dir_all(&skills)?;
    fs::write(skills.join("git-workflow"), "a file where the skill directory belongs")?;

    assert!(manager.update_partial(&[], &["git-workflow".to_string()], None, None, false, false).is_err() == true);
    assert!(manager.update_full(None, None, false, false).is_err() == true);
    Ok(())
}

#[test]
fn test_update_full_keeps_modified_stale_files_and_forgets_deleted_ones() -> anyhow::Result<()>
{
    let (config_dir, workspace, manager) = fixture()?;
    install_git_workflow_skill(&manager)?;
    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");

    fs::write(&hook, "#!/bin/sh\necho mine\n")?;
    manager.update_full(None, None, false, false)?;
    assert_eq!(fs::read_to_string(&hook)?, "#!/bin/sh\necho mine\n", "a modified stale file is kept without --force");

    fs::remove_file(&hook)?;
    manager.update_full(None, None, false, false)?;
    assert!(FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_metadata(&hook).is_none() == true, "a deleted stale file leaves the tracker");
    Ok(())
}

#[test]
fn test_update_full_reports_stale_files_it_cannot_check_or_delete() -> anyhow::Result<()>
{
    let (config_dir, workspace, manager) = fixture()?;
    install_git_workflow_skill(&manager)?;
    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;
    let hook = workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh");
    fs::remove_file(&hook)?;
    fs::create_dir_all(&hook)?;

    assert!(manager.update_full(None, None, false, false).is_err() == true, "a directory cannot be hashed");
    assert!(manager.update_full(None, None, true, false).is_err() == true, "a directory cannot be deleted as a file");
    Ok(())
}

#[test]
fn test_update_full_dry_run_previews_overwrites_and_stale_removals() -> anyhow::Result<()>
{
    let (config_dir, workspace, manager) = fixture()?;
    install_git_workflow_skill(&manager)?;
    fs::write(config_dir.path().join("skills/git-workflow/SKILL.md"), "# Git Workflow v2\n")?;
    fs::remove_file(config_dir.path().join("skills/git-workflow/scripts/hook.sh"))?;

    manager.update_full(None, None, false, true)?;
    assert_eq!(fs::read_to_string(workspace.path().join(".agents/skills/git-workflow/SKILL.md"))?, "# Git Workflow\n");
    assert!(workspace.path().join(".agents/skills/git-workflow/scripts/hook.sh").exists() == true);
    Ok(())
}

#[test]
fn test_update_full_keeps_a_file_merge_wrote_until_forced() -> anyhow::Result<()>
{
    let (config_dir, _workspace, manager) = fixture()?;
    manager.update_full(Some("Rust++"), None, false, false)?;
    let target = manager.workspace.join(".rpp.toml");

    // Record the file the way `merge` did before v27.0.0: the merged SHA plus the template SHA.
    let merged = "max_width = 120\n# merged\n";
    fs::write(&target, merged)?;
    let mut tracker = FileTracker::new(&manager.workspace, crate::test_support::fixed_now)?;
    let metadata = tracker.get_metadata(&target).cloned().ok_or_else(|| anyhow::anyhow!("not tracked"))?;
    let template_sha = FileTracker::calculate_sha256(&config_dir.path().join("rpp-format.toml"))?;
    let merged_sha = FileTracker::calculate_sha256_bytes(merged.as_bytes());
    tracker.record(&target, merged_sha.clone(), 5, &crate::file_tracker::Provenance {
        lang:     metadata.lang.clone(),
        agent:    metadata.agent.clone(),
        category: metadata.category.clone(),
        origin:   metadata.origin.clone()
    });
    tracker.save()?;
    let path = manager.workspace.join(".slopctl/tracker.yml");
    let legacy = fs::read_to_string(&path)?.replacen(
        &format!("original_sha: {}\n", merged_sha),
        &format!("original_sha: {}\n    template_sha: {}\n", merged_sha, template_sha),
        1
    );
    fs::write(&path, legacy)?;

    manager.update_full(Some("Rust++"), None, false, false)?;
    assert_eq!(fs::read_to_string(&target)?, merged, "the merged content reads as edited and is kept");

    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 140\n")?;
    manager.update_full(Some("Rust++"), None, false, false)?;
    assert_eq!(fs::read_to_string(&target)?, merged, "kept when the template moves on, too");

    manager.update_full(Some("Rust++"), None, true, false)?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 140\n");
    Ok(())
}

#[test]
fn test_update_full_does_not_create_files_for_agents_that_were_never_installed() -> anyhow::Result<()>
{
    let (config_dir, workspace, manager) = fixture()?;
    let catalog = fs::read_to_string(config_dir.path().join("templates.yml"))?
        .replace("  bogus: {}\n", "  bogus:\n    instructions:\n      - source: bogus.md\n        target: '$workspace/BOGUS.md'\n");
    fs::write(config_dir.path().join("templates.yml"), catalog)?;
    fs::write(config_dir.path().join("bogus.md"), "# Bogus\n")?;
    fs::create_dir_all(workspace.path().join(".bogus"))?;

    manager.update_full(None, None, false, false)?;
    assert!(workspace.path().join("BOGUS.md").exists() == false, "a marker directory is not an install record");

    // A tracked entry without owners does not install the agent either (SPEC-19, SPEC-42).
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(
        &workspace.path().join("BOGUS.md"),
        "sha".into(),
        5,
        crate::file_tracker::LANG_NONE.into(),
        crate::file_tracker::AGENT_ALL.into(),
        "agent".into()
    );
    tracker.save()?;
    manager.update_full(None, None, false, false)?;
    assert!(workspace.path().join("BOGUS.md").exists() == false, "only an installed agent's files are in scope");

    // Once bogus owns an entry, its missing files are created.
    tracker.record_installation(&workspace.path().join("BOGUS.md"), "sha".into(), 5, crate::file_tracker::LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;
    manager.update_full(None, None, false, false)?;
    assert_eq!(fs::read_to_string(workspace.path().join("BOGUS.md"))?, "# Bogus\n");
    Ok(())
}

#[test]
fn test_update_full_never_prunes_skill_files_outside_the_workspace() -> anyhow::Result<()>
{
    let (_config_dir, workspace, manager) = fixture()?;
    install_git_workflow_skill(&manager)?;
    let userprofile = tempfile::TempDir::new()?;
    let shared = userprofile.path().join(".bogus/skills/git-workflow/old.md");
    fs::create_dir_all(shared.with_file_name(""))?;
    fs::write(&shared, "shared by other projects")?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(
        &shared,
        FileTracker::calculate_sha256(&shared)?,
        5,
        crate::file_tracker::LANG_NONE.into(),
        crate::file_tracker::AGENT_ALL.into(),
        "skill".into()
    );
    tracker.save()?;

    manager.update_full(None, None, false, false)?;
    assert!(shared.exists() == true);
    assert!(FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_metadata(&shared).is_some() == true);
    Ok(())
}

#[test]
fn test_update_full_narrowed_still_resolves_the_whole_workspace() -> anyhow::Result<()>
{
    let (config_dir, workspace, manager) = fixture()?;
    let catalog = fs::read_to_string(config_dir.path().join("templates.yml"))?
        .replace("languages:\n", "languages:\n  Cobol:\n    skills:\n      - source: 'skills/cobol-style'\n        target: '$workspace'\n");
    fs::write(config_dir.path().join("templates.yml"), catalog)?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&workspace.path().join("COBOL.md"), "sha".into(), 5, "Cobol".into(), crate::file_tracker::AGENT_ALL.into(), "language".into());
    tracker.save()?;

    let result = manager.update_full(Some("Rust++"), None, false, false);
    assert!(result.is_err_and(|e| e.to_string().contains("templates --update")) == true, "the installed Cobol skill is missing from the cache");
    Ok(())
}
