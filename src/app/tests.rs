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
fn test_resolve_source_returns_default_when_no_args() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = resolve_source(&temp_manager(&dir), None);
    assert!(source.uri.is_empty() == false);
    Ok(())
}

#[test]
fn test_resolve_source_returns_from_arg() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = resolve_source(&temp_manager(&dir), Some("/tmp/my-templates".to_string()));
    assert_eq!(source.uri, "/tmp/my-templates");
    assert!(source.git_ref.is_none() == true && source.path.is_none() == true && source.is_configured == false);
    Ok(())
}

#[test]
fn test_resolve_agents_source_returns_default() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let (source, is_configured, _) = resolve_agents_source(&temp_manager(&dir), None);
    assert!(source.is_empty() == false);
    assert!(is_configured == false);
    Ok(())
}

#[test]
fn test_resolve_models_source_returns_default() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let (source, is_configured, _) = resolve_models_source(&temp_manager(&dir), None);
    assert!(source.is_empty() == false);
    assert!(is_configured == false);
    Ok(())
}

#[test]
fn test_handle_config_list_empty_workspace() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    handle_config(&temp_manager(&dir), None, vec![], true, None, false)
}

#[test]
fn test_handle_config_set_and_get() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    handle_config(&manager, None, vec!["merge.provider".into(), "ollama".into()], false, None, false)?;
    assert!(crate::config::Config::get_workspace_path(&manager.workspace).exists() == true, "--set writes the workspace config");
    handle_config(&manager, Some("merge.provider".into()), vec![], false, None, false)
}

#[test]
fn test_handle_config_delete() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    handle_config(&manager, None, vec!["merge.provider".into(), "ollama".into()], false, None, false)?;
    handle_config(&manager, None, vec![], false, Some("merge.provider".into()), false)?;
    assert!(crate::config::Config::load_workspace(&manager.workspace)?.get("merge.provider").is_none() == true);
    Ok(())
}

#[test]
fn test_handle_config_global_list() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let global = tempfile::TempDir::new()?;
    let manager = TemplateManager { global_dir: Some(global.path().to_path_buf()), ..temp_manager(&dir) };
    handle_config(&manager, None, vec![], true, None, true)
}

/// Template manager on an empty temp cache directory, with the temp directory itself as workspace
fn temp_manager(dir: &tempfile::TempDir) -> TemplateManager
{
    crate::test_support::manager_in(dir.path().join("cache"), dir.path())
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
    let dir = tempfile::TempDir::new()?;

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
