use std::{fs, path::PathBuf};

use super::{KeepReason, PurgeTargets, TemplateManager, keep_reason, split_user_owned};
use crate::{
    agent_defaults::AGENT_DEFAULTS_FILE,
    bom::BillOfMaterials,
    file_tracker::{AGENT_ALL, FileStatus, FileTracker, LANG_NONE},
    template_engine,
    test_support::{RecordInstallation, ScriptedPrompt}
};

fn write_synthetic_agent_defaults(config_dir: &std::path::Path, agents: &[(&str, bool, Option<&str>, Option<&str>)]) -> anyhow::Result<()>
{
    let entries = agents
        .iter()
        .map(|(name, reads_cross_client_skills, userprofile_skill_dir, skill_dir_override)| {
            let userprofile = userprofile_skill_dir.map(|dir| format!("    userprofile_skill_dir: '{dir}'\n")).unwrap_or_default();
            let skill = skill_dir_override.map(|d| format!("'{d}'")).unwrap_or_else(|| format!("'$workspace/.{name}/skills'"));
            format!(
                "  - name: {name}\n    markers:\n      - .{name}\n    prompt_dir: '$workspace/.{name}/prompts'\n    skill_dir: {skill}\n{userprofile}    \
                 reads_cross_client_skills: {reads_cross_client_skills}\n"
            )
        })
        .collect::<Vec<_>>()
        .join("");
    fs::write(config_dir.join(AGENT_DEFAULTS_FILE), format!("version: 2\nagents:\n{entries}"))?;
    Ok(())
}

fn bogus_agent_dirs() -> Vec<PathBuf>
{
    vec![PathBuf::from("/home/user/project/.bogus"), PathBuf::from("/home/user/project/.bogus/skills")]
}

#[test]
fn test_path_belongs_to_bogus()
{
    let path = PathBuf::from("/home/user/project/.bogus/skills/my-skill/SKILL.md");
    assert!(TemplateManager::path_belongs_to_agent(&path, &bogus_agent_dirs()) == true);
}

#[test]
fn test_path_does_not_belong_to_other_agent_dirs()
{
    let path = PathBuf::from("/home/user/project/.fake/skills/foo/SKILL.md");
    assert!(TemplateManager::path_belongs_to_agent(&path, &bogus_agent_dirs()) == false);
}

#[test]
fn test_path_no_agent_directory()
{
    let path = PathBuf::from("/home/user/project/AGENTS.md");
    assert!(TemplateManager::path_belongs_to_agent(&path, &bogus_agent_dirs()) == false);
}

#[test]
fn test_path_with_agent_named_ancestor_does_not_match()
{
    // A path component equal to the agent name outside its dirs must not match.
    let path = PathBuf::from("/home/bogus/project/.agents/skills/foo/SKILL.md");
    let dirs = vec![PathBuf::from("/home/bogus/project/.bogus"), PathBuf::from("/home/bogus/project/.bogus/skills")];
    assert!(TemplateManager::path_belongs_to_agent(&path, &dirs) == false);
}

#[test]
fn test_path_belongs_with_empty_dirs_is_false()
{
    let path = PathBuf::from("/home/user/project/.bogus/skills/foo/SKILL.md");
    assert!(TemplateManager::path_belongs_to_agent(&path, &[]) == false);
}

#[test]
fn test_resolve_workspace_path_skips_instructions()
{
    assert!(BillOfMaterials::resolve_workspace_path("$instructions").is_none() == true);
    assert!(BillOfMaterials::resolve_workspace_path("$instructions/rpp.md").is_none() == true);
}

#[test]
fn test_resolve_workspace_path_resolves_workspace()
{
    let result = BillOfMaterials::resolve_workspace_path("$workspace/.rpp.toml");
    assert!(result.is_some() == true);
    assert_eq!(result.unwrap(), PathBuf::from("./.rpp.toml"));
}

#[test]
fn test_remove_lang_unknown_no_error() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let config_path = dir.path().join("templates.yml");
    let yaml = "languages:\n  Rust++:\n    files: []\n";
    fs::write(&config_path, yaml)?;

    let manager = crate::test_support::manager(dir.path().to_path_buf());
    let result = manager.remove(None, Some("nonexistent"), false, true, &mut crate::test_support::ScriptedPrompt::default());
    assert!(result.is_ok() == true);
    Ok(())
}

#[test]
fn test_remove_agent_falls_back_to_file_tracker() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nagents:\n  fake:\n    instructions: []\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None), ("fake", true, None, None)])?;

    let agent_file = workspace.path().join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, "test")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agent_file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("bogus"), None, false, true, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    Ok(())
}

#[test]
fn test_remove_lang_falls_back_to_file_tracker() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nlanguages:\n  CppScript:\n    files: []\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;

    let lang_file = workspace.path().join(".rpp.toml");
    fs::write(&lang_file, "max_width = 100")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&lang_file, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "language".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(None, Some("Rust++"), false, true, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    // Tracker must not report Rust++ after removal (dry-run, so tracker is unchanged — no invariant check here)
    Ok(())
}

#[test]
fn test_remove_lang_removes_tracked_stale_file_when_language_exists() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nlanguages:\n  Rust++:\n    files: []\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let stale_file = workspace.path().join(".rpp-legacy.toml");
    fs::write(&stale_file, "legacy = true")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&stale_file, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "language".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    manager.remove(None, Some("Rust++"), true, false, &mut crate::test_support::ScriptedPrompt::default())?;

    assert!(stale_file.exists() == false, "tracked stale language file must be removed even when the language remains in the catalog");
    assert!(FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_metadata(&stale_file).is_none() == true);
    Ok(())
}

#[test]
fn test_remove_lang_releases_shared_file_owner_and_keeps_file() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nlanguages:\n  Rust++:\n    files: []\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let shared_file = workspace.path().join(".gitignore");
    fs::write(&shared_file, "target/\n")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&shared_file, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "language".into());
    tracker.record_installation(&shared_file, "sha1".into(), 5, "CppScript".into(), AGENT_ALL.into(), "language".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    manager.remove(None, Some("Rust++"), true, false, &mut crate::test_support::ScriptedPrompt::default())?;

    assert!(shared_file.exists() == true, "shared file must remain for its other language owner");
    let tracker_after = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    let metadata = tracker_after.get_metadata(&shared_file).ok_or_else(|| anyhow::anyhow!("missing shared file metadata"))?;
    assert_eq!(metadata.lang, vec!["CppScript".to_string()]);
    assert_eq!(metadata.ref_count, 1);
    Ok(())
}

