use super::*;

#[test]
fn test_resolve_mission_content_inline()
{
    let result = resolve_mission_content("Build a CLI tool").unwrap();
    assert_eq!(result, "Build a CLI tool");
}

#[test]
fn test_resolve_mission_content_from_file()
{
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("mission.md");
    fs::write(&file, "# My Mission\nBuild great software.\n").unwrap();

    let result = resolve_mission_content(&format!("@{}", file.display())).unwrap();
    assert!(result.contains("My Mission") == true);
}

#[test]
fn test_resolve_mission_content_missing_file()
{
    let result = resolve_mission_content("@/nonexistent/path/mission.md");
    assert!(result.is_err() == true);
    assert!(result.unwrap_err().to_string().contains("Failed to read mission file") == true);
}

#[test]
fn test_resolve_source_returns_default_when_no_args()
{
    let source = resolve_source(None, None);
    assert!(source.uri.is_empty() == false);
}

#[test]
fn test_resolve_source_returns_from_arg()
{
    let source = resolve_source(None, Some("/tmp/my-templates".to_string()));
    assert_eq!(source.uri, "/tmp/my-templates");
    assert!(source.git_ref.is_none() == true && source.path.is_none() == true && source.is_configured == false);
}

#[test]
fn test_resolve_agents_source_returns_default()
{
    let (source, is_configured, _) = resolve_agents_source(None, None);
    assert!(source.is_empty() == false);
    assert!(is_configured == false);
}

#[test]
fn test_resolve_models_source_returns_default()
{
    let (source, is_configured, _) = resolve_models_source(None, None);
    assert!(source.is_empty() == false);
    assert!(is_configured == false);
}

#[test]
fn test_handle_config_list_empty_workspace() -> Result<()>
{
    let _guard = crate::test_support::cwd_test_guard();
    let workspace = tempfile::TempDir::new()?;
    let original = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    let result = handle_config(None, None, vec![], true, None, false);
    let _ = std::env::set_current_dir(&original);
    result
}

#[test]
fn test_handle_config_set_and_get() -> Result<()>
{
    let _guard = crate::test_support::cwd_test_guard();
    let workspace = tempfile::TempDir::new()?;
    let original = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    handle_config(None, None, vec!["merge.provider".into(), "ollama".into()], false, None, false)?;
    let result = handle_config(None, Some("merge.provider".into()), vec![], false, None, false);
    let _ = std::env::set_current_dir(&original);
    result
}

#[test]
fn test_handle_config_delete() -> Result<()>
{
    let _guard = crate::test_support::cwd_test_guard();
    let workspace = tempfile::TempDir::new()?;
    let original = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    handle_config(None, None, vec!["merge.provider".into(), "ollama".into()], false, None, false)?;
    let result = handle_config(None, None, vec![], false, Some("merge.provider".into()), false);
    let _ = std::env::set_current_dir(&original);
    result
}

#[test]
fn test_handle_config_global_list() -> Result<()>
{
    let global = tempfile::TempDir::new()?;
    handle_config(Some(global.path()), None, vec![], true, None, true)?;
    Ok(())
}

/// Template manager on an empty temp cache directory
fn temp_manager(dir: &tempfile::TempDir) -> TemplateManager
{
    TemplateManager { config_dir: dir.path().join("cache"), global_dir: None }
}

#[test]
fn test_run_with_manager_parse_error_returns_clap_exit_code()
{
    let code = run_with_manager(["slopctl", "nonsense"], || -> Result<TemplateManager> { panic!("parse errors must not create a manager") });
    assert_eq!(code, ExitCode::from(2));
}

#[test]
fn test_run_with_manager_version_succeeds()
{
    let code = run_with_manager(["slopctl", "--version"], || -> Result<TemplateManager> { panic!("--version must not create a manager") });
    assert_eq!(code, ExitCode::SUCCESS);
}

#[test]
fn test_run_with_manager_reports_manager_failure()
{
    let code = run_with_manager(["slopctl", "status"], || Err(anyhow::anyhow!("no cache directory")));
    assert_eq!(code, ExitCode::FAILURE);
}

#[test]
fn test_run_with_manager_runs_command() -> Result<()>
{
    let _guard = crate::test_support::cwd_test_guard();
    let dir = tempfile::TempDir::new()?;
    std::env::set_current_dir(dir.path())?;

    let code = run_with_manager(["slopctl", "remove", "--purge", "--dry-run"], || Ok(temp_manager(&dir)));
    assert_eq!(code, ExitCode::SUCCESS);
    Ok(())
}

#[test]
fn test_run_with_manager_reports_command_failure() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let code = run_with_manager(["slopctl", "remove"], || Ok(temp_manager(&dir)));
    assert_eq!(code, ExitCode::FAILURE);
    Ok(())
}

#[test]
fn test_report_does_not_repeat_reported_errors()
{
    assert_eq!(report(Err(Reported.into())), ExitCode::FAILURE);
    assert_eq!(report(Ok(())), ExitCode::SUCCESS);
    assert_eq!(Reported.to_string(), "error already reported");
}

#[test]
fn test_run_completions_writes_to_given_writer() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let cli = Cli::try_parse_from(["slopctl", "completions", "bash"])?;
    let mut out: Vec<u8> = Vec::new();
    run(cli, &temp_manager(&dir), &mut crate::test_support::ScriptedPrompt::default(), &mut out)?;
    assert!(String::from_utf8(out)?.contains("slopctl") == true, "the completion script must name the program");
    Ok(())
}
