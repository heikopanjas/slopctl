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
    tracker.record(&merged, FileTracker::calculate_sha256_bytes(b"# Merged\n"), Some("template-sha".into()), 5, &crate::file_tracker::Provenance {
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

    manager.doctor(false, false, true, false)?;
    manager.doctor(true, true, false, false)?;
    assert!(FileTracker::new(workspace, crate::test_support::fixed_now)?.get_metadata(&missing).is_some() == true, "a dry run prunes nothing");
    assert!(fs::read_to_string(workspace.join("AGENTS.md"))?.contains(template_engine::TEMPLATE_MARKER) == true);

    manager.doctor(true, false, false, false)?;
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    // Regression (SPEC-44): --fix dropped the entry of every missing file, even one the catalog still provides.
    assert!(tracker.get_metadata(&missing).is_some() == true, "without a catalog a missing file's entry is kept");
    assert!(fs::read_to_string(workspace.join("AGENTS.md"))?.contains(template_engine::TEMPLATE_MARKER) == false);
    // Regression (SPEC-44): the stripped file's SHA was not recorded, so it read as modified.
    assert!(matches!(tracker.check_modification(&workspace.join("AGENTS.md"))?, FileStatus::Unmodified) == true);

    manager.doctor(true, false, false, false)?;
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
    assert!(manager.doctor(false, false, false, false).is_err() == true, "a directory cannot be hashed");

    fs::remove_dir(&directory)?;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.remove_entry(&directory);
    let binary = workspace.join("AGENTS.md");
    fs::write(&binary, [0xff, 0xfe])?;
    tracker.record_installation(&binary, FileTracker::calculate_sha256(&binary)?, 5, LANG_NONE.into(), AGENT_ALL.into(), "main".into());
    tracker.save()?;
    assert!(manager.doctor(false, false, false, false).is_err() == true, "a main file that is not text cannot be checked for the marker");

    fs::remove_file(workspace.join(".slopctl/tracker.yml"))?;
    crate::test_support::break_tracker(workspace);
    assert!(manager.doctor(false, false, false, false).is_err() == true);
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

    let result = manager.doctor(true, false, false, false);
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
    tracker.record(&private, FileTracker::calculate_sha256(&private)?, None, 5, &provenance);
    track(&mut tracker, &manager.workspace, "dropped.md", Some("# Dropped\n"), "language");

    let owned = crate::file_tracker::Provenance { lang: vec!["Rust++".to_string()], ..crate::file_tracker::Provenance::new(LANG_NONE, AGENT_ALL, "language") };
    let dropped = workspace_file(&manager, "dropped.md");
    tracker.record(&dropped, FileTracker::calculate_sha256(&dropped)?, None, 5, &owned);
    let private_owned = crate::file_tracker::Provenance { origin: Some("private-layer".to_string()), ..owned.clone() };
    tracker.record(&private, FileTracker::calculate_sha256(&private)?, None, 5, &private_owned);
    track(&mut tracker, &manager.workspace, "nobody.md", Some("# Nobody\n"), "language");
    tracker.save()?;

    let origins: Vec<Option<String>> = orphans(&manager, &manager.workspace)?.into_iter().map(|(_, origin)| origin).collect();
    assert_eq!(origins, [None, Some("private-layer".to_string())]);
    // Regression (SPEC-44): an orphan without owners was reported with a 'remove --lang' hint that cannot reach it.
    assert!(catalog_issue_kinds(&manager)?.contains(&"UnownedFile nobody.md".to_string()) == true);
    manager.doctor(false, false, false, false)?;

    fs::write(config_dir.path().join("templates.yml"), "version: [broken")?;
    assert!(orphans(&manager, &manager.workspace)?.is_empty() == true, "a broken catalog skips the check");
    Ok(())
}

#[test]
fn test_doctor_smart_analysis_lists_issues_and_reports_failures() -> anyhow::Result<()>
{
    let config_dir = make_temp_dir();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    fs::create_dir_all(&manager.workspace)?;
    fs::write(manager.workspace.join("AGENTS.md"), "# Project\n")?;
    fs::create_dir_all(manager.workspace.join(".slopctl"))?;
    fs::write(manager.workspace.join(".slopctl/config.yml"), "merge:\n  provider: ollama\n")?;

    manager.doctor(false, false, false, true)?;

    let mut server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(config_dir.path(), &server)?;
    let issues = r#"[{"kind":"contradiction","description":"A"},{"kind":"stale_reference","description":"B"},{"kind":"unclear_instruction","description":"C"}]"#;
    let reply = crate::test_support::mock_ollama_reply(&mut server, issues, "stop");
    manager.doctor(false, false, false, true)?;
    reply.remove();
    let _empty = crate::test_support::mock_ollama_reply(&mut server, "[]", "stop");
    manager.doctor(false, false, false, true)?;
    Ok(())
}

// -- smart analysis --

#[test]
fn test_parse_smart_issues_valid_json() -> anyhow::Result<()>
{
    let json = r#"[
            {"kind": "contradiction", "description": "Rule A says X but Rule B says not X"},
            {"kind": "unclear_instruction", "description": "What does fully optimized mean exactly?"}
        ]"#;

    let issues = parse_smart_issues(json)?;
    assert!(issues.len() == 2);
    assert!(matches!(issues[0].kind, SmartIssueKind::Contradiction) == true);
    assert!(matches!(issues[1].kind, SmartIssueKind::UnclearInstruction) == true);
    Ok(())
}

