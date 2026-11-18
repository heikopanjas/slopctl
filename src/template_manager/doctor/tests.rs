use std::fs;

use super::*;
use crate::{
    file_tracker::{AGENT_ALL, LANG_NONE},
    test_support::RecordInstallation
};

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
    let tracker = FileTracker::new(dir.path()).unwrap();
    let issues = TemplateManager::collect_issues(&tracker, dir.path(), false).unwrap();
    assert!(issues.is_empty() == true);
}

#[test]
fn test_doctor_no_issues_prints_ok()
{
    let dir = make_temp_dir();
    let manager = crate::test_support::manager(dir.path().to_path_buf());
    let result = manager.doctor(false, false, false, false);
    assert!(result.is_ok() == true);
}

#[test]
fn test_issue_kind_missing_file()
{
    let dir = make_temp_dir();
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(&workspace).unwrap();

    let target = workspace.join("AGENTS.md");

    let mut tracker = FileTracker::new(&workspace).unwrap();
    tracker.record_installation(&target, "abc123".into(), 4, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.save().unwrap();

    let tracker2 = FileTracker::new(&workspace).unwrap();
    let issues = TemplateManager::collect_issues(&tracker2, &workspace, false).unwrap();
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
    let mut tracker = FileTracker::new(&workspace).unwrap();
    tracker.record_installation(&target, sha, 4, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.save().unwrap();

    let tracker2 = FileTracker::new(&workspace).unwrap();
    let issues = TemplateManager::collect_issues(&tracker2, &workspace, false).unwrap();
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
    let content = format!("# Log\n\n{}\n\n### 2025-01-01 (v0.1.0, entry)\n", template_engine::CHANGELOG_MARKER);
    fs::write(&target, &content).unwrap();

    let mut tracker = FileTracker::new(&workspace).unwrap();
    tracker.record_installation(&target, "stale-sha".into(), 4, LANG_NONE.into(), AGENT_ALL.into(), "integration".into());
    tracker.save().unwrap();

    let tracker2 = FileTracker::new(&workspace).unwrap();
    let issues = TemplateManager::collect_issues(&tracker2, &workspace, false).unwrap();
    assert!(issues.is_empty() == true, "modified changelog-marker file must not be flagged as an issue");
}