#[test]
fn test_remove_lang_fallback_removes_language_skills_but_keeps_main() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let lang_file = workspace.path().join(".rpp.toml");
    let main_file = workspace.path().join("AGENTS.md");
    let skill_dir = workspace.path().join(".bogus/skills/rpp-conventions");
    fs::create_dir_all(&skill_dir)?;
    let skill_file = skill_dir.join("SKILL.md");
    fs::write(&lang_file, "max_width = 100")?;
    fs::write(&main_file, "# Agents")?;
    fs::write(&skill_file, "# Skill")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&lang_file, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "language".into());
    tracker.record_installation(&main_file, "sha2".into(), 5, "Rust++".into(), AGENT_ALL.into(), "main".into());
    tracker.record_installation(&skill_file, "sha3".into(), 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(None, Some("Rust++"), true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(lang_file.exists() == false);
    assert!(skill_file.exists() == false);
    assert!(main_file.exists() == true);
    // Tracker consistency invariant: language must no longer be reported as installed
    let tracker_after = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker_after.get_installed_languages().into_iter().next().is_none() == true, "tracker must report no language after remove --lang");
    Ok(())
}

#[test]
fn test_remove_lang_discovers_template_skill_files() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nlanguages:\n  Rust++:\n    skills:\n      - source: skills/rpp-skill\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let skill_dir = workspace.path().join(".agents/skills/rpp-skill");
    fs::create_dir_all(&skill_dir)?;
    let skill_file = skill_dir.join("SKILL.md");
    fs::write(&skill_file, "# Rust++ Coding Conventions")?;
    record_lang_skill_files(workspace.path(), &[&skill_file])?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(None, Some("Rust++"), true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(skill_file.exists() == false);
    Ok(())
}

#[test]
fn test_remove_lang_discovers_url_skill_by_source_path_name() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nlanguages:\n  Rust++:\n    skills:\n      - source: https://example.com/fake/repo/tree/main/skills/fake-remote-skill\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let skill_dir = workspace.path().join(".agents/skills/fake-remote-skill");
    fs::create_dir_all(&skill_dir)?;
    let skill_file = skill_dir.join("SKILL.md");
    fs::write(&skill_file, "# Fake Remote Skill")?;
    let nested_file = skill_dir.join("references/guides/topic.md");
    fs::create_dir_all(nested_file.parent().ok_or_else(|| anyhow::anyhow!("missing nested skill parent"))?)?;
    fs::write(&nested_file, "# Topic")?;
    record_lang_skill_files(workspace.path(), &[&skill_file, &nested_file])?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    manager.remove(None, Some("Rust++"), true, false, &mut crate::test_support::ScriptedPrompt::default())?;

    assert!(skill_file.exists() == false, "an installed URL skill must be found by the source path's skill name");
    assert!(nested_file.exists() == false);
    assert!(skill_dir.exists() == false, "empty skill root must be removed after its nested files");
    Ok(())
}

#[test]
fn test_remove_lang_removes_empty_url_skill_root() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nlanguages:\n  Rust++:\n    skills:\n      - source: https://example.com/fake/repo/tree/main/skills/fake-remote-skill\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let skill_dir = workspace.path().join(".agents/skills/fake-remote-skill");
    fs::create_dir_all(&skill_dir)?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    manager.remove(None, Some("Rust++"), true, false, &mut crate::test_support::ScriptedPrompt::default())?;

    assert!(skill_dir.exists() == false, "empty skill root must be removed even when it contains no files");
    Ok(())
}

#[test]
fn test_remove_agent_without_tracker_keeps_untracked_files() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nagents:\n  bogus:\n    instructions:\n      - source: instructions.md\n        target: $workspace/.bogus/instructions.md\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let agent_file = workspace.path().join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, "test")?;

    // Place a skill directory on disk without any FileTracker entry
    let skill_dir = workspace.path().join(".bogus/skills/my-skill");
    fs::create_dir_all(&skill_dir)?;
    let skill_file = skill_dir.join("SKILL.md");
    fs::write(&skill_file, "# My Skill")?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("bogus"), None, true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    // Regression (SPEC-11): without a tracker, remove used to register every file on disk
    // as a slopctl install first and then delete it. Untracked files belong to the user.
    assert!(skill_file.exists() == true, "an untracked skill must survive remove in a workspace without a tracker");
    assert!(agent_file.exists() == true, "an untracked file at a catalog target must survive as well");
    Ok(())
}

/// Records existing files in the workspace tracker as unmodified Rust++ skill files
fn record_lang_skill_files(workspace: &std::path::Path, files: &[&std::path::Path]) -> anyhow::Result<()>
{
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    for file in files
    {
        tracker.record_installation(file, FileTracker::calculate_sha256(file)?, 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());
    }
    tracker.save()
}

