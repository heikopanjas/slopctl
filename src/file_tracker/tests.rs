use tempfile::TempDir;

use super::*;
use crate::test_support::RecordInstallation;

#[test]
fn test_calculate_sha256() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let test_file = temp_dir.path().join("test.txt");
    fs::write(&test_file, b"Hello, World!")?;

    let sha = FileTracker::calculate_sha256(&test_file)?;
    assert_eq!(sha, "dffd6021bb2bd5b0af676290809ec3a53191dd81c7f70a4b28688a362182986f");
    assert_eq!(FileTracker::calculate_sha256_bytes(b"Hello, World!"), sha);

    Ok(())
}

#[test]
fn test_record_installation_with_template_reports_merged() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let merged_file = workspace.join("merged.md");
    fs::write(&merged_file, b"template plus user lines")?;
    let installed_sha = FileTracker::calculate_sha256(&merged_file)?;
    let template_sha = FileTracker::calculate_sha256_bytes(b"template");

    tracker.record(&merged_file, installed_sha.clone(), Some(template_sha.clone()), 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "language".into(),
        origin:   None
    });
    assert_eq!(tracker.check_modification(&merged_file)?, FileStatus::Merged);
    assert_eq!(tracker.get_metadata(&merged_file).map(|metadata| metadata.template_sha().to_string()), Some(template_sha));

    fs::write(&merged_file, b"edited after the merge")?;
    assert_eq!(tracker.check_modification(&merged_file)?, FileStatus::Modified, "an edit after a merge is a modification");

    // A plain copy over a merged file clears the template SHA again.
    tracker.record(&merged_file, installed_sha.clone(), None, 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "language".into(),
        origin:   None
    });
    let metadata = tracker.get_metadata(&merged_file).expect("entry must exist");
    assert!(metadata.template_sha.is_none() == true);
    assert_eq!(metadata.template_sha(), installed_sha);

    Ok(())
}

#[test]
fn test_load_drops_registration_leftovers() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    // Older versions registered files from disk with version 0, no owners and no origin.
    tracker.record_installation(&workspace.join("registered.md"), "sha1".into(), 0, LANG_NONE.into(), AGENT_ALL.into(), "command".into());
    tracker.record_installation(&workspace.join("UPDATES.md"), "sha2".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "integration".into());
    tracker.record_installation(&workspace.join("lang.toml"), "sha3".into(), 0, "Rust++".into(), AGENT_ALL.into(), "language".into());
    tracker.save()?;

    let reloaded = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    assert!(reloaded.get_metadata(&workspace.join("registered.md")).is_none() == true, "a registration leftover must be dropped");
    assert!(reloaded.get_metadata(&workspace.join("UPDATES.md")).is_some() == true, "an installed file without owners must be kept");
    assert!(reloaded.get_metadata(&workspace.join("lang.toml")).is_some() == true, "an owned entry must be kept");

    Ok(())
}

#[test]
fn test_plain_copy_omits_template_sha_in_tracker_file() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    tracker.record(&workspace.join("plain.md"), "sha1".into(), Some("sha1".into()), 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "language".into(),
        origin:   None
    });
    tracker.record(&workspace.join("merged.md"), "sha2".into(), Some("sha3".into()), 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "language".into(),
        origin:   None
    });
    tracker.save()?;

    let saved = fs::read_to_string(workspace.join(SLOPCTL_DIR).join(TRACKER_FILE))?;
    assert_eq!(saved.matches("template_sha").count(), 1, "only the merged entry stores a template SHA:\n{}", saved);

    let reloaded = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    assert_eq!(reloaded.get_metadata(&workspace.join("merged.md")).map(|metadata| metadata.template_sha().to_string()), Some("sha3".to_string()));

    Ok(())
}

#[test]
fn test_file_tracking() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let test_file = workspace.join("test.txt");
    fs::write(&test_file, b"Original content")?;

    let original_sha = FileTracker::calculate_sha256(&test_file)?;

    tracker.record_installation(&test_file, original_sha.clone(), 1, "Rust++".into(), AGENT_ALL.into(), "language".into());

    let status = tracker.check_modification(&test_file)?;
    assert_eq!(status, FileStatus::Unmodified);

    fs::write(&test_file, b"Modified content")?;
    let status = tracker.check_modification(&test_file)?;
    assert_eq!(status, FileStatus::Modified);

    fs::remove_file(&test_file)?;
    let status = tracker.check_modification(&test_file)?;
    assert_eq!(status, FileStatus::Deleted);

    Ok(())
}