#[test]
fn test_parse_smart_issues_empty_array() -> anyhow::Result<()>
{
    let issues = parse_smart_issues("[]")?;
    assert!(issues.is_empty() == true);
    Ok(())
}

#[test]
fn test_parse_smart_issues_with_preamble() -> anyhow::Result<()>
{
    let response = "Here are the issues I found:\n[{\"kind\": \"stale_reference\", \"description\": \"References deprecated API v1\"}]\nEnd.";

    let issues = parse_smart_issues(response)?;
    assert!(issues.len() == 1);
    assert!(matches!(issues[0].kind, SmartIssueKind::StaleReference) == true);
    Ok(())
}

#[test]
fn test_parse_smart_issues_unknown_kind_skipped() -> anyhow::Result<()>
{
    let json = r#"[
            {"kind": "unknown_type", "description": "Some unknown issue"},
            {"kind": "contradiction", "description": "A real contradiction"}
        ]"#;

    let issues = parse_smart_issues(json)?;
    assert!(issues.len() == 1);
    assert!(matches!(issues[0].kind, SmartIssueKind::Contradiction) == true);
    Ok(())
}

#[test]
fn test_smart_doctor_returns_parsed_issues_via_hook() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    std::fs::write(workspace.path().join("AGENTS.md"), "# Project\n## Rules\nDo X.\nNever do X.\n")?;
    std::fs::write(
        config_dir.path().join(crate::agent_defaults::AGENT_DEFAULTS_FILE),
        "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
         '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n"
    )?;
    std::fs::write(
        config_dir.path().join(crate::model_defaults::MODEL_DEFAULTS_FILE),
        "version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
         default_model: test-ollama-model\n"
    )?;

    let mut tracker = crate::file_tracker::FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(
        &workspace.path().join("AGENTS.md"),
        "sha".into(),
        5,
        crate::file_tracker::LANG_NONE.into(),
        crate::file_tracker::AGENT_ALL.into(),
        "main".into()
    );
    tracker.save()?;

    // Write workspace config with merge.provider = ollama (no API key required)
    let slopctl_dir = workspace.path().join(".slopctl");
    std::fs::create_dir_all(&slopctl_dir)?;
    std::fs::write(slopctl_dir.join("config.yml"), "merge:\n  provider: ollama\n")?;

    let mut server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(config_dir.path(), &server)?;
    let _reply = crate::test_support::mock_ollama_reply(&mut server, r#"[{"kind":"contradiction","description":"Do X conflicts with Never do X"}]"#, "stop");

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let issues = manager.smart_doctor()?;

    assert_eq!(issues.len(), 1);
    assert!(matches!(issues[0].kind, SmartIssueKind::Contradiction) == true);
    assert!(issues[0].description.contains("Do X") == true);
    Ok(())
}