/// Writes `content` to `path` and records it in the workspace tracker as an unmodified skill file
fn write_tracked_skill(workspace: &std::path::Path, path: &std::path::Path, content: &str) -> anyhow::Result<()>
{
    fs::create_dir_all(path.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(path, content)?;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.record_installation(path, FileTracker::calculate_sha256(path)?, 5, LANG_NONE.into(), "bogus".into(), "skill".into());
    tracker.save()
}

#[test]
fn test_split_user_owned_keeps_untracked_and_modified_files() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let ws = workspace.path();
    let unmodified = ws.join("unmodified.md");
    let modified = ws.join("modified.md");
    let merged = ws.join("merged.md");
    let untracked = ws.join("untracked.md");
    for (path, content) in [(&unmodified, "a"), (&modified, "b"), (&merged, "c"), (&untracked, "d")]
    {
        fs::write(path, content)?;
    }

    let mut tracker = FileTracker::new(ws, crate::test_support::fixed_now)?;
    tracker.record_installation(&unmodified, FileTracker::calculate_sha256(&unmodified)?, 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.record_installation(&modified, "stale-sha".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.record(&merged, FileTracker::calculate_sha256(&merged)?, Some("template-sha".into()), 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "agent".into(),
        origin:   None
    });

    let candidates = vec![unmodified.clone(), modified.clone(), merged.clone(), untracked.clone()];
    let (deletable, kept) = split_user_owned(candidates.clone(), &tracker, false)?;
    assert_eq!(deletable, vec![unmodified.clone()], "only unedited slopctl files are deletable");
    assert_eq!(kept, vec![(modified.clone(), KeepReason::Modified), (merged.clone(), KeepReason::Modified), (untracked.clone(), KeepReason::Untracked)]);

    let (deletable, kept) = split_user_owned(candidates, &tracker, true)?;
    assert_eq!(deletable, vec![unmodified, modified, merged], "--force also deletes modified and merged slopctl files");
    assert_eq!(kept, vec![(untracked, KeepReason::Untracked)], "--force never deletes untracked files");
    Ok(())
}

#[test]
fn test_split_user_owned_keeps_files_outside_workspace() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let home = tempfile::TempDir::new()?;
    let shared_skill = home.path().join(".agents/skills/shared/SKILL.md");
    fs::create_dir_all(shared_skill.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&shared_skill, "# Shared")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&shared_skill, FileTracker::calculate_sha256(&shared_skill)?, 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());
    assert!(tracker.is_outside_workspace(&shared_skill) == true);

    let (deletable, kept) = split_user_owned(vec![shared_skill.clone()], &tracker, true)?;
    assert!(deletable.is_empty() == true, "a file outside the workspace is never deleted, not even with --force");
    assert_eq!(kept, vec![(shared_skill, KeepReason::OutsideWorkspace)]);
    Ok(())
}

#[test]
fn test_remove_lang_and_purge_keep_userprofile_skill() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    let home = tempfile::TempDir::new()?;
    fs::write(data_dir.path().join("templates.yml"), "version: 5\nlanguages:\n  Rust++:\n    files: []\n")?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    // A '$userprofile' skill target is tracked by every workspace that installed it.
    let shared_skill = home.path().join(".agents/skills/shared/SKILL.md");
    fs::create_dir_all(shared_skill.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&shared_skill, "# Shared")?;
    let lang_file = workspace.path().join(".rpp.toml");
    fs::write(&lang_file, "max_width = 167\n")?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&shared_skill, FileTracker::calculate_sha256(&shared_skill)?, 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());
    tracker.record_installation(&lang_file, FileTracker::calculate_sha256(&lang_file)?, 5, "Rust++".into(), AGENT_ALL.into(), "language".into());
    tracker.save()?;
    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());

    // Regression (SPEC-25): removing a language deleted the shared skill for every project.
    manager.remove(None, Some("Rust++"), true, false, &mut crate::test_support::ScriptedPrompt::default())?;
    assert!(lang_file.exists() == false, "the workspace's own language file must be removed");
    assert!(shared_skill.exists() == true, "remove --lang must keep a skill outside the workspace");

    manager.remove_purge(true, false, &mut crate::test_support::ScriptedPrompt::default())?;
    assert!(shared_skill.exists() == true, "purge --force must keep a skill outside the workspace");
    Ok(())
}

#[test]
fn test_remove_all_keeps_untracked_skill_files() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    // Regression (SPEC-39): a skill the user wrote in the cross-client directory was deleted
    let user_skill = workspace.path().join(".agents/skills/my-skill/SKILL.md");
    fs::create_dir_all(user_skill.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&user_skill, "# My Skill")?;
    let installed_skill = workspace.path().join(".agents/skills/installed-skill/SKILL.md");
    write_tracked_skill(workspace.path(), &installed_skill, "# Installed Skill")?;

    let other_file = workspace.path().join("README.md");
    fs::write(&other_file, "# Project")?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    manager.remove(None, None, true, false, &mut crate::test_support::ScriptedPrompt::default())?;

    assert!(user_skill.exists() == true, "remove --all must keep untracked user skills, even with --force");
    assert!(installed_skill.exists() == false, "remove --all must delete slopctl-installed skills");
    assert!(other_file.exists() == true, "files outside slopctl dirs must not be deleted");
    Ok(())
}

#[test]
fn test_remove_agent_keeps_untracked_file_at_catalog_target() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nagents:\n  bogus:\n    instructions:\n      - source: instructions.md\n        target: $workspace/.bogus/instructions.md\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", false, None, None)])?;

    // The workspace has a tracker, so the user's own instructions file stays untracked
    let installed_skill = workspace.path().join(".bogus/skills/installed-skill/SKILL.md");
    write_tracked_skill(workspace.path(), &installed_skill, "# Installed Skill")?;
    let user_instructions = workspace.path().join(".bogus/instructions.md");
    fs::write(&user_instructions, "my own notes")?;
    let user_skill = workspace.path().join(".bogus/skills/my-skill/SKILL.md");
    fs::create_dir_all(user_skill.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&user_skill, "# My Skill")?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    manager.remove(Some("bogus"), None, true, false, &mut crate::test_support::ScriptedPrompt::default())?;

    assert!(installed_skill.exists() == false, "the agent's installed skill must be removed");
    assert!(user_instructions.exists() == true, "an untracked file at a catalog target belongs to the user");
    assert!(user_skill.exists() == true, "an untracked skill in the agent's skill dir belongs to the user");
    Ok(())
}

#[test]
fn test_remove_purge_dry_run_no_files() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove_purge(false, true, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    Ok(())
}

#[test]
fn test_remove_purge_deduplicates_bom_and_tracker_paths() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let yaml = "version: 5\nagents:\n  bogus:\n    instructions:\n      - source: instructions.md\n        target: $workspace/.bogus/instructions.md\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let agent_file = workspace.path().join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, "test")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agent_file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove_purge(true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(agent_file.exists() == false);
    Ok(())
}

#[test]
fn test_remove_purge_keeps_untracked_skill_files() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let user_skill = workspace.path().join(".agents/skills/my-skill/SKILL.md");
    fs::create_dir_all(user_skill.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&user_skill, "# My Skill")?;
    let installed_skill = workspace.path().join(".agents/skills/installed-skill/SKILL.md");
    write_tracked_skill(workspace.path(), &installed_skill, "# Installed Skill")?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    manager.remove_purge(true, false, &mut crate::test_support::ScriptedPrompt::default())?;

    assert!(user_skill.exists() == true, "purge --force must keep untracked user skills");
    assert!(installed_skill.exists() == false, "purge must delete slopctl-installed skills");
    Ok(())
}

