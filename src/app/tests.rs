use super::*;
use crate::agent_defaults::AGENT_DEFAULTS_FILE;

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
fn test_resolve_source_returns_the_starter_archive_with_its_github_fallback() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    let source = resolve_source(&manager, None)?;
    assert_eq!(source.uri, "http://127.0.0.1:1/starter/slopctl-starter.tar.gz", "the archive lives on the manager's site");
    assert_eq!(source.path.as_deref(), Some(starter::TEMPLATES.path));
    assert_eq!(starter::TEMPLATES.uri(&crate::github::GitHub::default()), "https://slopctl.me/starter/slopctl-starter.tar.gz");
    assert_eq!(source.origin, SourceOrigin::Default);
    assert_eq!(source.fallback.as_deref(), Some(starter::TEMPLATES.fallback), "the built-in source falls back to GitHub");
    Ok(())
}

#[test]
fn test_resolve_source_prefers_a_configured_fallback_and_gives_a_configured_uri_none() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    handle_config(&manager, ConfigAction::Set("templates.fallbackUri".into(), "/tmp/fallback".into()), false)?;
    assert_eq!(resolve_source(&manager, None)?.fallback.as_deref(), Some("/tmp/fallback"), "a configured fallback wins");

    handle_config(&manager, ConfigAction::Delete("templates.fallbackUri".into()), false)?;
    handle_config(&manager, ConfigAction::Set("templates.uri".into(), "/tmp/my-templates".into()), false)?;
    let configured = resolve_source(&manager, None)?;
    assert_eq!((configured.origin, configured.fallback), (SourceOrigin::Configured, None), "a configured source gets no built-in fallback");
    Ok(())
}

#[test]
fn test_resolve_source_returns_from_arg() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = resolve_source(&temp_manager(&dir), Some("/tmp/my-templates".to_string()))?;
    assert_eq!(source.uri, "/tmp/my-templates");
    assert!(source.git_ref.is_none() == true && source.path.is_none() == true && source.origin == SourceOrigin::Given);
    Ok(())
}

#[test]
fn test_resolve_defaults_source_returns_the_default() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    let source = resolve_defaults_source(&manager, &AGENTS_COMMAND, None)?;
    assert_eq!((source.uri, source.path.as_deref()), (starter::DEFAULTS.uri(&manager.github), Some(starter::DEFAULTS.path)));
    assert_eq!(source.origin, SourceOrigin::Default);
    assert_eq!(source.fallback.as_deref(), Some(starter::DEFAULTS.fallback));
    Ok(())
}

#[test]
fn test_config_action_from_flags_picks_by_precedence()
{
    let pair = || vec!["agents.fallbackUri".to_string(), "m".to_string()];
    let key = || Some("templates.fallbackUri".to_string());
    assert_eq!(ConfigAction::from_flags(key(), pair(), true, false, key()), ConfigAction::List { all: false }, "--list wins");
    assert_eq!(ConfigAction::from_flags(None, vec![], true, true, None), ConfigAction::List { all: true });
    assert_eq!(ConfigAction::from_flags(key(), pair(), false, false, key()), ConfigAction::Set("agents.fallbackUri".into(), "m".into()), "--set wins over --delete");
    assert_eq!(ConfigAction::from_flags(None, vec![], false, false, Some("agents.fallbackUri".into())), ConfigAction::Delete("agents.fallbackUri".into()));
    assert_eq!(ConfigAction::from_flags(key(), vec![], false, false, None), ConfigAction::Get("templates.fallbackUri".into()));
    assert_eq!(ConfigAction::from_flags(None, vec![], false, false, None), ConfigAction::Help);
}

#[test]
fn test_handle_config_list_empty_workspace() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    handle_config(&temp_manager(&dir), ConfigAction::from_flags(None, vec![], true, false, None), false)
}

#[test]
fn test_handle_config_set_and_get() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    handle_config(&manager, ConfigAction::from_flags(None, vec!["templates.fallbackUri".into(), "ollama".into()], false, false, None), false)?;
    assert!(crate::config::Config::get_workspace_path(&manager.workspace).exists() == true, "--set writes the workspace config");
    handle_config(&manager, ConfigAction::from_flags(Some("templates.fallbackUri".into()), vec![], false, false, None), false)
}

#[test]
fn test_handle_config_delete() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    handle_config(&manager, ConfigAction::from_flags(None, vec!["templates.fallbackUri".into(), "ollama".into()], false, false, None), false)?;
    handle_config(&manager, ConfigAction::from_flags(None, vec![], false, false, Some("templates.fallbackUri".into())), false)?;
    assert!(crate::config::Config::load_workspace(&manager.workspace)?.get("templates.fallbackUri").is_none() == true);
    Ok(())
}

