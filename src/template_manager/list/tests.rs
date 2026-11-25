use std::path::PathBuf;

use super::TemplateManager;
use crate::{
    file_tracker::{AGENT_ALL, FileTracker, LANG_NONE},
    test_support::RecordInstallation
};

#[test]
fn test_collect_managed_files_dedups_across_sources() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    // templates.yml whose agent BoM yields a './'-prefixed workspace path.
    std::fs::write(
        config_dir.path().join("templates.yml"),
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus:\n    prompts:\n      - source: bogus/init.md\n        target: \
         '$workspace/.bogus/commands/init.md'\nlanguages: {}\n"
    )?;

    // AGENTS.md and the agent file exist on disk and are tracked (relative keys).
    let agents_md = workspace.path().join("AGENTS.md");
    std::fs::write(&agents_md, "# Project\n")?;
    let agent_file = workspace.path().join(".bogus/commands/init.md");
    std::fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    std::fs::write(&agent_file, "# init\n")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agents_md, "sha1".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.record_installation(&agent_file, "sha2".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());

    // agents_md_path is passed as an absolute path, matching list_workspace.
    let collected =
        TemplateManager::collect_managed_files(workspace.path(), crate::template_engine::load_template_config(config_dir.path()).ok().as_ref(), &tracker, &agents_md);

    let canonical_dir = std::fs::canonicalize(workspace.path())?;
    let relative: Vec<PathBuf> = collected.iter().map(|p| p.strip_prefix(&canonical_dir).unwrap_or(p).to_path_buf()).collect();

    let agents_md_count = relative.iter().filter(|p| p.as_os_str() == "AGENTS.md").count();
    assert_eq!(agents_md_count, 1, "AGENTS.md must appear exactly once, got {:?}", relative);

    let mut deduped = relative.clone();
    deduped.sort();
    deduped.dedup();
    assert_eq!(deduped.len(), relative.len(), "managed files must contain no duplicate spellings: {:?}", relative);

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

#[test]
fn test_installed_agent_names_detects_marker_only_agent() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    std::fs::create_dir(workspace.path().join(".bogus"))?;
    std::fs::write(
        config_dir.path().join(crate::agent_defaults::AGENT_DEFAULTS_FILE),
        "version: 1\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
         '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n"
    )?;

    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let agents = manager.installed_agent_names(workspace.path())?;

    assert_eq!(agents, vec!["bogus".to_string()]);
    Ok(())
}

#[test]
fn test_installed_agent_names_detects_bogus_from_defaults() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    std::fs::create_dir(workspace.path().join(".bogus"))?;
    std::fs::write(
        config_dir.path().join(crate::agent_defaults::AGENT_DEFAULTS_FILE),
        "version: 1\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
         '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n"
    )?;

    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let agents = manager.installed_agent_names(workspace.path())?;

    assert_eq!(agents, vec!["bogus".to_string()]);
    Ok(())
}