#[test]
fn test_remove_purge_skips_userprofile_skill_dir_scan() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    // Track an agent file; purge should delete it without scanning userprofile skills.
    let agent_file = workspace.path().join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, "Read AGENTS.md")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agent_file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove_purge(true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(agent_file.exists() == false);
    Ok(())
}

#[test]
fn test_remove_purge_preserves_customized_agents_md_when_tracked() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let agents_md = workspace.path().join("AGENTS.md");
    fs::write(&agents_md, "# My customized instructions\n")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agents_md, "sha1".into(), 5, LANG_NONE.into(), "all".into(), "main".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());

    let PurgeTargets { files, agents_md_skipped: skipped, .. } = purge_targets(&manager, false)?;
    assert!(skipped == true, "customized AGENTS.md should be flagged as skipped");
    let agents_md_canonical = fs::canonicalize(&agents_md)?;
    let queued = files.iter().any(|f| fs::canonicalize(f).map(|c| c == agents_md_canonical).unwrap_or(false));
    assert!(queued == false, "customized AGENTS.md must not appear in files_to_purge");

    let PurgeTargets { files, agents_md_skipped: skipped, .. } = purge_targets(&manager, true)?;
    assert!(skipped == false);
    let queued = files.iter().any(|f| fs::canonicalize(f).map(|c| c == agents_md_canonical).unwrap_or(false));
    assert!(queued == true, "with --force AGENTS.md must be queued for deletion");

    Ok(())
}

#[test]
fn test_purge_skips_modified_changelog_marker_file() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    // Tracked with a stale SHA so the file reads as Modified; the marker
    // means the local changes are user-owned log entries.
    let updates = workspace.path().join("UPDATES.md");
    fs::write(&updates, format!("# Log\n\n{}\n\n### 2026-01-01 (v1.0.0, entry)\n\n- user entry\n", template_engine::markers::CHANGELOG_MARKER))?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&updates, "stale-sha".into(), 5, LANG_NONE.into(), "all".into(), "integration".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());

    let targets = purge_targets(&manager, false)?;
    assert!(targets.changelog_skipped.iter().any(|f| f.ends_with("UPDATES.md")) == true, "modified changelog file must be reported as skipped");
    assert!(targets.files.iter().any(|f| f.ends_with("UPDATES.md")) == false, "skipped changelog file must not be queued for deletion");

    Ok(())
}

#[test]
fn test_purge_force_queues_modified_changelog_marker_file() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let updates = workspace.path().join("UPDATES.md");
    fs::write(&updates, format!("# Log\n\n{}\n\n### 2026-01-01 (v1.0.0, entry)\n\n- user entry\n", template_engine::markers::CHANGELOG_MARKER))?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&updates, "stale-sha".into(), 5, LANG_NONE.into(), "all".into(), "integration".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());

    let targets = purge_targets(&manager, true)?;
    assert!(targets.changelog_skipped.is_empty() == true, "with --force no changelog file is skipped");
    assert!(targets.files.iter().any(|f| f.ends_with("UPDATES.md")) == true, "with --force the changelog file must be queued for deletion");

    Ok(())
}

#[test]
fn test_remove_cross_client_agent_keeps_cross_client_skills_only_while_another_reader_is_installed() -> anyhow::Result<()>
{
    // fake and foobar both read .agents/skills; foobar's marker exists in both runs.
    let run = |foobar_installed: bool| -> anyhow::Result<bool> {
        let data_dir = tempfile::TempDir::new()?;
        let workspace = tempfile::TempDir::new()?;
        write_synthetic_agent_defaults(data_dir.path(), &[("fake", true, None, None), ("foobar", true, None, Some("$workspace/.agents/skills"))])?;
        fs::create_dir_all(workspace.path().join(".foobar"))?;
        let skill_file = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
        fs::create_dir_all(skill_file.with_file_name(""))?;
        fs::write(&skill_file, "# Git Workflow")?;

        let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
        tracker.record_installation(&skill_file, FileTracker::calculate_sha256(&skill_file)?, 5, LANG_NONE.into(), AGENT_ALL.into(), "skill".into());
        tracker.record_installation(&workspace.path().join(".fake/instructions.md"), "sha".into(), 5, LANG_NONE.into(), "fake".into(), "agent".into());
        if foobar_installed == true
        {
            tracker.record_installation(&workspace.path().join("FOOBAR.md"), "sha".into(), 5, LANG_NONE.into(), "foobar".into(), "agent".into());
        }
        tracker.save()?;

        let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
        manager.remove(Some("fake"), None, true, false, &mut crate::test_support::ScriptedPrompt::default())?;
        Ok(skill_file.exists())
    };

    assert!(run(true)? == true, "the cross-client skill stays while another installed agent reads it");
    assert!(run(false)? == false, "a marker directory alone does not keep it (SPEC-19)");
    Ok(())
}

#[test]
fn test_remove_cross_client_agent_cleans_cross_client_skills_when_last_agent() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    write_synthetic_agent_defaults(data_dir.path(), &[("fake", true, None, None), ("foobar", true, None, Some("$workspace/.agents/skills"))])?;
    fs::create_dir_all(workspace.path().join(".fake"))?;

    // Agent/top-level skill (lang: none → must be deleted when last agent removed)
    let skill_dir = workspace.path().join(".agents/skills/git-workflow");
    fs::create_dir_all(&skill_dir)?;
    let skill_file = skill_dir.join("SKILL.md");
    fs::write(&skill_file, "# Git Workflow")?;

    // Language skill (lang: CppScript → must survive even when last agent is removed)
    let lang_skill_dir = workspace.path().join(".agents/skills/cpp-conventions");
    fs::create_dir_all(&lang_skill_dir)?;
    let lang_skill_file = lang_skill_dir.join("SKILL.md");
    fs::write(&lang_skill_file, "# CppScript Conventions")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&skill_file, "sha1".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "skill".into());
    tracker.record_installation(&lang_skill_file, "sha2".into(), 5, "CppScript".into(), AGENT_ALL.into(), "skill".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("fake"), None, true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    // Agent/top-level skill must be deleted — it has no language owner
    assert!(skill_file.exists() == false, "agent-owned skill must be deleted when last cross-client agent is removed");
    // Language skill must survive — it belongs to CppScript, not to the agent
    assert!(lang_skill_file.exists() == true, "language skill must not be deleted when removing an agent");
    Ok(())
}