#[test]
fn test_handle_config_global_list() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let global = tempfile::TempDir::new()?;
    let manager = TemplateManager { global_dir: Some(global.path().to_path_buf()), ..temp_manager(&dir) };
    handle_config(&manager, ConfigAction::from_flags(None, vec![], true, false, None), true)
}

/// Command-line arguments as `run_with_manager` takes them
fn args(values: &[&str]) -> Vec<OsString>
{
    values.iter().map(OsString::from).collect()
}

/// Template manager on an empty temp cache directory, with the temp directory itself as workspace
fn temp_manager(dir: &tempfile::TempDir) -> TemplateManager
{
    crate::test_support::manager_in(dir.path().join("cache"), dir.path())
}

/// Like [`temp_manager`], in a directory that is a slopctl workspace (it holds `.slopctl/`)
fn workspace_manager(dir: &tempfile::TempDir) -> Result<TemplateManager>
{
    fs::create_dir_all(TemplateManager::slopctl_dir(dir.path()))?;
    Ok(temp_manager(dir))
}

#[test]
fn test_run_with_manager_parse_error_returns_clap_exit_code()
{
    let code = run_with_manager(args(&["slopctl", "nonsense"]), &|_| -> Result<TemplateManager> { panic!("parse errors must not create a manager") }, crate::test_support::silent_ui());
    assert_eq!(code, ExitCode::from(2));
}

#[test]
fn test_run_with_manager_version_succeeds()
{
    let code = run_with_manager(args(&["slopctl", "--version"]), &|_| -> Result<TemplateManager> { panic!("--version must not create a manager") }, crate::test_support::silent_ui());
    assert_eq!(code, ExitCode::SUCCESS);
}

#[test]
fn test_run_with_manager_reports_manager_failure()
{
    let (ui, captured) = crate::test_support::capturing_ui();
    let code = run_with_manager(args(&["slopctl", "status"]), &|_| Err(anyhow::anyhow!("no cache directory")), ui);
    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(captured.err.text(), "✗ Failed to initialize template manager: no cache directory\n");
}

#[test]
fn test_run_with_manager_runs_command() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let (ui, captured) = crate::test_support::capturing_ui();

    workspace_manager(&dir)?;
    let code = run_with_manager(args(&["slopctl", "remove", "--purge", "--dry-run"]), &|ui| Ok(TemplateManager { ui, ..temp_manager(&dir) }), ui);
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(captured.out.text(), "→ No slopctl files found to purge\n", "the command writes to the sink it was given");
    Ok(())
}

#[test]
fn test_run_with_manager_reports_command_failure() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let code = run_with_manager(args(&["slopctl", "remove"]), &|ui| Ok(TemplateManager { ui, ..temp_manager(&dir) }), crate::test_support::silent_ui());
    assert_eq!(code, ExitCode::FAILURE);
    Ok(())
}

#[test]
fn test_report_does_not_repeat_reported_errors()
{
    let (ui, captured) = crate::test_support::capturing_ui();
    assert_eq!(report(Err(Reported.into()), &ui), ExitCode::FAILURE);
    assert_eq!(report(Ok(()), &ui), ExitCode::SUCCESS);
    assert_eq!(Reported.to_string(), "error already reported");
    assert!(captured.err.raw().is_empty() == true && captured.out.raw().is_empty() == true);
}

#[test]
fn test_report_prints_unreported_errors_to_stderr()
{
    let (ui, captured) = crate::test_support::capturing_ui();
    assert_eq!(report(Err(anyhow::anyhow!("boom")), &ui), ExitCode::FAILURE);
    assert_eq!(captured.err.text(), "✗ boom\n");
    assert!(captured.out.raw().is_empty() == true);
}

#[test]
fn test_usage_error_hints_go_to_stderr() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let captured = crate::test_support::capture(&mut manager);

    let result = run_args(&manager, &["init"]);
    assert!(result.is_err_and(|e| e.is::<Reported>() == true) == true);
    assert_eq!(
        captured.err.text(),
        "✗ Must specify at least one of --lang or --agent\n→ Examples: slopctl init --lang <language>\n→          slopctl init --agent <agent>\n→          slopctl init --lang \
         <language> --agent <agent>\n"
    );
    assert!(captured.out.raw().is_empty() == true);
    Ok(())
}

#[test]
fn test_completions_write_to_the_ui_stdout() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let captured = crate::test_support::capture(&mut manager);
    run_args(&manager, &["completions", "bash"])?;
    assert!(captured.out.text().contains("slopctl") == true, "the completion script must name the program");
    Ok(())
}

// -- commands through `run` --

const AGENT_DEFAULTS: &str = "version: 2\nagents:\n  - name: bogus\n    markers: [.bogus]\n    prompt_dir: $workspace/.bogus/prompts\n    skill_dir: $workspace/.bogus/skills\n    \
                              reads_cross_client_skills: false\n";