#[test]
fn test_get_installed_language() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let project_file = workspace.join("AGENTS.md");
    fs::write(&project_file, b"test")?;

    tracker.record_installation(&project_file, "sha123".into(), 1, "Rust++".into(), AGENT_ALL.into(), "main".into());
    let lang = tracker.get_installed_languages().into_iter().next();
    assert_eq!(lang, Some("Rust++".to_string()));

    Ok(())
}

#[test]
fn test_record_installation_merges_unique_owners_and_ref_count() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let shared_file = workspace.join(".gitignore");
    fs::write(&shared_file, b"target/\n")?;

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.record_installation(&shared_file, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "language".into());
    tracker.record_installation(&shared_file, "sha1".into(), 5, "CppScript".into(), AGENT_ALL.into(), "language".into());
    tracker.record_installation(&shared_file, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "language".into());

    let metadata = tracker.get_metadata(&shared_file).ok_or_else(|| anyhow::anyhow!("missing metadata"))?;
    assert_eq!(metadata.lang, vec!["CppScript".to_string(), "Rust++".to_string()]);
    assert!(metadata.agent.is_empty() == true);
    assert_eq!(metadata.ref_count, 2);
    Ok(())
}

#[test]
fn test_clear_owner_decrements_ref_count_and_keeps_other_owner() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let shared_file = workspace.join(".agents/skills/git-workflow/SKILL.md");
    fs::create_dir_all(shared_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&shared_file, b"# skill\n")?;

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.record_installation(&shared_file, "sha1".into(), 5, "Rust++".into(), "fake".into(), "skill".into());

    let metadata = tracker.get_metadata(&shared_file).ok_or_else(|| anyhow::anyhow!("missing metadata"))?;
    assert_eq!(metadata.remaining_owners(&[(Owner::Agent, "fake".to_string())]), vec!["Rust++".to_string()]);
    assert_eq!(metadata.remaining_owners(&[(Owner::Lang, "Rust++".to_string()), (Owner::Agent, "fake".to_string())]), Vec::<String>::new());

    assert!(tracker.clear_owner(Owner::Agent, "fake") == true);
    let metadata = tracker.get_metadata(&shared_file).ok_or_else(|| anyhow::anyhow!("missing metadata"))?;
    assert_eq!(metadata.lang, vec!["Rust++".to_string()]);
    assert!(metadata.agent.is_empty() == true);
    assert_eq!(metadata.ref_count, 1);
    assert!(metadata.is_unreferenced() == false);

    assert!(tracker.clear_owner(Owner::Lang, "Rust++") == true);
    let metadata = tracker.get_metadata(&shared_file).ok_or_else(|| anyhow::anyhow!("missing metadata"))?;
    assert!(metadata.lang.is_empty() == true);
    assert!(metadata.agent.is_empty() == true);
    assert_eq!(metadata.ref_count, 0);
    assert!(metadata.is_unreferenced() == true);
    Ok(())
}

#[test]
fn test_scalar_tracker_yaml_loads_empty() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let slopctl_dir = workspace.join(SLOPCTL_DIR);
    fs::create_dir_all(&slopctl_dir)?;
    fs::write(
        slopctl_dir.join(TRACKER_FILE),
        "AGENTS.md:\n  original_sha: sha1\n  template_version: 5\n  installed_date: 2026-01-01T00:00:00+00:00\n  lang: Rust++\n  agent: all\n  category: main\n"
    )?;

    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    assert!(tracker.get_entries().is_empty() == true);
    Ok(())
}

#[test]
fn test_unparseable_tracker_backed_up_on_save() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let slopctl_dir = workspace.join(SLOPCTL_DIR);
    fs::create_dir_all(&slopctl_dir)?;
    let corrupt = "AGENTS.md: [not, a, mapping\n";
    fs::write(slopctl_dir.join(TRACKER_FILE), corrupt)?;

    let (ui, captured) = crate::test_support::capturing_ui();
    let tracker = FileTracker::open(workspace, &ui, crate::test_support::fixed_now)?;
    assert_eq!(fs::read_to_string(slopctl_dir.join(TRACKER_FILE))?, corrupt, "loading must not touch the file");
    assert_eq!(tracker.warnings.len(), 1);
    assert!(tracker.warnings[0].starts_with("Ignoring unreadable tracker ") == true && tracker.warnings[0].ends_with("tracker.yml.bak on the next write") == true);
    assert_eq!(captured.err.text(), format!("! {}\n", tracker.warnings[0]), "open shows the load warning");

    tracker.save()?;
    tracker.save()?;

    assert_eq!(fs::read_to_string(slopctl_dir.join("tracker.yml.bak"))?, corrupt);
    assert!(FileTracker::new(workspace, crate::test_support::fixed_now)?.get_entries().is_empty() == true);
    assert_ne!(fs::read_to_string(slopctl_dir.join(TRACKER_FILE))?, corrupt);
    assert!(captured.out.raw().is_empty() == true, "saving no longer announces the backup; the load warning named it");
    Ok(())
}

