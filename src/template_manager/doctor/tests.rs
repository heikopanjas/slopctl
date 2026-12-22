use std::fs;

use super::*;
use crate::{
    file_tracker::{AGENT_ALL, LANG_NONE},
    test_support::RecordInstallation
};

/// The orphaned files doctor reports for `workspace`, with their unconfigured template system
pub(in crate::template_manager) fn orphans(manager: &TemplateManager, workspace: &Path) -> anyhow::Result<Vec<(PathBuf, Option<String>)>>
{
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let issues = manager.catalog_view(&tracker).map(|view| collect_catalog_issues(&tracker, &view)).unwrap_or_default();
    Ok(issues
        .into_iter()
        .filter_map(|issue| match issue.kind
        {
            | IssueKind::OrphanedFile(origin) => Some((issue.path, origin)),
            | _ => None
        })
        .collect())
}

/// Debug names of the catalog issues doctor reports for `manager`'s workspace, sorted
fn catalog_issue_kinds(manager: &TemplateManager) -> anyhow::Result<Vec<String>>
{
    let tracker = FileTracker::new(&manager.workspace, crate::test_support::fixed_now)?;
    let issues = manager.catalog_view(&tracker).map(|view| collect_catalog_issues(&tracker, &view)).unwrap_or_default();
    let mut kinds: Vec<String> = issues.iter().map(|issue| format!("{:?} {}", issue.kind, issue.path.file_name().unwrap_or_default().to_string_lossy())).collect();
    kinds.sort();
    Ok(kinds)
}

fn make_temp_dir() -> tempfile::TempDir
{
    tempfile::tempdir().expect("failed to create temp dir")
}

#[test]
fn test_fix_unmerged_template_strips_marker()
{
    let dir = make_temp_dir();
    let file = dir.path().join("AGENTS.md");
    let content = format!("# Header\n{}\nsome content\n", template_engine::TEMPLATE_MARKER);
    fs::write(&file, &content).unwrap();

    TemplateManager::fix_unmerged_template(&file).unwrap();

    let result = fs::read_to_string(&file).unwrap();
    assert!(result.contains(template_engine::TEMPLATE_MARKER) == false);
    assert!(result.contains("# Header") == true);
    assert!(result.contains("some content") == true);
}

#[test]
fn test_fix_unmerged_template_keeps_crlf_line_endings_and_returns_the_new_sha() -> anyhow::Result<()>
{
    // Regression (SPEC-44): the rewrite joined lines with LF.
    let dir = make_temp_dir();
    let file = dir.path().join("AGENTS.md");
    fs::write(&file, format!("# Header\r\n{}\r\nsome content\r\n", template_engine::TEMPLATE_MARKER))?;

    let sha = TemplateManager::fix_unmerged_template(&file)?;
    assert_eq!(fs::read_to_string(&file)?, "# Header\r\nsome content\r\n");
    assert_eq!(sha, FileTracker::calculate_sha256(&file)?);
    Ok(())
}

#[test]
fn test_fix_unmerged_template_preserves_content_without_marker()
{
    let dir = make_temp_dir();
    let file = dir.path().join("AGENTS.md");
    let content = "# My custom content\n\nSome instructions here.\n";
    fs::write(&file, content).unwrap();

    TemplateManager::fix_unmerged_template(&file).unwrap();

    let result = fs::read_to_string(&file).unwrap();
    assert!(result.contains("# My custom content") == true);
    assert!(result.contains("Some instructions here.") == true);
}

#[test]
fn test_collect_issues_empty_tracker()
{
    let dir = make_temp_dir();
    let tracker = FileTracker::new(dir.path(), crate::test_support::fixed_now).unwrap();
    let issues = TemplateManager::collect_issues(&crate::test_support::manager(std::env::temp_dir()), &tracker, dir.path(), false).unwrap();
    assert!(issues.is_empty() == true);
}

#[test]
fn test_doctor_no_issues_prints_ok()
{
    let dir = make_temp_dir();
    let manager = crate::test_support::manager(dir.path().to_path_buf());
    let result = manager.doctor(false, false, false);
    assert!(result.is_ok() == true);
}

#[test]
fn test_issue_kind_missing_file()
{
    let dir = make_temp_dir();
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(&workspace).unwrap();

    let target = workspace.join("AGENTS.md");

    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now).unwrap();
    tracker.record_installation(&target, "abc123".into(), 4, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.save().unwrap();

    let tracker2 = FileTracker::new(&workspace, crate::test_support::fixed_now).unwrap();
    let issues = TemplateManager::collect_issues(&crate::test_support::manager(std::env::temp_dir()), &tracker2, &workspace, false).unwrap();
    assert!(issues.len() == 1);
    assert!(matches!(issues[0].kind, IssueKind::MissingFile) == true);
}