/// A local template source with a minimal catalog; agent defaults only when `with_defaults`
fn catalog_source(with_defaults: bool) -> Result<tempfile::TempDir>
{
    let dir = tempfile::TempDir::new()?;
    fs::write(dir.path().join("templates.yml"), "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\nlanguages:\n  Rust++:\n    files: []\n")?;
    fs::write(dir.path().join("AGENTS.md"), "# Project\n")?;
    if with_defaults == true
    {
        fs::write(dir.path().join(AGENT_DEFAULTS_FILE), AGENT_DEFAULTS)?;
    }
    Ok(dir)
}

/// Runs `slopctl <args>` against `manager`, answering prompts with `answers`
fn run_args(manager: &TemplateManager, args: &[&str]) -> Result<()>
{
    let cli = Cli::try_parse_from(std::iter::once("slopctl").chain(args.iter().copied()))?;
    run(cli, manager, &mut crate::test_support::ScriptedPrompt::answering(&[true]))
}

fn path_arg(dir: &tempfile::TempDir) -> String
{
    dir.path().to_string_lossy().into_owned()
}

#[test]
fn test_catalog_commands_need_an_action_and_from_needs_update_or_verify() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    for command in ["templates", "agents"]
    {
        assert!(run_args(&manager, &[command]).is_err_and(|e| e.is::<Reported>()) == true);
        assert!(run_args(&manager, &[command, "--list", "--from", "/elsewhere"]).is_err_and(|e| e.is::<Reported>()) == true);
    }
    assert!(run_args(&manager, &["init"]).is_err_and(|e| e.is::<Reported>()) == true);
    Ok(())
}

#[test]
fn test_templates_update_verify_and_list_from_a_local_source() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let captured = crate::test_support::capture(&mut manager);
    let source = catalog_source(true)?;
    let from = path_arg(&source);

    run_args(&manager, &["templates", "--update", "--dry-run", "--from", &from])?;
    assert!(manager.has_global_templates() == false, "a dry run downloads nothing");
    assert!(captured.out.take().ends_with(&format!("\n✓ {}\n", crate::ui::DRY_RUN_COMPLETE)) == true);
    run_args(&manager, &["templates", "--update", "--verify", "--list", "--from", &from])?;
    assert!(manager.config_dir.join(AGENT_DEFAULTS_FILE).is_file() == true);
    let output = captured.out.take();
    assert!(output.contains("✓ Copied 3 template files\n") == true && output.contains("✓ All checks passed\n") == true, "{}", output);
    run_args(&manager, &["templates", "--verify", "--from", &dir.path().join("missing").to_string_lossy()])?;
    fs::write(manager.config_dir.join("templates.yml"), "version: [broken")?;
    assert!(run_args(&manager, &["templates", "--verify", "--from", &from]).is_err() == true, "a broken cache fails verification");
    assert!(run_args(&manager, &["templates", "--list"]).is_err() == true);
    Ok(())
}

#[test]
fn test_templates_update_uses_configured_sources_fallbacks_and_bootstraps_defaults() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    let source = catalog_source(false)?;
    let defaults = catalog_source(true)?;
    for (key, value) in [
        ("templates.uri", dir.path().join("missing").to_string_lossy().into_owned()),
        ("templates.fallbackUri", path_arg(&source)),
        ("agents.uri", dir.path().join("missing").to_string_lossy().into_owned()),
        ("agents.fallbackUri", path_arg(&defaults))
    ]
    {
        run_args(&manager, &["config", "--set", key, &value])?;
    }

    run_args(&manager, &["templates", "--update", "--dry-run"])?;
    run_args(&manager, &["templates", "--update"])?;
    assert!(manager.has_global_templates() == true);
    assert!(manager.config_dir.join(AGENT_DEFAULTS_FILE).is_file() == true, "the agent defaults come from the fallback");
    Ok(())
}

#[test]
fn test_templates_update_falls_back_to_the_starter_on_github_when_the_site_fails() -> Result<()>
{
    let mut server = mockito::Server::new();
    let site = server.mock("GET", "/starter/slopctl-starter.tar.gz").with_status(500).expect(2).create();
    let templates: &[u8] = b"version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\nlanguages: {}\n";
    let repo = crate::test_support::tarball(&[("owner-repo-deadbeef/starter/templates/templates.yml", templates), ("owner-repo-deadbeef/starter/templates/AGENTS.md", b"# Project\n")]);
    server.mock("GET", "/repos/heikopanjas/slopctl/tarball/main").with_body(repo).create();
    server.mock("GET", "/heikopanjas/slopctl/main/starter/defaults/agent-defaults.yml").with_body(AGENT_DEFAULTS).create();
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    manager.github = crate::test_support::mock_github(&server);
    let captured = crate::test_support::capture(&mut manager);

    run_args(&manager, &["templates", "--update"])?;
    site.assert();
    assert!(manager.has_global_templates() == true);
    assert_eq!(fs::read_to_string(manager.config_dir.join(AGENT_DEFAULTS_FILE))?, AGENT_DEFAULTS);
    assert!(captured.out.text().contains("Trying fallback source: https://github.com/heikopanjas/slopctl/tree/main/starter/templates") == true);
    Ok(())
}