#[test]
fn test_save_and_load() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();

    {
        let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
        let test_file = workspace.join("test.txt");
        fs::write(&test_file, b"Test")?;
        let sha = FileTracker::calculate_sha256(&test_file)?;
        tracker.record_installation(&test_file, sha, 1, LANG_NONE.into(), AGENT_ALL.into(), "test".into());
        tracker.save()?;
    }

    {
        let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
        assert_eq!(tracker.metadata.len(), 1);
        let metadata = tracker.get_metadata(&workspace.join("test.txt")).ok_or_else(|| anyhow::anyhow!("missing metadata"))?;
        assert!(metadata.lang.is_empty() == true);
        assert!(metadata.agent.is_empty() == true);
        assert_eq!(metadata.ref_count, 0);
        assert_eq!(metadata.installed_date, crate::test_support::FIXED_NOW, "the install date comes from the injected clock");
    }

    Ok(())
}

#[test]
fn test_get_entries_returns_all_categories() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    fs::create_dir_all(workspace.join(".bogus/skills/my-skill"))?;

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let agent_file = workspace.join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, b"agent")?;
    tracker.record_installation(&agent_file, "sha1".into(), 3, LANG_NONE.into(), "bogus".into(), "agent".into());

    let skill_file = workspace.join(".bogus/skills/my-skill/SKILL.md");
    fs::write(&skill_file, b"skill")?;
    tracker.record_installation(&skill_file, "sha2".into(), 3, LANG_NONE.into(), "bogus".into(), "skill".into());

    let lang_file = workspace.join("AGENTS.md");
    fs::write(&lang_file, b"main")?;
    tracker.record_installation(&lang_file, "sha3".into(), 3, "Rust++".into(), AGENT_ALL.into(), "main".into());

    let entries = tracker.get_entries();
    assert_eq!(entries.len(), 3);

    Ok(())
}

#[test]
fn test_get_entries_by_category_filters_correctly() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    fs::create_dir_all(workspace.join(".bogus/skills/foo"))?;

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let agent_file = workspace.join(".bogus/instructions.md");
    fs::create_dir_all(agent_file.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agent_file, b"agent")?;
    tracker.record_installation(&agent_file, "sha1".into(), 3, LANG_NONE.into(), "bogus".into(), "agent".into());

    let skill_file = workspace.join(".bogus/skills/foo/SKILL.md");
    fs::write(&skill_file, b"skill")?;
    tracker.record_installation(&skill_file, "sha2".into(), 3, LANG_NONE.into(), "bogus".into(), "skill".into());

    let lang_file = workspace.join("AGENTS.md");
    fs::write(&lang_file, b"main")?;
    tracker.record_installation(&lang_file, "sha3".into(), 3, "Rust++".into(), AGENT_ALL.into(), "language".into());

    let skills = tracker.get_entries_by_category("skill");
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].1.category, "skill");

    let agents = tracker.get_entries_by_category("agent");
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].1.category, "agent");

    let none = tracker.get_entries_by_category("nonexistent");
    assert_eq!(none.len(), 0);

    Ok(())
}

#[test]
fn test_clear_agent_owner_releases_across_categories() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let agent_file = workspace.join("a.md");
    fs::write(&agent_file, b"a")?;
    tracker.record_installation(&agent_file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());

    let skill_file = workspace.join("s.md");
    fs::write(&skill_file, b"s")?;
    tracker.record_installation(&skill_file, "sha2".into(), 5, LANG_NONE.into(), "bogus".into(), "skill".into());
    tracker.record_installation(&skill_file, "sha2".into(), 5, LANG_NONE.into(), "fake".into(), "skill".into());

    tracker.clear_owner(Owner::Agent, "bogus");

    assert!(tracker.get_installed_agents().iter().any(|agent| agent == "bogus") == false, "owner must be released in every category");
    let meta = tracker.get_metadata(&skill_file).expect("entry must remain");
    assert!(meta.has_owner(crate::file_tracker::Owner::Agent, "fake") == true, "other owners must be preserved");
    assert_eq!(meta.ref_count, 1);

    Ok(())
}