#[test]
fn test_remove_agent_cleans_up_empty_marker_dir() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", false, None, None)])?;

    let agent_file = workspace.path().join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, "test")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agent_file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("bogus"), None, true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(agent_file.exists() == false);
    assert!(workspace.path().join(".bogus").exists() == false, ".bogus/ should be removed when empty");
    Ok(())
}

#[test]
fn test_remove_agent_keeps_nonempty_marker_dir() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", false, None, None)])?;

    let agent_file = workspace.path().join(".bogus/instructions.md");
    let user_file = workspace.path().join(".bogus/user-notes.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, "test")?;
    fs::write(&user_file, "my notes")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agent_file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("bogus"), None, true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(agent_file.exists() == false);
    assert!(workspace.path().join(".bogus").exists() == true, ".bogus/ should be kept when non-empty");
    assert!(user_file.exists() == true, "user file in .bogus/ must not be deleted");
    Ok(())
}

// ── Lifecycle fixture ────────────────────────────────────────────────────

/// Builds a workspace that mirrors what `slopctl init --agent bogus --lang CppScript` produces.
///
/// Returns `(data_dir, workspace, agent_file, lang_file, agent_skill_file, lang_skill_file, agents_md)`.
/// All returned TempDir values must be kept alive for the duration of the test.
fn setup_workspace_with_agent_and_lang()
-> anyhow::Result<(tempfile::TempDir, tempfile::TempDir, std::path::PathBuf, std::path::PathBuf, std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", true, None, None)])?;

    let agents_md = workspace.path().join("AGENTS.md");
    let agent_file = workspace.path().join(".bogus/instructions.md");
    let lang_file = workspace.path().join(".editorconfig");
    let agent_skill_file = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    let lang_skill_file = workspace.path().join(".agents/skills/cpp-conventions/SKILL.md");

    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("no parent"))?)?;
    fs::create_dir_all(agent_skill_file.parent().ok_or_else(|| anyhow::anyhow!("no parent"))?)?;
    fs::create_dir_all(lang_skill_file.parent().ok_or_else(|| anyhow::anyhow!("no parent"))?)?;

    fs::write(&agents_md, "# Agents\n<!-- SLOPCTL-TEMPLATE -->\n")?;
    fs::write(&agent_file, "Read AGENTS.md")?;
    fs::write(&lang_file, "root = true")?;
    fs::write(&agent_skill_file, "# Git Workflow")?;
    fs::write(&lang_skill_file, "# CppScript Conventions")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agents_md, "sha0".into(), 5, "CppScript".into(), AGENT_ALL.into(), "main".into());
    tracker.record_installation(&agent_file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.record_installation(&lang_file, "sha2".into(), 5, "CppScript".into(), AGENT_ALL.into(), "language".into());
    tracker.record_installation(&agent_skill_file, "sha3".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "skill".into());
    tracker.record_installation(&lang_skill_file, "sha4".into(), 5, "CppScript".into(), AGENT_ALL.into(), "skill".into());
    tracker.save()?;

    Ok((data_dir, workspace, agent_file, lang_file, agent_skill_file, lang_skill_file, agents_md))
}

// ── Regression: bug 1 ────────────────────────────────────────────────────

#[test]
fn test_remove_agent_preserves_language_skills_in_cross_client_dir() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    // fake is the only cross-client agent installed
    write_synthetic_agent_defaults(data_dir.path(), &[("fake", true, None, None)])?;
    fs::create_dir_all(workspace.path().join(".fake"))?;

    // Agent-specific top-level skill (lang: none → should be deleted)
    let agent_skill_dir = workspace.path().join(".agents/skills/git-workflow");
    fs::create_dir_all(&agent_skill_dir)?;
    let agent_skill_file = agent_skill_dir.join("SKILL.md");
    fs::write(&agent_skill_file, "# Git Workflow")?;

    // Language skill (lang: CppScript → must survive agent removal)
    let lang_skill_dir = workspace.path().join(".agents/skills/cpp-conventions");
    fs::create_dir_all(&lang_skill_dir)?;
    let lang_skill_file = lang_skill_dir.join("SKILL.md");
    fs::write(&lang_skill_file, "# CppScript Conventions")?;

    // Record both skills in tracker with the correct lang field
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agent_skill_file, "sha1".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "skill".into());
    tracker.record_installation(&lang_skill_file, "sha2".into(), 5, "CppScript".into(), AGENT_ALL.into(), "skill".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("fake"), None, true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    // Agent/top-level skill must be gone — it belongs to no language
    assert!(agent_skill_file.exists() == false, "agent-owned skill must be deleted");
    // Language skill must survive — it belongs to CppScript, not to the agent
    assert!(lang_skill_file.exists() == true, "language skill must not be deleted by remove --agent");
    Ok(())
}

// ── Regression: bug 2 ────────────────────────────────────────────────────

#[test]
fn test_remove_lang_clears_installed_language_from_tracker() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    // AGENTS.md stays on disk but carries lang: "CppScript" in the tracker
    let agents_md = workspace.path().join("AGENTS.md");
    let lang_file = workspace.path().join(".editorconfig");
    fs::write(&agents_md, "# Agents\n<!-- SLOPCTL-TEMPLATE -->\n")?;
    fs::write(&lang_file, "root = true\n")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agents_md, "sha1".into(), 5, "CppScript".into(), AGENT_ALL.into(), "main".into());
    tracker.record_installation(&lang_file, "sha2".into(), 5, "CppScript".into(), AGENT_ALL.into(), "language".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    // remove --lang CppScript: lang_file must be deleted, AGENTS.md must remain
    let result = manager.remove(None, Some("CppScript"), true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(lang_file.exists() == false, "language file must be deleted");
    assert!(agents_md.exists() == true, "AGENTS.md must not be deleted by remove --lang");

    // The critical invariant: status must no longer report CppScript
    let tracker_after = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker_after.get_installed_languages().into_iter().next().is_none() == true, "status must report no language after remove --lang");
    Ok(())
}