#[test]
fn test_templates_update_reports_sources_that_all_fail() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    let missing = dir.path().join("missing").to_string_lossy().into_owned();
    assert!(run_args(&manager, &["templates", "--update", "--from", &missing]).is_err() == true, "no fallback is configured");

    // The catalog downloads, but neither defaults catalog can be fetched offline
    let source = catalog_source(false)?;
    assert!(run_args(&manager, &["templates", "--update", "--from", &path_arg(&source)]).is_err_and(|e| e.to_string().contains("agent-defaults.yml")) == true);

    fs::create_dir_all(manager.workspace.join(".slopctl"))?;
    fs::write(manager.workspace.join(".slopctl/config.yml"), "templates: [broken")?;
    assert!(run_args(&manager, &["templates", "--update", "--dry-run", "--from", &path_arg(&source)]).is_err() == true);
    Ok(())
}

#[test]
fn test_defaults_commands_update_verify_list_and_fall_back() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    let defaults = catalog_source(true)?;
    let from = path_arg(&defaults);
    let missing = dir.path().join("missing").to_string_lossy().into_owned();

    run_args(&manager, &["agents", "--update", "--dry-run", "--from", &from])?;
    assert!(run_args(&manager, &["agents", "--update", "--from", &missing]).is_err() == true, "no fallback is configured");
    run_args(&manager, &["agents", "--update", "--verify", "--list", "--from", &from])?;
    // Regression (SPEC-08): an unreachable source failed here but only warned in templates --verify.
    run_args(&manager, &["agents", "--verify", "--from", &missing])?;
    assert!(run_args(&manager, &["agents", "--verify", "--strict", "--from", &missing]).is_err() == true);

    run_args(&manager, &["config", "--set", "agents.uri", &missing])?;
    run_args(&manager, &["config", "--set", "agents.fallbackUri", &from])?;
    run_args(&manager, &["agents", "--update", "--dry-run"])?;
    run_args(&manager, &["agents", "--update"])?;

    fs::write(manager.config_dir.join(AGENT_DEFAULTS_FILE), "agents: [broken")?;
    assert!(run_args(&manager, &["agents", "--list"]).is_err() == true);
    Ok(())
}

#[test]
fn test_init_downloads_missing_templates_and_installs() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let source = catalog_source(true)?;

    // Regression (SPEC-29): without a cache the dry run exited 0 with nothing to show.
    let preview = run_args(&manager, &["init", "--lang", "Rust++", "--dry-run"]);
    assert!(preview.is_err_and(|e| e.to_string().contains("No template cache to preview against")) == true);
    assert!(manager.has_global_templates() == false);
    assert!(run_args(&manager, &["init", "--agent", "bogus"]).is_err() == true, "the default source is offline");

    run_args(&manager, &["config", "--set", "templates.uri", &path_arg(&source)])?;
    let captured = crate::test_support::capture(&mut manager);
    run_args(&manager, &["init", "--agent", "bogus", "--lang", "Rust++"])?;
    assert!(manager.workspace.join("AGENTS.md").is_file() == true);
    let output = captured.out.take();
    assert!(output.contains("→ Installing Rust++ with bogus\n") == true && output.contains("✓ Templates updated successfully\n") == true, "{}", output);
    run_args(&manager, &["init", "--lang", "Rust++", "--force", "--dry-run"])?;

    let mission = dir.path().join("mission.md");
    fs::write(&mission, "Ship it.\n")?;
    run_args(&manager, &["init", "--agent", "bogus", "--force", "--mission", &format!("@{}", mission.display())])?;
    assert!(run_args(&manager, &["init", "--agent", "bogus", "--mission", "@/nonexistent/mission.md"]).is_err() == true);
    Ok(())
}

#[test]
fn test_init_reports_defaults_it_cannot_bootstrap() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    let without_agents = catalog_source(false)?;

    run_args(&manager, &["config", "--set", "templates.uri", &path_arg(&without_agents)])?;
    assert!(run_args(&manager, &["init", "--agent", "bogus"]).is_err_and(|e| e.to_string().contains("agent defaults")) == true);
    Ok(())
}

