use super::*;
use crate::test_support::RecordInstallation;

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
        "version: 1\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
         '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n"
    )?;
    std::fs::write(
        config_dir.path().join(crate::model_defaults::MODEL_DEFAULTS_FILE),
        "version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
         default_model: test-ollama-model\n"
    )?;

    let mut tracker = crate::FileTracker::new(workspace.path())?;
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
        "version: 1\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
         '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n"
    )?;
    std::fs::write(
        config_dir.path().join(crate::model_defaults::MODEL_DEFAULTS_FILE),
        "version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
         default_model: test-ollama-model\n"
    )?;

    let mut tracker = crate::FileTracker::new(workspace.path())?;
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
    assert!(parse_smart_issues("no array here").is_err_and(|e| e.to_string().contains("Failed to parse smart issues JSON")) == true);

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
    Ok((dir, manager))
}

#[test]
fn test_smart_doctor_reports_setup_errors() -> anyhow::Result<()>
{
    let server = mockito::Server::new();

    let (_dir, no_catalog) = smart_setup(&server, "ollama")?;
    std::fs::remove_file(no_catalog.config_dir.join(crate::model_defaults::MODEL_DEFAULTS_FILE))?;
    assert!(no_catalog.smart_doctor().is_err_and(|e| e.to_string().contains("slopctl templates --update")) == true);

    let (_dir, unknown) = smart_setup(&server, "bogus")?;
    assert!(unknown.smart_doctor().is_err_and(|e| e.to_string().contains("Unknown provider: bogus")) == true);

    let (_dir, not_in_catalog) = smart_setup(&server, "mistral")?;
    assert!(not_in_catalog.smart_doctor().is_err_and(|e| e.to_string().contains("no default model configured for provider 'mistral'")) == true);
    Ok(())
}

#[test]
fn test_smart_doctor_without_a_provider_reports_the_missing_configuration() -> anyhow::Result<()>
{
    let _env = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let server = mockito::Server::new();
    let (_dir, manager) = smart_setup(&server, "ollama")?;
    std::fs::remove_file(crate::config::Config::get_workspace_path(&manager.workspace))?;

    let saved: Vec<(&str, Option<String>)> =
        ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "MISTRAL_API_KEY"].into_iter().map(|key| (key, std::env::var(key).ok())).collect();
    for (key, _) in &saved
    {
        unsafe { std::env::remove_var(key) };
    }
    let result = manager.smart_doctor();
    for (key, value) in saved
    {
        if let Some(value) = value
        {
            unsafe { std::env::set_var(key, value) };
        }
    }
    assert!(result.is_err() == true, "no configured provider and no API key in the environment");
    Ok(())
}

#[test]
fn test_smart_doctor_reports_workspace_problems() -> anyhow::Result<()>
{
    let server = mockito::Server::new();

    let (_dir, broken_tracker) = smart_setup(&server, "ollama")?;
    crate::test_support::break_tracker(&broken_tracker.workspace);
    assert!(broken_tracker.smart_doctor().is_err() == true, "an unreadable tracker is reported");

    let (_dir, missing) = smart_setup(&server, "ollama")?;
    assert!(missing.smart_doctor().is_err_and(|e| e.to_string().contains("No AGENTS.md found")) == true);

    let (_dir, unreadable) = smart_setup(&server, "ollama")?;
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

    let _failure = server.mock("POST", "/api/chat").with_status(500).with_body("model crashed").create();
    assert!(manager.smart_doctor().is_err_and(|e| e.to_string().contains("model crashed")) == true);
    Ok(())
}