// ── Regression: native-agent skill copies inherit lang ───────────────────

#[test]
fn test_remove_lang_removes_native_agent_skill_copies() -> anyhow::Result<()>
{
    // Scenario: init --agent codex --lang swift → init --agent claude → remove --lang swift
    //
    // After `init --agent claude` the language skills are placed into .claude/skills/
    // as well (native-only agent). Placement previously stamped every copy with
    // lang: LANG_NONE, so `remove --lang swift` could not find them. After the fix,
    // native copies carry the original lang and are properly removed.

    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    write_synthetic_agent_defaults(data_dir.path(), &[("fake", false, None, None)])?;

    // Skill in cross-client dir (tracked with lang: CppScript — installed by a cross-client agent)
    let cc_skill_dir = workspace.path().join(".agents/skills/cppscript-conventions");
    fs::create_dir_all(&cc_skill_dir)?;
    let cc_skill_file = cc_skill_dir.join("SKILL.md");
    fs::write(&cc_skill_file, "# CppScript Conventions")?;

    // Same skill placed into the native agent dir (tracked with lang: CppScript after fix)
    let native_skill_dir = workspace.path().join(".fake/skills/cppscript-conventions");
    fs::create_dir_all(&native_skill_dir)?;
    let native_skill_file = native_skill_dir.join("SKILL.md");
    fs::write(&native_skill_file, "# CppScript Conventions")?;

    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&cc_skill_file, "sha1".into(), 5, "CppScript".into(), AGENT_ALL.into(), "skill".into());
    tracker.record_installation(&native_skill_file, "sha2".into(), 5, "CppScript".into(), AGENT_ALL.into(), "skill".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path(), workspace.path());
    let result = manager.remove(None, Some("CppScript"), true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    assert!(cc_skill_file.exists() == false, "cross-client lang skill must be removed");
    assert!(native_skill_file.exists() == false, "the native-agent copy must also be removed");

    let tracker_after = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker_after.get_installed_languages().into_iter().next().is_none() == true, "tracker must report no language after remove --lang");
    Ok(())
}

// ── Regression: language skills in native agent dir must go with agent ──

#[test]
fn test_remove_agent_removes_lang_skills_in_agent_skill_dir() -> anyhow::Result<()>
{
    // Scenario: init --agent claude (native-only) --lang rust
    // Language skills (rust-coding-conventions, rust-build-commands) are installed
    // to .claude/skills/ because Claude can't read .agents/skills/.
    // The tracker records these with lang: [rust], agent: [] (no agent owner).
    // remove --agent claude must still delete them so .claude/ becomes empty
    // and status no longer reports Claude as installed.

    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    // native-only agent (reads_cross_client_skills: false)
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", false, None, None)])?;

    let skill_a_dir = workspace.path().join(".bogus/skills/rpp-conventions");
    let skill_b_dir = workspace.path().join(".bogus/skills/rpp-build");
    fs::create_dir_all(&skill_a_dir)?;
    fs::create_dir_all(&skill_b_dir)?;
    let skill_a = skill_a_dir.join("SKILL.md");
    let skill_b = skill_b_dir.join("SKILL.md");
    fs::write(&skill_a, "# Rust++ Conventions")?;
    fs::write(&skill_b, "# Rust++ Build")?;

    // Tracker records both as lang-owned (no agent owner) — mirrors what init does
    // for native-only agents.
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&skill_a, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());
    tracker.record_installation(&skill_b, "sha2".into(), 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());
    tracker.save()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("bogus"), None, true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);
    // Both language skills physically in the agent dir must be deleted
    assert!(skill_a.exists() == false, "lang skill in agent dir must be deleted on remove --agent");
    assert!(skill_b.exists() == false, "lang skill in agent dir must be deleted on remove --agent");
    // .bogus/ must be empty and gone so status no longer reports the agent
    assert!(workspace.path().join(".bogus").exists() == false, ".bogus/ must be removed when empty after agent removal");

    Ok(())
}

// ── Lifecycle tests ──────────────────────────────────────────────────────

#[test]
fn test_remove_agent_does_not_disturb_lang_artifacts() -> anyhow::Result<()>
{
    let (data_dir, workspace, agent_file, lang_file, agent_skill_file, lang_skill_file, agents_md) = setup_workspace_with_agent_and_lang()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(Some("bogus"), None, true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);

    // Agent artifacts must be gone
    assert!(agent_file.exists() == false, "agent instruction file must be deleted");
    assert!(agent_skill_file.exists() == false, "agent/top-level skill must be deleted");

    // Language artifacts must survive
    assert!(lang_file.exists() == true, "language file must not be deleted by remove --agent");
    assert!(lang_skill_file.exists() == true, "language skill must not be deleted by remove --agent");
    assert!(agents_md.exists() == true, "AGENTS.md must not be deleted by remove --agent");

    // Tracker must still report CppScript as installed
    let tracker_after = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert_eq!(tracker_after.get_installed_languages().into_iter().next(), Some("CppScript".to_string()), "tracker must still report language after agent removal");
    Ok(())
}

#[test]
fn test_remove_lang_then_status_reports_no_lang() -> anyhow::Result<()>
{
    let (data_dir, workspace, agent_file, lang_file, _agent_skill_file, lang_skill_file, agents_md) = setup_workspace_with_agent_and_lang()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.remove(None, Some("CppScript"), true, false, &mut crate::test_support::ScriptedPrompt::default());

    assert!(result.is_ok() == true);

    // Language artifacts must be gone
    assert!(lang_file.exists() == false, "language file must be deleted");
    assert!(lang_skill_file.exists() == false, "language skill must be deleted");

    // Agent and shared artifacts must survive
    assert!(agent_file.exists() == true, "agent file must not be deleted by remove --lang");
    assert!(agents_md.exists() == true, "AGENTS.md must not be deleted by remove --lang");

    // Tracker must no longer report any language
    let tracker_after = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker_after.get_installed_languages().into_iter().next().is_none() == true, "status must report no language after remove --lang");
    Ok(())
}