#[test]
fn test_retired_commands_name_what_replaces_them() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    for (args, replacement) in [
        (&["merge"][..], "'slopctl update' keeps AGENTS.md sections"),
        (&["merge", "--lang", "Rust++", "--dry-run"][..], "'slopctl diff' shows the template changes"),
        (&["models", "--list"][..], "no longer calls an LLM"),
        (&["doctor", "--smart"][..], "'slopctl doctor' runs the other checks")
    ]
    {
        let result = run_args(&manager, args);
        assert!(result.is_err_and(|e| e.to_string().contains("was retired in v27.0.0") && e.to_string().contains(replacement)) == true, "{args:?}");
    }
    Ok(())
}

#[test]
fn test_retired_config_sections_warn_and_are_dropped_on_the_next_save() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let global = dir.path().join("global");
    manager.global_dir = Some(global.clone());
    fs::create_dir_all(&global)?;
    fs::write(global.join("config.yml"), "models:\n  uri: /somewhere\n")?;
    let workspace_config = manager.workspace.join(".slopctl/config.yml");
    fs::create_dir_all(manager.workspace.join(".slopctl"))?;
    fs::write(&workspace_config, "merge:\n  provider: ollama\nmission: Ship it.\n")?;
    let captured = crate::test_support::capture(&mut manager);

    run_args(&manager, &["config", "--list"])?;
    let warnings = captured.err.take();
    assert!(warnings.contains("The 'models' section of the global configuration is ignored: it was retired in v27.0.0") == true, "{warnings}");
    assert!(warnings.contains("The 'merge' section of the workspace configuration is ignored") == true && warnings.contains("from v28.0.0 it is an error") == true);
    assert!(captured.out.take().contains("merge") == false, "config --list leaves retired keys out");

    run_args(&manager, &["config", "--set", "agents.ref", "v1"])?;
    let saved = fs::read_to_string(&workspace_config)?;
    assert!(saved.contains("merge") == false && saved.contains("mission: Ship it.") == true, "{saved}");

    // A broken file is left to the command that reads it.
    fs::write(&workspace_config, "templates: [broken")?;
    assert!(run_args(&manager, &["config", "--list"]).is_err() == true);
    Ok(())
}

#[test]
fn test_workspace_commands_run_through_the_cli() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let source = catalog_source(true)?;
    run_args(&manager, &["templates", "--update", "--from", &path_arg(&source)])?;
    run_args(&manager, &["init", "--agent", "bogus", "--lang", "Rust++"])?;
    let captured = crate::test_support::capture(&mut manager);

    run_args(&manager, &["status", "--verbose"])?;
    assert!(captured.out.take().starts_with("slopctl status\n") == true);
    run_args(&manager, &["doctor"])?;
    assert_eq!(captured.out.take(), "✓ No issues found\n");
    run_args(&manager, &["update", "--dry-run"])?;
    // An unedited AGENTS.md is checked like every other file (SPEC-52).
    assert_eq!(captured.out.take(), "✓ Workspace is up to date (1 file checked)\n");
    run_args(&manager, &["diff", "--name-only"])?;
    assert_eq!(captured.out.take(), "✓ No template changes to review; 'slopctl diff --all' also shows your own edits\n");
    run_args(&manager, &["diff", "--all"])?;
    assert_eq!(captured.out.take(), "✓ No differences: the workspace matches the templates\n");
    run_args(&manager, &["resolve", "--dry-run"])?;
    assert_eq!(captured.out.take(), "✓ Nothing to resolve: no template changes wait for review\n");
    run_args(&manager, &["update", "--file", ".gitignore", "--lang", "Rust++"]).ok();

    assert!(run_args(&manager, &["remove", "--all", "--lang", "Rust++"]).is_err_and(|e| e.to_string().contains("together with --all")) == true);
    run_args(&manager, &["remove", "--source", "baseline", "--dry-run"])?;
    run_args(&manager, &["remove", "--agent", "bogus", "--force"])?;
    // Regression (SPEC-41): --force skipped the prompt, so nothing purged without deleting customizations.
    let cli = Cli::try_parse_from(["slopctl", "remove", "--purge", "--yes"])?;
    let mut never = crate::test_support::ScriptedPrompt::default();
    run(cli, &manager, &mut never)?;
    assert!(never.questions.is_empty() == true, "--yes answers the prompt itself");
    run_args(&manager, &["remove", "--purge", "--force"])?;
    Ok(())
}