#[test]
fn test_smart_doctor_handles_empty_response_via_hook() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    std::fs::write(workspace.path().join("AGENTS.md"), "# Clean file\n")?;
    std::fs::write(
        config_dir.path().join(crate::agent_defaults::AGENT_DEFAULTS_FILE),
        "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
         '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n"
    )?;
    std::fs::write(
        config_dir.path().join(crate::model_defaults::MODEL_DEFAULTS_FILE),
        "version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
         default_model: test-ollama-model\n"
    )?;

    let mut tracker = crate::file_tracker::FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(
        &workspace.path().join("AGENTS.md"),
        "sha".into(),
        5,
        crate::file_tracker::LANG_NONE.into(),
        crate::file_tracker::AGENT_ALL.into(),
        "main".into()
    );
    tracker.save()?;

    let slopctl_dir = workspace.path().join(".slopctl");
    std::fs::create_dir_all(&slopctl_dir)?;
    std::fs::write(slopctl_dir.join("config.yml"), "merge:\n  provider: ollama\n")?;

    let mut server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(config_dir.path(), &server)?;
    let _reply = crate::test_support::mock_ollama_reply(&mut server, "[]", "stop");

    let manager = crate::test_support::manager_in(config_dir.path().to_path_buf(), workspace.path());
    let issues = manager.smart_doctor()?;

    assert!(issues.is_empty() == true, "clean file must produce no issues");
    Ok(())
}