#[test]
fn test_clear_lang_owner_releases_across_categories() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let lang_file = workspace.join("l.md");
    fs::write(&lang_file, b"l")?;
    tracker.record_installation(&lang_file, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "language".into());

    let skill_file = workspace.join("s.md");
    fs::write(&skill_file, b"s")?;
    tracker.record_installation(&skill_file, "sha2".into(), 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());

    tracker.clear_owner(Owner::Lang, "Rust++");

    assert!(tracker.get_installed_languages().is_empty() == true, "language owner must be released in every category");

    Ok(())
}

#[test]
fn test_get_installed_agents_returns_unique_sorted_owners() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let file_a = workspace.join("a.md");
    fs::write(&file_a, b"a")?;
    tracker.record_installation(&file_a, "sha1".into(), 5, LANG_NONE.into(), "fake".into(), "agent".into());

    let file_b = workspace.join("b.md");
    fs::write(&file_b, b"b")?;
    tracker.record_installation(&file_b, "sha2".into(), 5, LANG_NONE.into(), "bogus".into(), "agent".into());

    let file_c = workspace.join("c.md");
    fs::write(&file_c, b"c")?;
    tracker.record_installation(&file_c, "sha3".into(), 5, "Rust++".into(), "bogus".into(), "language".into());

    // Sentinel-owned files contribute no agent owner.
    let file_d = workspace.join("d.md");
    fs::write(&file_d, b"d")?;
    tracker.record_installation(&file_d, "sha4".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "integration".into());

    assert_eq!(tracker.get_installed_agents(), vec!["bogus".to_string(), "fake".to_string()]);

    Ok(())
}

#[test]
fn test_relative_paths_stored() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let file = workspace.join("AGENTS.md");
    fs::write(&file, b"test")?;
    tracker.record_installation(&file, "sha1".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "main".into());

    let entries = tracker.get_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, PathBuf::from("AGENTS.md"));

    Ok(())
}

#[test]
fn test_nested_relative_paths() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    fs::create_dir_all(workspace.join(".bogus/skills/my-skill"))?;

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let file = workspace.join(".bogus/skills/my-skill/SKILL.md");
    fs::write(&file, b"skill")?;
    tracker.record_installation(&file, "sha1".into(), 5, LANG_NONE.into(), "bogus".into(), "skill".into());

    let entries = tracker.get_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, PathBuf::from(".bogus/skills/my-skill/SKILL.md"));

    Ok(())
}

#[test]
fn test_migrate_from_global_without_apply_writes_nothing() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path().join("project");
    fs::create_dir_all(&workspace)?;
    let workspace_canon = fs::canonicalize(&workspace)?;
    let global_tracker = temp_dir.path().join(LEGACY_TRACKER_FILE);
    let global_data = serde_json::json!({
        workspace_canon.join("AGENTS.md").to_string_lossy().to_string(): {
            "original_sha": "sha_a",
            "template_version": 5,
            "installed_date": "2026-01-01T00:00:00+00:00",
            "lang": "Rust++",
            "category": "main",
            "workspace": workspace_canon.to_string_lossy().to_string()
        }
    });
    let global_json = serde_json::to_string_pretty(&global_data)?;
    fs::write(&global_tracker, &global_json)?;

    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.migrate_from_global(&global_tracker, false)?, 1, "pending entries are still counted");
    assert!(workspace.join(SLOPCTL_DIR).exists() == false, "no tracker may be written without apply");
    assert_eq!(fs::read_to_string(&global_tracker)?, global_json, "the global file must stay untouched without apply");
    Ok(())
}