/// Workspace with one unmodified file tracked for agent `bogus` and origin `fake-layer`
fn workspace_with_tracked_agent_file() -> anyhow::Result<(tempfile::TempDir, tempfile::TempDir, PathBuf)>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", false, None, None)])?;

    let agent_file = workspace.path().join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, "instructions")?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    let provenance = crate::file_tracker::Provenance { origin: Some("fake-layer".to_string()), ..crate::file_tracker::Provenance::new(LANG_NONE, "bogus", "agent") };
    tracker.record(&agent_file, FileTracker::calculate_sha256(&agent_file)?, None, 5, &provenance);
    tracker.save()?;
    Ok((data_dir, workspace, agent_file))
}

#[test]
fn test_remove_asks_before_deleting_and_honours_the_answer() -> anyhow::Result<()>
{
    let (data_dir, workspace, agent_file) = workspace_with_tracked_agent_file()?;
    let mut manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let captured = crate::test_support::capture(&mut manager);

    let mut declined = ScriptedPrompt::answering(&[false]);
    manager.remove(Some("bogus"), None, false, false, &mut declined)?;
    assert!(captured.out.take().ends_with("✗ Operation cancelled\n") == true, "declining is reported the same way in every removal mode");
    assert!(agent_file.exists() == true, "answering no must keep the file");
    assert_eq!(declined.questions.len(), 1);
    assert!(declined.questions[0].contains("Proceed with removal") == true);

    let mut accepted = ScriptedPrompt::answering(&[true]);
    manager.remove(Some("bogus"), None, false, false, &mut accepted)?;
    assert!(agent_file.exists() == false, "answering yes must delete the file");
    assert_eq!(accepted.questions.len(), 1);
    Ok(())
}

#[test]
fn test_remove_source_asks_before_deleting_and_honours_the_answer() -> anyhow::Result<()>
{
    let (data_dir, workspace, agent_file) = workspace_with_tracked_agent_file()?;
    let mut manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let captured = crate::test_support::capture(&mut manager);

    let mut declined = ScriptedPrompt::answering(&[false]);
    manager.remove_source("fake-layer", false, false, &mut declined)?;
    assert!(captured.out.take().ends_with("✗ Operation cancelled\n") == true, "declining is reported the same way in every removal mode");
    assert!(agent_file.exists() == true, "answering no must keep the file");
    assert_eq!(declined.questions.len(), 1);

    let mut accepted = ScriptedPrompt::answering(&[true]);
    manager.remove_source("fake-layer", false, false, &mut accepted)?;
    assert!(agent_file.exists() == false, "answering yes must delete the file");
    Ok(())
}

#[test]
fn test_remove_purge_asks_before_deleting_and_honours_the_answer() -> anyhow::Result<()>
{
    let (data_dir, workspace, agent_file) = workspace_with_tracked_agent_file()?;
    let mut manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let captured = crate::test_support::capture(&mut manager);

    let mut declined = ScriptedPrompt::answering(&[false]);
    manager.remove_purge(false, false, &mut declined)?;
    assert!(captured.out.take().ends_with("✗ Operation cancelled\n") == true, "declining is reported the same way in every removal mode");
    assert!(agent_file.exists() == true, "answering no must keep the file");
    assert!(declined.questions[0].contains("purge") == true);

    let mut accepted = ScriptedPrompt::answering(&[true]);
    manager.remove_purge(false, false, &mut accepted)?;
    assert!(agent_file.exists() == false, "answering yes must delete the file");
    Ok(())
}

/// Purge targets of the manager's workspace, loaded the way `remove_purge` loads them
fn purge_targets(manager: &TemplateManager, force: bool) -> anyhow::Result<PurgeTargets>
{
    let catalogs = crate::agent_overlay::load_effective_catalogs_lenient(&manager.config_dir, manager.global_dir.as_deref(), &manager.workspace)?;
    manager.collect_purge_targets(&catalogs, &FileTracker::new(&manager.workspace, crate::test_support::fixed_now)?, force)
}

#[test]
fn test_keep_reason_covers_every_status_and_force()
{
    let table = [
        (FileStatus::NotTracked, false, Some(KeepReason::Untracked)),
        (FileStatus::NotTracked, true, Some(KeepReason::Untracked)),
        (FileStatus::Unmodified, false, None),
        (FileStatus::Unmodified, true, None),
        (FileStatus::Modified, false, Some(KeepReason::Modified)),
        (FileStatus::Modified, true, None),
        (FileStatus::Merged, false, Some(KeepReason::Modified)),
        (FileStatus::Merged, true, None),
        (FileStatus::Deleted, false, None),
        (FileStatus::Deleted, true, None)
    ];
    for (status, force, expected) in table
    {
        assert_eq!(keep_reason(status, force), expected, "{:?} with force {}", status, force);
    }
}

// ── SPEC-38: owners are released in every mode ───────────────────────────

/// A workspace whose AGENTS.md is owned by `CppScript`, `bogus` and `fake`, plus a tracked
/// `.bogus/instructions.md` that exists only when `with_agent_file` is set
///
/// Returns `(data_dir, workspace, agents_md)`.
fn workspace_with_owned_agents_md(agents_md_content: &str, with_agent_file: bool) -> anyhow::Result<(tempfile::TempDir, tempfile::TempDir, PathBuf)>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", false, None, None), ("fake", false, None, None)])?;

    let agents_md = workspace.path().join("AGENTS.md");
    fs::write(&agents_md, agents_md_content)?;
    let agent_file = workspace.path().join(".bogus/instructions.md");
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    for agent in ["bogus", "fake"]
    {
        tracker.record_installation(&agents_md, FileTracker::calculate_sha256(&agents_md)?, 5, "CppScript".into(), agent.into(), "main".into());
    }
    if with_agent_file == true
    {
        fs::create_dir_all(workspace.path().join(".bogus"))?;
        fs::write(&agent_file, "instructions")?;
    }
    tracker.record_installation(&agent_file, FileTracker::calculate_sha256_bytes(b"instructions"), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.record_installation(&workspace.path().join(".editorconfig"), "sha".into(), 5, "CppScript".into(), AGENT_ALL.into(), "language".into());
    tracker.save()?;
    Ok((data_dir, workspace, agents_md))
}