#[test]
fn test_config_command_lists_sets_gets_and_deletes_in_both_scopes() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let global = tempfile::TempDir::new()?;
    let manager = TemplateManager { global_dir: Some(global.path().to_path_buf()), ..temp_manager(&dir) };

    run_args(&manager, &["config"])?;
    run_args(&manager, &["config", "--list"])?;
    run_args(&manager, &["config", "--global", "--list"])?;
    run_args(&manager, &["config", "templates.fallbackUri"])?;
    run_args(&manager, &["config", "--global", "templates.fallbackUri"])?;

    run_args(&manager, &["config", "--global", "--set", "templates.fallbackUri", "ollama"])?;
    run_args(&manager, &["config", "--set", "agents.fallbackUri", "test-model"])?;
    run_args(&manager, &["config", "--list"])?;
    run_args(&manager, &["config", "--global", "--list"])?;
    run_args(&manager, &["config", "--global", "templates.fallbackUri"])?;
    run_args(&manager, &["config", "templates.fallbackUri"])?;
    assert!(run_args(&manager, &["config", "--set", "no.such.key", "x"]).is_err() == true);

    // A key set only in the other scope gets a hint
    run_args(&manager, &["config", "--delete", "templates.fallbackUri"])?;
    run_args(&manager, &["config", "--global", "--delete", "agents.fallbackUri"])?;
    run_args(&manager, &["config", "--delete", "agents.temperature"])?;
    run_args(&manager, &["config", "--delete", "agents.fallbackUri"])?;
    run_args(&manager, &["config", "--global", "--delete", "templates.fallbackUri"])?;
    assert_eq!(Config::load_global(global.path())?.get("templates.fallbackUri"), None);
    assert_eq!(Config::load_workspace(&manager.workspace)?.get("agents.fallbackUri"), None);
    run_args(&manager, &["config", "--delete", "no.such.key"])?;
    Ok(())
}

#[test]
fn test_config_command_needs_a_global_dir_for_global_and_reports_broken_files() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    run_args(&manager, &["config"])?;
    assert!(run_args(&manager, &["config", "--global", "--list"]).is_err_and(|e| e.to_string().contains("global config directory")) == true);

    fs::create_dir_all(manager.workspace.join(".slopctl"))?;
    fs::write(manager.workspace.join(".slopctl/config.yml"), "merge: [broken")?;
    for args in [vec!["config", "--list"], vec!["config", "templates.fallbackUri"], vec!["config", "--delete", "templates.fallbackUri"]]
    {
        assert!(run_args(&manager, &args).is_err() == true, "{:?}", args);
    }

    let global = tempfile::TempDir::new()?;
    let global_manager = TemplateManager { global_dir: Some(global.path().to_path_buf()), ..temp_manager(&tempfile::TempDir::new()?) };
    fs::write(Config::global_path_in(global.path()), "merge: [broken")?;
    for args in [vec!["config", "--global", "--list"], vec!["config", "--global", "templates.fallbackUri"], vec!["config", "--delete", "templates.fallbackUri"]]
    {
        assert!(run_args(&global_manager, &args).is_err() == true, "{:?}", args);
    }
    Ok(())
}

#[test]
fn test_remove_command_needs_a_target_and_accepts_each_kind() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = workspace_manager(&dir)?;
    assert!(run_args(&manager, &["remove"]).is_err_and(|e| e.to_string().contains("Must specify")) == true);
    assert!(run_args(&manager, &["remove", "--all", "--agent", "bogus"]).is_err_and(|e| e.to_string().contains("together with --all")) == true);
    for args in [vec!["remove", "--all", "--dry-run"], vec!["remove", "--agent", "bogus", "--dry-run"], vec!["remove", "--lang", "Rust++", "--dry-run"]]
    {
        run_args(&manager, &args)?;
    }
    Ok(())
}

#[test]
fn test_template_source_display_names_ref_and_path() -> Result<()>
{
    let source = SourceChoice {
        uri:      "git@host:org/repo.git".into(),
        git_ref:  Some("develop".into()),
        path:     Some("templates".into()),
        origin:   SourceOrigin::Configured,
        fallback: None
    };
    assert_eq!(source.display(), "git@host:org/repo.git (path: templates, ref: develop)");
    Ok(())
}

#[test]
fn test_update_command_refreshes_selected_skills() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let manager = workspace_manager(&dir)?;
    let source = catalog_source(true)?;
    run_args(&manager, &["templates", "--update", "--from", &path_arg(&source)])?;
    assert!(run_args(&manager, &["update", "--skill", "ghost"]).is_err_and(|e| e.to_string().contains("No template match")) == true);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_config_delete_reports_a_config_it_cannot_save() -> Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    run_args(&manager, &["config", "--set", "templates.fallbackUri", "ollama"])?;
    let config = Config::get_workspace_path(&manager.workspace);
    fs::set_permissions(&config, fs::Permissions::from_mode(0o444))?;

    let result = run_args(&manager, &["config", "--delete", "templates.fallbackUri"]);
    fs::set_permissions(&config, fs::Permissions::from_mode(0o644))?;
    assert!(result.is_err() == true);
    Ok(())
}