#[test]
fn test_parse_smart_issues_rejects_invalid_json_and_skips_empty_descriptions() -> anyhow::Result<()>
{
    assert!(parse_smart_issues("no array here").is_err_and(|e| e.to_string() == "The AI reply contains no JSON array of issues") == true);

    let issues = parse_smart_issues(r#"[{"kind": "contradiction", "description": ""}, {"kind": "stale_reference"}]"#)?;
    assert!(issues.is_empty() == true, "entries without a description are skipped");
    Ok(())
}

/// Workspace with `merge.provider` set and a manager whose model catalog points Ollama at `server`
fn smart_setup(server: &mockito::Server, provider: &str) -> anyhow::Result<(tempfile::TempDir, crate::TemplateManager)>
{
    let dir = tempfile::TempDir::new()?;
    let manager = crate::test_support::manager_in(dir.path().join("cache"), dir.path().join("workspace"));
    std::fs::create_dir_all(&manager.config_dir)?;
    crate::test_support::write_ollama_model_defaults(&manager.config_dir, server)?;
    let mut config = crate::config::Config::default();
    config.set("merge.provider", provider)?;
    config.save_workspace(&manager.workspace)?;
    std::fs::write(manager.workspace.join("AGENTS.md"), "# Project\n")?;
    Ok((dir, manager))
}

#[test]
fn test_smart_doctor_reports_setup_errors() -> anyhow::Result<()>
{
    let server = mockito::Server::new();

    let (_dir, no_catalog) = smart_setup(&server, "ollama")?;
    std::fs::remove_file(no_catalog.config_dir.join(crate::model_defaults::MODEL_DEFAULTS_FILE))?;
    assert!(no_catalog.smart_doctor().is_err_and(|e| e.to_string().contains("slopctl models --update")) == true);

    let (_dir, unknown) = smart_setup(&server, "bogus")?;
    assert!(unknown.smart_doctor().is_err_and(|e| e.to_string().contains("Unknown provider: bogus")) == true);

    let (_dir, not_in_catalog) = smart_setup(&server, "mistral")?;
    assert!(not_in_catalog.smart_doctor().is_err_and(|e| e.to_string().contains("no default model configured for provider 'mistral'")) == true);
    Ok(())
}

#[test]
fn test_smart_doctor_without_a_provider_reports_the_missing_configuration() -> anyhow::Result<()>
{
    let server = mockito::Server::new();
    let (_dir, manager) = smart_setup(&server, "ollama")?;
    std::fs::remove_file(crate::config::Config::get_workspace_path(&manager.workspace))?;

    // The test manager's environment is empty, so no API key can be detected.
    let result = manager.smart_doctor();
    assert!(result.is_err_and(|e| e.to_string().contains("No LLM provider") == true) == true, "no configured provider and no API key in the environment");
    Ok(())
}

#[test]
fn test_smart_doctor_reports_workspace_problems() -> anyhow::Result<()>
{
    let server = mockito::Server::new();

    let (_dir, broken_tracker) = smart_setup(&server, "ollama")?;
    crate::test_support::break_tracker(&broken_tracker.workspace);
    assert!(broken_tracker.smart_doctor().is_err() == true, "an unreadable tracker is reported");

    // SPEC-45: a missing AGENTS.md is reported before the provider is set up.
    let (_dir, missing) = smart_setup(&server, "bogus")?;
    std::fs::remove_file(missing.workspace.join("AGENTS.md"))?;
    assert!(missing.smart_doctor().is_err_and(|e| e.to_string().contains("No AGENTS.md found")) == true);

    let (_dir, unreadable) = smart_setup(&server, "ollama")?;
    std::fs::remove_file(unreadable.workspace.join("AGENTS.md"))?;
    std::fs::create_dir_all(unreadable.workspace.join("AGENTS.md"))?;
    assert!(unreadable.smart_doctor().is_err() == true, "an AGENTS.md that cannot be read is reported");
    Ok(())
}

#[test]
fn test_smart_doctor_lints_an_untracked_agents_md_and_reports_llm_errors() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let (_dir, manager) = smart_setup(&server, "ollama")?;
    std::fs::write(manager.workspace.join("AGENTS.md"), "# Project\n")?;

    let reply = crate::test_support::mock_ollama_reply(&mut server, "[]", "stop");
    assert!(manager.smart_doctor()?.is_empty() == true, "the workspace AGENTS.md is linted without a tracker entry");
    reply.assert();
    reply.remove();

    // Regression (SPEC-45): a reply cut off at the token limit was parsed as if complete.
    let truncated = crate::test_support::mock_ollama_reply(&mut server, "[]", "length");
    assert!(manager.smart_doctor().is_err_and(|e| e.to_string().contains("cut off at the token limit")) == true);
    truncated.remove();

    let _failure = server.mock("POST", "/api/chat").with_status(500).with_body("model crashed").create();
    assert!(manager.smart_doctor().is_err_and(|e| e.to_string().contains("model crashed")) == true);
    Ok(())
}

#[test]
fn test_parse_smart_issues_finds_the_array_after_prose_and_in_fences() -> anyhow::Result<()>
{
    // Regression (SPEC-45): a bracket in leading prose broke the slice from the first `[` to the last `]`.
    let issue = r#"{"kind": "contradiction", "description": "two rules disagree"}"#;
    let prose = format!("Notes [1] and [2] below.\n[{}]\nDone [ok].", issue);
    assert_eq!(parse_smart_issues(&prose)?.len(), 1);
    let fenced = format!("Here you go:\n```json\n[{}]\n```\nThanks [1].", issue);
    assert_eq!(parse_smart_issues(&fenced)?.len(), 1);
    assert!(parse_smart_issues("```json\nnot json\n```").is_err_and(|e| e.to_string().contains("Failed to parse smart issues JSON")) == true);
    assert_eq!(parse_smart_issues("Nothing found: []")?.len(), 0, "an empty array is a valid answer");
    assert_eq!(parse_smart_issues("```json\n[]")?.len(), 0, "an unclosed fence falls back to the array scan");
    Ok(())
}

/// Absolute path of `relative` in `manager`'s workspace
fn workspace_file(manager: &TemplateManager, relative: &str) -> PathBuf
{
    manager.workspace.join(relative)
}
