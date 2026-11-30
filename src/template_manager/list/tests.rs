use std::path::PathBuf;

use super::TemplateManager;
use crate::{
    file_tracker::{AGENT_ALL, FileTracker, LANG_NONE},
    test_support::RecordInstallation
};

#[test]
fn test_collect_managed_files_lists_only_tracked_files_that_exist() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let agents_md = workspace.path().join("AGENTS.md");
    std::fs::write(&agents_md, "# Project\n")?;
    let agent_file = workspace.path().join(".bogus/commands/init.md");
    std::fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    std::fs::write(&agent_file, "# init\n")?;
    // Written by the user or the agent app, never by slopctl.
    std::fs::write(workspace.path().join(".bogus/commands/mine.md"), "# mine\n")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agents_md, "sha1".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.record_installation(&agent_file, "sha2".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.record_installation(&workspace.path().join("gone.md"), "sha3".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());

    let collected = TemplateManager::collect_managed_files(workspace.path(), &tracker);

    let canonical_dir = std::fs::canonicalize(workspace.path())?;
    let relative: Vec<PathBuf> = collected.iter().map(|p| p.strip_prefix(&canonical_dir).unwrap_or(p).to_path_buf()).collect();
    assert_eq!(relative, vec![PathBuf::from(".bogus/commands/init.md"), PathBuf::from("AGENTS.md")], "only tracked files that exist are managed (SPEC-46)");
    Ok(())
}

#[test]
fn test_tracked_skill_names_ignores_untracked_empty_directories() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let empty_skill = workspace.path().join(".agents/skills/fake-stale-skill");
    let tracked_skill = workspace.path().join(".agents/skills/fake-active-skill/SKILL.md");
    std::fs::create_dir_all(&empty_skill)?;
    std::fs::create_dir_all(tracked_skill.parent().ok_or_else(|| anyhow::anyhow!("missing skill parent"))?)?;
    std::fs::write(&tracked_skill, "# Fake Active Skill")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&tracked_skill, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());

    let names = TemplateManager::tracked_skill_names(&tracker, workspace.path());

    assert_eq!(names, ["fake-active-skill".to_string()].into_iter().collect());
    Ok(())
}

/// Agent defaults for `bogus` (marker `.bogus`) and `fake` (marker `.fake`)
fn write_bogus_and_fake_defaults(config_dir: &std::path::Path) -> anyhow::Result<()>
{
    std::fs::write(
        config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE),
        "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    skill_dir: '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n  - \
         name: fake\n    markers:\n      - .fake\n    skill_dir: '$workspace/.fake/skills'\n    reads_cross_client_skills: true\n"
    )?;
    Ok(())
}

#[test]
fn test_detected_agent_names_reports_marker_only_agents() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    std::fs::create_dir(workspace.path().join(".bogus"))?;
    write_bogus_and_fake_defaults(config_dir.path())?;

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    assert_eq!(manager.detected_agent_names()?, vec!["bogus".to_string()]);
    Ok(())
}

#[test]
fn test_status_takes_installed_agents_from_the_tracker_and_shows_markers_as_hints() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    write_bogus_and_fake_defaults(config_dir.path())?;
    std::fs::create_dir(workspace.path().join(".bogus"))?;
    std::fs::create_dir(workspace.path().join(".fake"))?;
    let fake_file = workspace.path().join(".fake/instructions.md");
    std::fs::write(&fake_file, "fake\n")?;
    std::fs::write(workspace.path().join(".bogus/instructions.md"), "written by the agent app\n")?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&fake_file, "sha".into(), 5, LANG_NONE.into(), "fake".into(), "agent".into());
    tracker.save()?;

    let mut manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let captured = crate::test_support::capture(&mut manager);
    manager.status(true)?;

    // Paths are compared with forward slashes on every platform.
    let out = captured.out.text().replace('\\', "/");
    assert!(out.contains("Installed agents: fake\n") == true, "got: {}", out);
    assert!(out.contains("Detected, not installed: bogus (use 'slopctl init --agent <agent>' to install)") == true, "got: {}", out);
    assert!(out.contains(".fake/instructions.md") == true && out.contains(".bogus/instructions.md") == false, "only tracked files are managed: {}", out);

    let only_installed = tempfile::TempDir::new()?;
    let mut tracker = FileTracker::new(only_installed.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&only_installed.path().join("x.md"), "sha".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;
    std::fs::create_dir(only_installed.path().join(".bogus"))?;
    let mut manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), only_installed.path());
    let captured = crate::test_support::capture(&mut manager);
    manager.status(false)?;
    assert!(captured.out.text().contains("Detected, not installed") == false, "an installed agent's marker is no hint");
    Ok(())
}