#[test]
fn test_migrate_from_global() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace_a = temp_dir.path().join("project_a");
    let workspace_b = temp_dir.path().join("project_b");
    let global_dir = temp_dir.path().join("global");
    fs::create_dir_all(&workspace_a)?;
    fs::create_dir_all(&workspace_b)?;
    fs::create_dir_all(&global_dir)?;

    let workspace_a_canon = fs::canonicalize(&workspace_a)?;
    let workspace_b_canon = fs::canonicalize(&workspace_b)?;

    let agents_a = workspace_a.join("AGENTS.md");
    fs::write(&agents_a, b"project a")?;

    let agents_b = workspace_b.join("AGENTS.md");
    fs::write(&agents_b, b"project b")?;

    let global_tracker = global_dir.join(LEGACY_TRACKER_FILE);
    let global_data = serde_json::json!({
        workspace_a_canon.join("AGENTS.md").to_string_lossy().to_string(): {
            "original_sha": "sha_a",
            "template_version": 5,
            "installed_date": "2026-01-01T00:00:00+00:00",
            "lang": "Rust++",
            "category": "main",
            "workspace": workspace_a_canon.to_string_lossy().to_string()
        },
        workspace_b_canon.join("AGENTS.md").to_string_lossy().to_string(): {
            "original_sha": "sha_b",
            "template_version": 5,
            "installed_date": "2026-01-01T00:00:00+00:00",
            "lang": "Rust++",
            "category": "main",
            "workspace": workspace_b_canon.to_string_lossy().to_string()
        }
    });
    fs::write(&global_tracker, serde_json::to_string_pretty(&global_data)?)?;

    let mut tracker_a = FileTracker::new(&workspace_a, crate::test_support::fixed_now)?;
    let migrated = tracker_a.migrate_from_global(&global_tracker, true)?;
    assert_eq!(migrated, 1);

    let entries = tracker_a.get_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, PathBuf::from("AGENTS.md"));
    assert_eq!(entries[0].1.original_sha, "sha_a");

    assert!(global_tracker.exists() == true);
    let remaining: HashMap<String, serde_json::Value> = serde_json::from_str(&fs::read_to_string(&global_tracker)?)?;
    assert_eq!(remaining.len(), 1);
    assert!(remaining.keys().next().ok_or_else(|| anyhow::anyhow!("expected key"))?.contains("project_b") == true);

    Ok(())
}

#[test]
fn test_migrate_from_global_removes_empty_file() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path().join("project");
    let global_dir = temp_dir.path().join("global");
    fs::create_dir_all(&workspace)?;
    fs::create_dir_all(&global_dir)?;

    let workspace_canon = fs::canonicalize(&workspace)?;

    let agents = workspace.join("AGENTS.md");
    fs::write(&agents, b"test")?;

    let global_tracker = global_dir.join(LEGACY_TRACKER_FILE);
    let global_data = serde_json::json!({
        workspace_canon.join("AGENTS.md").to_string_lossy().to_string(): {
            "original_sha": "sha1",
            "template_version": 5,
            "installed_date": "2026-01-01T00:00:00+00:00",
            "category": "main",
            "workspace": workspace_canon.to_string_lossy().to_string()
        }
    });
    fs::write(&global_tracker, serde_json::to_string_pretty(&global_data)?)?;

    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    let migrated = tracker.migrate_from_global(&global_tracker, true)?;
    assert_eq!(migrated, 1);

    assert!(global_tracker.exists() == false);

    Ok(())
}

#[test]
fn test_migrate_from_global_nonexistent() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();

    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let count = tracker.migrate_from_global(&PathBuf::from("/nonexistent/tracker.json"), true)?;
    assert_eq!(count, 0);

    Ok(())
}

#[test]
fn test_owner_lists_drop_empty_and_sentinel_owners() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let mut tracker = FileTracker::new(temp_dir.path(), crate::test_support::fixed_now)?;
    let file = temp_dir.path().join("a.md");
    tracker.record(&file, "sha".into(), None, 5, &crate::file_tracker::Provenance {
        lang:     vec!["".into(), "none".into(), "Rust++".into()],
        agent:    vec!["".into(), "all".into()],
        category: "language".into(),
        origin:   None
    });

    let metadata = tracker.get_metadata(&file).expect("entry exists");
    assert_eq!(metadata.lang, vec!["Rust++".to_string()]);
    assert!(metadata.agent.is_empty() == true);
    assert!(
        metadata.would_add_owners(&Provenance { lang: vec!["none".into()], agent: vec!["all".into()], ..Default::default() }) == false,
        "sentinels never count as new owners"
    );
    Ok(())
}