#[test]
fn test_issue_kind_unmerged_template()
{
    let dir = make_temp_dir();
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(&workspace).unwrap();

    let target = workspace.join("AGENTS.md");
    let content = format!("# Header\n{}\n", template_engine::TEMPLATE_MARKER);
    fs::write(&target, &content).unwrap();

    let sha = FileTracker::calculate_sha256(&target).unwrap();
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now).unwrap();
    tracker.record_installation(&target, sha, 4, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.save().unwrap();

    let tracker2 = FileTracker::new(&workspace, crate::test_support::fixed_now).unwrap();
    let issues = TemplateManager::collect_issues(&crate::test_support::manager(std::env::temp_dir()), &tracker2, &workspace, false).unwrap();
    assert!(issues.len() == 1);
    assert!(matches!(issues[0].kind, IssueKind::UnmergedTemplate) == true);
}

#[test]
fn test_modified_changelog_marker_file_not_flagged()
{
    let dir = make_temp_dir();
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(&workspace).unwrap();

    // Tracked with a stale SHA so the file reads as Modified; the changelog
    // marker means the divergence is expected user-owned log content.
    let target = workspace.join("UPDATES.md");
    let content = format!("# Log\n\n{}\n\n### 2025-01-01 (v0.1.0, entry)\n", template_engine::markers::CHANGELOG_MARKER);
    fs::write(&target, &content).unwrap();

    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now).unwrap();
    tracker.record_installation(&target, "stale-sha".into(), 4, LANG_NONE.into(), AGENT_ALL.into(), "integration".into());
    tracker.save().unwrap();

    let tracker2 = FileTracker::new(&workspace, crate::test_support::fixed_now).unwrap();
    let issues = TemplateManager::collect_issues(&crate::test_support::manager(std::env::temp_dir()), &tracker2, &workspace, false).unwrap();
    assert!(issues.is_empty() == true, "modified changelog-marker file must not be flagged as an issue");
}

/// Tracks `relative` in `workspace` with the given content (`None` leaves it missing) and category
fn track(tracker: &mut FileTracker, workspace: &Path, relative: &str, content: Option<&str>, category: &str) -> PathBuf
{
    let path = workspace.join(relative);
    if let Some(content) = content
    {
        fs::create_dir_all(path.with_file_name("")).unwrap();
        fs::write(&path, content).unwrap();
    }
    let sha = content.map(|content| FileTracker::calculate_sha256_bytes(content.as_bytes())).unwrap_or_default();
    tracker.record_installation(&path, sha, 5, LANG_NONE.into(), AGENT_ALL.into(), category.into());
    path
}

/// A workspace with one file in every state doctor distinguishes
fn workspace_with_every_state(manager: &TemplateManager) -> anyhow::Result<()>
{
    let workspace = &manager.workspace;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    track(&mut tracker, workspace, "MISSING.md", None, "language");
    track(&mut tracker, workspace, "GONE.md", None, "language");
    track(&mut tracker, workspace, "AGENTS.md", Some(&format!("# Project\n{}\n", template_engine::TEMPLATE_MARKER)), "main");
    track(&mut tracker, workspace, "CLAUDE.md", Some("# Claude\n"), "main");
    fs::write(workspace.join("CLAUDE.md"), "# Claude, edited\n")?;
    track(&mut tracker, workspace, ".rpp.toml", Some("max_width = 120\n"), "language");
    fs::write(workspace.join(".rpp.toml"), "max_width = 99\n")?;
    track(&mut tracker, workspace, "clean.md", Some("# Clean\n"), "language");
    let merged = workspace.join("merged.md");
    fs::write(&merged, "# Merged\n")?;
    tracker.record(&merged, FileTracker::calculate_sha256_bytes(b"# Merged\n"), 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "language".into(),
        origin:   None
    });
    tracker.save()?;
    Ok(())
}

#[test]
fn test_doctor_reports_previews_and_fixes_every_issue_kind() -> anyhow::Result<()>
{
    let dir = make_temp_dir();
    let manager = crate::test_support::manager(dir.path().to_path_buf());
    workspace_with_every_state(&manager)?;
    let workspace = &manager.workspace;
    let missing = workspace.join("MISSING.md");

    let issues = TemplateManager::collect_issues(
        &crate::test_support::manager(std::env::temp_dir()),
        &FileTracker::new(workspace, crate::test_support::fixed_now)?,
        workspace,
        true
    )?;
    let mut kinds: Vec<String> = issues.iter().map(|issue| format!("{:?}", issue.kind)).collect();
    kinds.sort();
    assert_eq!(kinds, ["MissingFile", "MissingFile", "ModifiedFile", "UnmergedTemplate"]);

    manager.doctor(false, false, true)?;
    manager.doctor(true, true, false)?;
    assert!(FileTracker::new(workspace, crate::test_support::fixed_now)?.get_metadata(&missing).is_some() == true, "a dry run prunes nothing");
    assert!(fs::read_to_string(workspace.join("AGENTS.md"))?.contains(template_engine::TEMPLATE_MARKER) == true);

    manager.doctor(true, false, false)?;
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    // Regression (SPEC-44): --fix dropped the entry of every missing file, even one the catalog still provides.
    assert!(tracker.get_metadata(&missing).is_some() == true, "without a catalog a missing file's entry is kept");
    assert!(fs::read_to_string(workspace.join("AGENTS.md"))?.contains(template_engine::TEMPLATE_MARKER) == false);
    // Regression (SPEC-44): the stripped file's SHA was not recorded, so it read as modified.
    assert!(matches!(tracker.check_modification(&workspace.join("AGENTS.md"))?, FileStatus::Unmodified) == true);

    manager.doctor(true, false, false)?;
    assert_eq!(fs::read_to_string(workspace.join(".rpp.toml"))?, "max_width = 99\n", "modified files are never fixed");
    Ok(())
}