#[test]
fn test_a_broken_config_file_stops_every_source_resolution() -> Result<()>
{
    // Regression (SPEC-01): the parse error was swallowed and the default sources were used.
    let dir = tempfile::TempDir::new()?;
    std::fs::create_dir_all(dir.path().join(".slopctl"))?;
    std::fs::write(dir.path().join(".slopctl/config.yml"), "templates: [broken")?;
    let manager = temp_manager(&dir);
    let names_the_file = |e: anyhow::Error| e.to_string().starts_with("Invalid configuration file ") && e.to_string().contains("config.yml");

    assert!(resolve_source(&manager, None).is_err_and(names_the_file) == true);
    assert!(resolve_defaults_source(&manager, &AGENTS_COMMAND, None).is_err_and(names_the_file) == true);
    assert!(refresh_defaults(&manager, &AGENTS_COMMAND, true).is_err_and(names_the_file) == true);
    assert!(run_init(&manager, Some("Rust++"), None, None, false, false).is_err_and(names_the_file) == true, "init bootstrapping the templates");
    Ok(())
}

#[test]
fn test_templates_update_dry_run_reports_invalid_layers() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    std::fs::create_dir_all(dir.path().join(".slopctl"))?;
    std::fs::write(dir.path().join(".slopctl/config.yml"), "templates:\n  layers:\n    - id: 'Not An Id'\n      uri: /tmp/layer\n")?;
    let actions = CatalogActions { update: true, list: false, verify: false, strict: false, dry_run: true };
    assert!(run_templates(&temp_manager(&dir), actions, None).is_err() == true);
    Ok(())
}

#[test]
fn test_config_set_checks_values_before_storing_them() -> Result<()>
{
    // SPEC-02: values used to be stored unchecked and failed only later.
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let global = dir.path().join("global");
    manager.global_dir = Some(global.clone());
    let set = |manager: &TemplateManager, key: &str, value: &str, global: bool| {
        handle_config(manager, ConfigAction::from_flags(None, vec![key.into(), value.into()], false, false, None), global)
    };

    // Regression (SPEC-07): agents and models sources could not be git URLs.
    set(&manager, "agents.uri", "git@github.com:user/agents.git", false)?;
    set(&manager, "agents.ref", "v2", false)?;

    set(&manager, "templates.layers.fake-layer.uri", "/tmp/fake-layer", true)?;
    let duplicate = set(&manager, "templates.layers.fake-layer.uri", "/tmp/other", false);
    assert!(duplicate.is_err_and(|e| e.to_string().contains("already defined in the other configuration scope")) == true);
    set(&manager, "templates.layers.bogus-layer.uri", "/tmp/bogus-layer", false)?;
    assert!(set(&manager, "templates.layers.bogus-layer.uri", "/tmp/again", true).is_err() == true, "the other direction too");

    // Keys of the sections retired in v27.0.0 name the retirement instead of being unknown.
    let retired = set(&manager, "merge.provider", "ollama", false);
    assert!(retired.is_err_and(|e| e.to_string().contains("'merge.provider' belongs to the 'merge' section, which was retired in v27.0.0")) == true);
    Ok(())
}

#[test]
fn test_config_list_marks_values_that_have_no_effect() -> Result<()>
{
    // SPEC-02: templates.ref counts only in the scope that sets templates.uri.
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    manager.global_dir = Some(dir.path().join("global"));
    let set = |manager: &TemplateManager, key: &str, value: &str, global: bool| {
        handle_config(manager, ConfigAction::from_flags(None, vec![key.into(), value.into()], false, false, None), global)
    };
    set(&manager, "templates.uri", "https://example.invalid/templates.git", true)?;
    set(&manager, "templates.ref", "main", false)?;
    set(&manager, "agents.path", "defaults", false)?;
    set(&manager, "mission", "Build it", false)?;
    let captured = crate::test_support::capture(&mut manager);

    handle_config(&manager, ConfigAction::from_flags(None, vec![], true, false, None), false)?;

    let out = captured.out.text();
    assert!(out.contains("templates.ref = main [workspace] (inactive: templates.uri is set in another scope or not at all)") == true, "{}", out);
    assert!(out.contains("agents.path = defaults [workspace] (inactive: agents.uri is set in another scope or not at all)") == true, "{}", out);
    assert!(out.contains("mission = Build it [workspace]\n") == true, "a key without a source is never inactive: {}", out);
    assert!(out.contains("templates.uri = https://example.invalid/templates.git [global]\n") == true, "{}", out);
    Ok(())
}