#[test]
fn test_relative_keys_fall_back_when_the_workspace_does_not_exist() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let missing_workspace = temp_dir.path().join("gone");
    let tracker = FileTracker::new(&missing_workspace, crate::test_support::fixed_now)?;
    let outside = temp_dir.path().join("elsewhere/file.md");
    assert!(tracker.is_outside_workspace(&outside) == true, "neither path can be canonicalized, so the absolute path is kept");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_relative_keys_resolve_a_symlinked_workspace() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let real = temp_dir.path().join("real");
    let link = temp_dir.path().join("link");
    fs::create_dir_all(&real)?;
    std::os::unix::fs::symlink(&real, &link)?;
    let file = real.join("AGENTS.md");
    fs::write(&file, b"test")?;

    let mut tracker = FileTracker::new(&link, crate::test_support::fixed_now)?;
    tracker.record_installation(&file, "sha1".into(), 5, LANG_NONE.into(), AGENT_ALL.into(), "main".into());

    assert_eq!(tracker.get_entries()[0].0, PathBuf::from("AGENTS.md"), "the prefix only matches after both sides are canonicalized");
    assert!(tracker.is_outside_workspace(&file) == false);
    Ok(())
}

#[test]
fn test_calculate_sha256_reports_missing_and_unreadable_files() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    assert!(FileTracker::calculate_sha256(&temp_dir.path().join("missing")).is_err() == true);
    assert!(FileTracker::calculate_sha256(temp_dir.path()).is_err() == true, "a directory cannot be hashed");
    Ok(())
}

#[test]
fn test_check_modification_reports_an_unreadable_tracked_path() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let mut tracker = FileTracker::new(temp_dir.path(), crate::test_support::fixed_now)?;
    let path = temp_dir.path().join("now-a-directory");
    tracker.record(&path, "sha".into(), None, 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "agent".into(),
        origin:   None
    });
    fs::create_dir_all(&path)?;
    assert!(tracker.check_modification(&path).is_err() == true);
    Ok(())
}

#[test]
fn test_save_reports_unwritable_tracker_locations() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let blocked_dir = temp_dir.path().join("blocked");
    fs::create_dir_all(&blocked_dir)?;
    fs::write(blocked_dir.join(SLOPCTL_DIR), "a file where the .slopctl directory belongs")?;
    assert!(FileTracker::new(&blocked_dir, crate::test_support::fixed_now)?.save().is_err() == true, "the .slopctl directory cannot be created");

    let blocked_file = temp_dir.path().join("blocked-file");
    fs::create_dir_all(blocked_file.join(SLOPCTL_DIR).join(TRACKER_FILE).join("child"))?;
    let tracker = FileTracker {
        workspace:     blocked_file.clone(),
        metadata_path: blocked_file.join(SLOPCTL_DIR).join(TRACKER_FILE),
        metadata:      BTreeMap::new(),
        unparseable:   Cell::new(false),
        warnings:      Vec::new(),
        now:           crate::test_support::fixed_now
    };
    assert!(tracker.save().is_err() == true, "tracker.yml is a directory");
    Ok(())
}

#[test]
fn test_save_backs_up_an_unreadable_tracker_only_if_it_still_exists() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let tracker_path = workspace.join(SLOPCTL_DIR).join(TRACKER_FILE);
    fs::create_dir_all(tracker_path.parent().expect("parent"))?;

    fs::write(&tracker_path, "not: [valid")?;
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    fs::remove_file(&tracker_path)?;
    tracker.save()?;
    assert!(tracker_path.with_extension(format!("yml.{}", TRACKER_BACKUP_EXTENSION)).exists() == false, "nothing to back up once the file is gone");

    fs::write(&tracker_path, "not: [valid")?;
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    fs::create_dir_all(tracker_path.with_extension(format!("yml.{}", TRACKER_BACKUP_EXTENSION)).join("occupied"))?;
    assert!(tracker.save().is_err() == true, "the backup cannot replace a non-empty directory");
    Ok(())
}

/// Legacy global tracker JSON with one entry per (path, workspace) pair
fn legacy_json(entries: &[(&Path, &Path)]) -> String
{
    let map: serde_json::Map<String, serde_json::Value> = entries
        .iter()
        .map(|(path, workspace)| {
            (
                path.to_string_lossy().to_string(),
                serde_json::json!({ "original_sha": "sha", "template_version": 5, "installed_date": "2026-01-01T00:00:00+00:00", "lang": null, "category": "agent", "workspace": workspace.to_string_lossy() })
            )
        })
        .collect();
    serde_json::Value::Object(map).to_string()
}