#[test]
fn test_doctor_reports_unreadable_trackers_and_files() -> anyhow::Result<()>
{
    let dir = make_temp_dir();
    let manager = crate::test_support::manager(dir.path().to_path_buf());
    let workspace = &manager.workspace;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let directory = track(&mut tracker, workspace, "dir.md", None, "language");
    tracker.save()?;
    fs::create_dir_all(&directory)?;
    assert!(manager.doctor(false, false, false).is_err() == true, "a directory cannot be hashed");

    fs::remove_dir(&directory)?;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.remove_entry(&directory);
    let binary = workspace.join("AGENTS.md");
    fs::write(&binary, [0xff, 0xfe])?;
    tracker.record_installation(&binary, FileTracker::calculate_sha256(&binary)?, 5, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.save()?;
    assert!(manager.doctor(false, false, false).is_err() == true, "a main file that is not text cannot be checked for the marker");

    fs::remove_file(workspace.join(".slopctl/tracker.yml"))?;
    crate::test_support::break_tracker(workspace);
    assert!(manager.doctor(false, false, false).is_err() == true);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_doctor_fix_reports_files_it_cannot_rewrite() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let dir = make_temp_dir();
    let manager = crate::test_support::manager(dir.path().to_path_buf());
    let mut tracker = FileTracker::new(&manager.workspace, crate::test_support::fixed_now)?;
    let agents = track(&mut tracker, &manager.workspace, "AGENTS.md", Some(&format!("# Project\n{}\n", template_engine::TEMPLATE_MARKER)), "main");
    tracker.save()?;
    fs::set_permissions(&agents, fs::Permissions::from_mode(0o444))?;

    let result = manager.doctor(true, false, false);
    fs::set_permissions(&agents, fs::Permissions::from_mode(0o644))?;
    assert!(result.is_err() == true, "a read-only AGENTS.md cannot be fixed");
    Ok(())
}

#[test]
fn test_doctor_lists_orphans_with_their_unconfigured_template_system() -> anyhow::Result<()>
{
    let config_dir = make_temp_dir();
    crate::test_support::write_minimal_catalog(config_dir.path());
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let mut tracker = FileTracker::new(&manager.workspace, crate::test_support::fixed_now)?;
    let private = track(&mut tracker, &manager.workspace, "private.md", Some("# Private\n"), "language");
    let provenance =
        crate::file_tracker::Provenance { origin: Some("private-layer".to_string()), ..crate::file_tracker::Provenance::new(LANG_NONE, AGENT_ALL, "language") };
    tracker.record(&private, FileTracker::calculate_sha256(&private)?, 5, &provenance);
    track(&mut tracker, &manager.workspace, "dropped.md", Some("# Dropped\n"), "language");

    let owned = crate::file_tracker::Provenance { lang: vec!["Rust++".to_string()], ..crate::file_tracker::Provenance::new(LANG_NONE, AGENT_ALL, "language") };
    let dropped = workspace_file(&manager, "dropped.md");
    tracker.record(&dropped, FileTracker::calculate_sha256(&dropped)?, 5, &owned);
    let private_owned = crate::file_tracker::Provenance { origin: Some("private-layer".to_string()), ..owned.clone() };
    tracker.record(&private, FileTracker::calculate_sha256(&private)?, 5, &private_owned);
    track(&mut tracker, &manager.workspace, "nobody.md", Some("# Nobody\n"), "language");
    tracker.save()?;

    let origins: Vec<Option<String>> = orphans(&manager, &manager.workspace)?.into_iter().map(|(_, origin)| origin).collect();
    assert_eq!(origins, [None, Some("private-layer".to_string())]);
    // Regression (SPEC-44): an orphan without owners was reported with a 'remove --lang' hint that cannot reach it.
    assert!(catalog_issue_kinds(&manager)?.contains(&"UnownedFile nobody.md".to_string()) == true);
    manager.doctor(false, false, false)?;

    fs::write(config_dir.path().join("templates.yml"), "version: [broken")?;
    assert!(orphans(&manager, &manager.workspace)?.is_empty() == true, "a broken catalog skips the check");
    Ok(())
}

/// Absolute path of `relative` in `manager`'s workspace
fn workspace_file(manager: &TemplateManager, relative: &str) -> PathBuf
{
    manager.workspace.join(relative)
}