fn tracker_of(workspace: &std::path::Path) -> anyhow::Result<FileTracker>
{
    FileTracker::new(workspace, crate::test_support::fixed_now)
}

#[test]
fn test_remove_all_releases_every_agent_owner() -> anyhow::Result<()>
{
    let (data_dir, workspace, agents_md) = workspace_with_owned_agents_md("# Agents\n<!-- SLOPCTL-TEMPLATE -->\n", true)?;
    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());

    manager.remove(None, None, true, false, &mut ScriptedPrompt::default())?;

    let tracker = tracker_of(workspace.path())?;
    assert!(tracker.get_installed_agents().is_empty() == true, "AGENTS.md must not keep agent owners after --all");
    assert_eq!(tracker.get_installed_languages(), vec!["CppScript".to_string()], "--all keeps languages installed");
    assert!(agents_md.exists() == true, "--all keeps AGENTS.md");
    Ok(())
}

#[test]
fn test_remove_releases_owners_when_the_files_are_already_gone() -> anyhow::Result<()>
{
    let (data_dir, workspace, _agents_md) = workspace_with_owned_agents_md("# Agents\n", false)?;
    let mut manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let captured = crate::test_support::capture(&mut manager);

    manager.remove(Some("bogus"), Some("CppScript"), true, true, &mut ScriptedPrompt::default())?;
    assert_eq!(tracker_of(workspace.path())?.get_installed_agents(), vec!["bogus".to_string(), "fake".to_string()], "a dry run releases nothing");
    assert!(captured.out.take().contains("Released") == false);

    manager.remove(Some("bogus"), Some("CppScript"), true, false, &mut ScriptedPrompt::default())?;
    let out = captured.out.take();
    assert!(out.contains("No files found for") == true, "got: {}", out);
    assert!(out.contains("Released the tracker ownership of") == true, "got: {}", out);
    let tracker = tracker_of(workspace.path())?;
    assert_eq!(tracker.get_installed_agents(), vec!["fake".to_string()], "the hand-deleted agent is no longer installed");
    assert!(tracker.get_installed_languages().is_empty() == true, "the hand-deleted language is no longer installed");

    manager.remove(Some("bogus"), None, true, false, &mut ScriptedPrompt::default())?;
    assert!(captured.out.take().contains("Released") == false, "nothing left to release");

    let empty = tempfile::TempDir::new()?;
    crate::test_support::manager_in(data_dir.path().to_path_buf(), empty.path()).remove(Some("bogus"), None, true, false, &mut ScriptedPrompt::default())?;
    assert!(empty.path().join(crate::file_tracker::SLOPCTL_DIR).exists() == false, "no tracker is written when nothing was installed");
    Ok(())
}

#[test]
fn test_remove_purge_resets_the_tracker_to_the_kept_files() -> anyhow::Result<()>
{
    let (data_dir, workspace, agents_md) = workspace_with_owned_agents_md("# My own instructions\n", true)?;
    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());

    manager.remove_purge(false, false, &mut ScriptedPrompt::answering(&[true]))?;

    assert!(agents_md.exists() == true, "a customized AGENTS.md is kept without --force");
    let tracker = tracker_of(workspace.path())?;
    let entries: Vec<PathBuf> = tracker.get_entries().into_iter().map(|(path, _)| path).collect();
    assert_eq!(entries, vec![PathBuf::from("AGENTS.md")], "entries of deleted and missing files are dropped");
    assert!(tracker.get_installed_agents().is_empty() == true && tracker.get_installed_languages().is_empty() == true, "nothing counts as installed");
    Ok(())
}

#[test]
fn test_remove_purge_drops_entries_when_every_file_is_already_gone() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    write_synthetic_agent_defaults(data_dir.path(), &[("bogus", false, None, None)])?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&workspace.path().join(".bogus/instructions.md"), "sha".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;
    let mut manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let captured = crate::test_support::capture(&mut manager);

    manager.remove_purge(true, true, &mut ScriptedPrompt::default())?;
    assert_eq!(tracker_of(workspace.path())?.get_installed_agents(), vec!["bogus".to_string()], "a dry run changes nothing");

    manager.remove_purge(true, false, &mut ScriptedPrompt::default())?;
    let out = captured.out.take();
    assert!(out.contains("No slopctl files found to purge") == true && out.contains("Dropped the tracker entries") == true, "got: {}", out);
    assert!(tracker_of(workspace.path())?.get_entries().is_empty() == true);

    manager.remove_purge(true, false, &mut ScriptedPrompt::default())?;
    assert!(captured.out.take().contains("Dropped") == false, "nothing left to drop");

    let empty = tempfile::TempDir::new()?;
    crate::test_support::manager_in(data_dir.path().to_path_buf(), empty.path()).remove_purge(true, false, &mut ScriptedPrompt::default())?;
    assert!(empty.path().join(crate::file_tracker::SLOPCTL_DIR).exists() == false, "no tracker is written for an untracked workspace");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_remove_reports_a_tracker_it_cannot_save_after_releasing_owners() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let (data_dir, workspace, _agents_md) = workspace_with_owned_agents_md("# Agents\n", false)?;
    let purge_workspace = tempfile::TempDir::new()?;
    let mut tracker = FileTracker::new(purge_workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&purge_workspace.path().join("gone.md"), "sha".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());
    tracker.save()?;
    let tracker_files = [workspace.path(), purge_workspace.path()].map(|dir| dir.join(crate::file_tracker::SLOPCTL_DIR).join("tracker.yml"));

    for file in &tracker_files
    {
        fs::set_permissions(file, fs::Permissions::from_mode(0o444))?;
    }
    let remove =
        crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path()).remove(Some("bogus"), None, true, false, &mut ScriptedPrompt::default());
    let purge = crate::test_support::manager_in(data_dir.path().to_path_buf(), purge_workspace.path()).remove_purge(true, false, &mut ScriptedPrompt::default());
    for file in &tracker_files
    {
        fs::set_permissions(file, fs::Permissions::from_mode(0o644))?;
    }

    assert!(remove.is_err() == true, "releasing owners of hand-deleted files saves the tracker");
    assert!(purge.is_err() == true, "dropping entries of hand-deleted files saves the tracker");
    Ok(())
}