#[test]
fn test_migrate_from_global_handles_unusable_legacy_input() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path().join("ws");
    fs::create_dir_all(&workspace)?;
    let workspace_canon = fs::canonicalize(&workspace)?;
    let global = temp_dir.path().join(LEGACY_TRACKER_FILE);

    fs::create_dir_all(&global)?;
    assert!(
        FileTracker::new(&workspace, crate::test_support::fixed_now)?.migrate_from_global(&global, true).is_err() == true,
        "an unreadable legacy file is an error"
    );
    fs::remove_dir_all(&global)?;

    fs::write(&global, "{ not json")?;
    assert_eq!(FileTracker::new(&workspace, crate::test_support::fixed_now)?.migrate_from_global(&global, true)?, 0, "invalid JSON is treated as empty");

    fs::write(&global, legacy_json(&[(&temp_dir.path().join("outside.md"), &workspace_canon)]))?;
    assert_eq!(FileTracker::new(&workspace, crate::test_support::fixed_now)?.migrate_from_global(&global, true)?, 0, "entries outside the workspace are skipped");

    let missing_workspace = temp_dir.path().join("gone");
    assert_eq!(
        FileTracker::new(&missing_workspace, crate::test_support::fixed_now)?.migrate_from_global(&global, true)?,
        0,
        "a workspace that does not exist matches nothing"
    );
    Ok(())
}

#[test]
fn test_migrate_from_global_reports_write_failures() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path().join("ws");
    fs::create_dir_all(&workspace)?;
    let workspace_canon = fs::canonicalize(&workspace)?;
    let global = temp_dir.path().join(LEGACY_TRACKER_FILE);
    let entries = [(workspace_canon.join("a.md"), workspace_canon.clone()), (temp_dir.path().join("other/b.md"), temp_dir.path().join("other"))];
    let as_refs: Vec<(&Path, &Path)> = entries.iter().map(|(path, ws)| (path.as_path(), ws.as_path())).collect();

    fs::write(workspace.join(SLOPCTL_DIR), "blocks the tracker directory")?;
    fs::write(&global, legacy_json(&as_refs))?;
    assert!(FileTracker::new(&workspace, crate::test_support::fixed_now)?.migrate_from_global(&global, true).is_err() == true, "the migrated tracker cannot be saved");
    fs::remove_file(workspace.join(SLOPCTL_DIR))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&global, fs::Permissions::from_mode(0o444))?;
        let result = FileTracker::new(&workspace, crate::test_support::fixed_now)?.migrate_from_global(&global, true);
        fs::set_permissions(&global, fs::Permissions::from_mode(0o644))?;
        assert!(result.is_err() == true, "the pruned legacy file cannot be written");
    }
    Ok(())
}

#[test]
fn test_load_normalizes_empty_owners_from_the_tracker_file() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    fs::create_dir_all(workspace.join(SLOPCTL_DIR))?;
    fs::write(
        workspace.join(SLOPCTL_DIR).join(TRACKER_FILE),
        "a.md:\n  original_sha: sha\n  template_version: 5\n  installed_date: 2026-01-01T00:00:00+00:00\n  lang: ['', none, Rust++]\n  agent: ['', all]\n  category: \
         language\n"
    )?;

    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let metadata = tracker.get_metadata(&workspace.join("a.md")).expect("entry is loaded");
    assert_eq!(metadata.lang, vec!["Rust++".to_string()], "empty owners and legacy sentinels written by hand are dropped");
    assert!(metadata.agent.is_empty() == true);
    assert_eq!(metadata.ref_count, 1);
    Ok(())
}

#[test]
fn test_partition_legacy_keeps_entries_of_other_workspaces()
{
    let legacy = |workspace: Option<&str>| LegacyMetadata {
        original_sha:     "sha".into(),
        template_version: 5,
        installed_date:   "2026-01-01T00:00:00+00:00".into(),
        lang:             Some("Rust++".into()),
        category:         "language".into(),
        workspace:        workspace.map(str::to_string)
    };
    let entries: HashMap<String, LegacyMetadata> = [
        ("/ws/.rpp.toml".to_string(), legacy(Some("/ws"))),
        ("/other/.rpp.toml".to_string(), legacy(Some("/other"))),
        ("/elsewhere/.rpp.toml".to_string(), legacy(Some("/ws"))),
        ("/ws/unowned.md".to_string(), legacy(None))
    ]
    .into_iter()
    .collect();

    let (migrated, remaining) = partition_legacy(entries, Path::new("/ws"));
    assert_eq!(migrated.len(), 1);
    assert_eq!(migrated[0].0, ".rpp.toml", "keys become workspace-relative");
    assert_eq!((migrated[0].1.lang.clone(), migrated[0].1.ref_count), (vec!["Rust++".to_string()], 1));
    let mut kept: Vec<&String> = remaining.keys().collect();
    kept.sort();
    assert_eq!(kept, ["/elsewhere/.rpp.toml", "/other/.rpp.toml", "/ws/unowned.md"], "other workspaces, paths outside it and unowned entries stay");
}