#[test]
fn test_config_list_all_shows_unset_keys_next_to_set_ones() -> Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    manager.global_dir = Some(dir.path().join("global"));
    run_args(&manager, &["config", "--global", "--set", "templates.layers.fake-layer.uri", "/tmp/fake-layer"])?;
    run_args(&manager, &["config", "--set", "agents.fallbackUri", "test-model"])?;
    let captured = crate::test_support::capture(&mut manager);

    run_args(&manager, &["config", "--list"])?;
    let out = captured.out.take();
    assert!(out.contains("templates.fallbackUri") == false, "plain --list shows set keys only: {}", out);

    run_args(&manager, &["config", "--list", "--all"])?;
    let out = captured.out.take();
    assert!(out.contains("agents.fallbackUri = test-model [workspace]\n") == true, "{}", out);
    assert!(out.contains("templates.layers.fake-layer.uri = /tmp/fake-layer [global]\n") == true, "{}", out);
    for key in ["templates.fallbackUri", "mission", "templates.uri", "templates.layers.fake-layer.ref"]
    {
        assert!(out.contains(&format!("{} = (not set)\n", key)) == true, "{}: {}", key, out);
    }

    run_args(&manager, &["config", "--global", "--list", "-a"])?;
    let out = captured.out.take();
    assert!(out.contains("templates.layers.fake-layer.uri = /tmp/fake-layer\n") == true, "{}", out);
    assert!(out.contains("agents.fallbackUri = (not set)\n") == true, "the workspace value is not part of the global view: {}", out);
    Ok(())
}

#[test]
fn test_workspace_commands_refuse_a_directory_that_is_no_workspace() -> Result<()>
{
    // Regression (SPEC-50): run outside a workspace, these worked on, or created, a .slopctl/ there.
    let dir = tempfile::TempDir::new()?;
    let manager = temp_manager(&dir);
    for args in [vec!["update"], vec!["diff"], vec!["remove", "--all", "--dry-run"], vec!["doctor"]]
    {
        assert!(run_args(&manager, &args).is_err_and(|e| e.to_string().contains("is not a slopctl workspace")) == true, "{:?}", args);
    }
    let mut status = temp_manager(&dir);
    let captured = crate::test_support::capture(&mut status);
    run_args(&status, &["status"])?;
    assert!(captured.out.text().contains("No slopctl workspace here or above") == true, "status still runs and says so");
    assert!(TemplateManager::slopctl_dir(dir.path()).exists() == false, "nothing created a workspace");

    // An entry in the legacy global tracker still counts, so it can be migrated.
    fs::create_dir_all(&manager.config_dir)?;
    fs::write(crate::file_tracker::legacy_tracker_path(&manager.config_dir), "{}")?;
    run_args(&manager, &["doctor"])?;
    Ok(())
}

#[test]
fn test_templates_update_refreshes_the_defaults_catalogs_by_precedence() -> Result<()>
{
    // Regression (SPEC-07): the defaults catalogs were only fetched when missing, and a baseline's
    // own agent-defaults.yml replaced the one from agents.uri.
    let dir = tempfile::TempDir::new()?;
    let mut manager = temp_manager(&dir);
    let captured = crate::test_support::capture(&mut manager);
    let shipping = catalog_source(true)?;
    run_args(&manager, &["templates", "--update", "--from", &path_arg(&shipping)])?;
    let agents_manifest = || crate::template_layer::SourceManifest::read_file(&manager.config_dir.join(AGENTS_COMMAND.catalog.manifest));
    assert_eq!(agents_manifest()?.map(|manifest| manifest.uri), Some(path_arg(&shipping)), "the baseline's own file is used and recorded");

    // agents --update without config takes the baseline's file from the baseline's source.
    run_args(&manager, &["agents", "--update"])?;
    assert!(captured.out.take().contains("Using the agent defaults the template catalog ships") == true);

    // A configured agents.uri wins over the baseline's own file.
    let own = catalog_source(true)?;
    fs::write(own.path().join(AGENT_DEFAULTS_FILE), AGENT_DEFAULTS.replace("version: 2", "version: 2\n# own"))?;
    run_args(&manager, &["config", "--set", "agents.uri", &path_arg(&own)])?;
    run_args(&manager, &["templates", "--update", "--from", &path_arg(&shipping)])?;
    assert!(fs::read_to_string(manager.config_dir.join(AGENT_DEFAULTS_FILE))?.contains("# own") == true);

    // A failing refresh keeps the cached copy with a warning.
    run_args(&manager, &["config", "--set", "agents.uri", &dir.path().join("missing").to_string_lossy()])?;
    run_args(&manager, &["templates", "--update", "--from", &path_arg(&shipping)])?;
    assert!(captured.err.text().contains("keeping the cached copy") == true || captured.out.text().contains("keeping the cached copy") == true);
    assert!(fs::read_to_string(manager.config_dir.join(AGENT_DEFAULTS_FILE))?.contains("# own") == true);

    // --verify without --from compares with the recorded source.
    run_args(&manager, &["templates", "--verify"])?;
    Ok(())
}