#[test]
fn test_add_owners_extends_tracked_files_and_ignores_untracked_ones() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let agents_md = workspace.join("AGENTS.md");
    tracker.record_installation(&agents_md, "sha".into(), 5, "Rust++".into(), AGENT_ALL.into(), "main".into());

    tracker.add_owners(&agents_md, &Provenance::new(LANG_NONE, "bogus", "main"));
    tracker.add_owners(&workspace.join("mine.md"), &Provenance::new(LANG_NONE, "bogus", "main"));

    let metadata = tracker.get_metadata(&agents_md).expect("AGENTS.md is tracked");
    assert_eq!((metadata.lang.clone(), metadata.agent.clone(), metadata.original_sha.as_str()), (vec!["Rust++".to_string()], vec!["bogus".to_string()], "sha"));
    assert!(tracker.get_metadata(&workspace.join("mine.md")).is_none() == true, "nothing registers an untracked file");
    Ok(())
}

#[test]
fn test_tracker_is_saved_sorted_with_a_format_and_reads_the_old_layout() -> anyhow::Result<()>
{
    // SPEC-13: unordered, unversioned trackers produced noisy diffs.
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    fs::create_dir_all(workspace.join(SLOPCTL_DIR))?;
    let entry = "  original_sha: sha\n  template_version: 5\n  installed_date: 2026-01-01T00:00:00+00:00\n  lang: [Rust++]\n  category: language\n";
    fs::write(workspace.join(SLOPCTL_DIR).join(TRACKER_FILE), format!("zeta.md:\n{entry}alpha.md:\n{entry}"))?;

    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_entries().len(), 2, "the format 1 layout still loads");
    tracker.save()?;

    let saved = fs::read_to_string(workspace.join(SLOPCTL_DIR).join(TRACKER_FILE))?;
    assert!(saved.starts_with("format: 2\nfiles:\n  alpha.md:") == true, "{}", saved);
    assert!(saved.find("alpha.md") < saved.find("zeta.md"));
    assert_eq!(FileTracker::new(workspace, crate::test_support::fixed_now)?.get_entries().len(), 2, "format 2 loads");
    Ok(())
}

#[test]
fn test_tracker_skips_a_malformed_entry_and_refuses_a_newer_format() -> anyhow::Result<()>
{
    let temp_dir = TempDir::new()?;
    let workspace = temp_dir.path();
    let tracker_file = workspace.join(SLOPCTL_DIR).join(TRACKER_FILE);
    fs::create_dir_all(workspace.join(SLOPCTL_DIR))?;
    let entry = "    original_sha: sha\n    template_version: 5\n    installed_date: 2026-01-01T00:00:00+00:00\n    lang: [Rust++]\n    category: language\n";

    // SPEC-13: one bad entry used to discard the whole file.
    fs::write(&tracker_file, format!("format: 2\nfiles:\n  good.md:\n{entry}  bad.md:\n    original_sha: [not, a, string]\n  7:\n{entry}"))?;
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_entries().len(), 2, "the good entry and the one with a numeric key load");
    assert!(tracker.warnings.iter().any(|warning| warning.starts_with("Skipping tracker entry 'bad.md': ")) == true, "{:?}", tracker.warnings);
    assert!(tracker.unparseable.get() == false, "the file is not backed up for one bad entry");

    fs::write(&tracker_file, "format: 2\n")?;
    assert!(FileTracker::new(workspace, crate::test_support::fixed_now)?.get_entries().is_empty() == true, "no files yet");
    fs::write(&tracker_file, "format: 2\nfiles: [a, b]\n")?;
    assert!(FileTracker::new(workspace, crate::test_support::fixed_now)?.unparseable.get() == true, "files that are no map make the file unreadable");

    fs::write(&tracker_file, "format: 3\nfiles: {}\n")?;
    let newer = FileTracker::new(workspace, crate::test_support::fixed_now);
    assert!(newer.is_err_and(|e| e.to_string().contains("written by a newer slopctl (format 3)")) == true);
    fs::write(&tracker_file, "format: two\n")?;
    assert!(FileTracker::new(workspace, crate::test_support::fixed_now).is_err() == true, "a format that is no number counts as newer");
    Ok(())
}
