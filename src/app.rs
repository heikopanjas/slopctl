//! Command-line entry point: parses arguments, runs a command, and reports the outcome

use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    process::ExitCode
};

use clap::Parser;
use clap_complete::generate;
use owo_colors::OwoColorize;

use crate::{
    CatalogSource, Config, EffectiveConfig, MergeOptions, Result, TemplateManager, UpdateOptions,
    agent_defaults::AGENT_DEFAULTS_FILE,
    cli::{Cli, Commands},
    model_defaults::MODEL_DEFAULTS_FILE,
    utils::{LinePrompt, Prompt}
};

/// Default template source URL (V5 templates - agents.md standard)
const DEFAULT_SOURCE_URL: &str = "https://github.com/heikopanjas/slopctl-starter/tree/develop/templates";

/// Default agent defaults source URL
const DEFAULT_AGENTS_SOURCE_URL: &str = "https://github.com/heikopanjas/slopctl-starter/tree/develop/defaults";

/// Default model defaults source URL
const DEFAULT_MODELS_SOURCE_URL: &str = "https://github.com/heikopanjas/slopctl-starter/tree/develop/defaults";

/// Baseline template source resolved from the CLI, config, or default
struct TemplateSource
{
    uri:           String,
    git_ref:       Option<String>,
    path:          Option<String>,
    is_configured: bool,
    fallback:      Option<String>
}

impl TemplateSource
{
    fn catalog(&self) -> CatalogSource<'_>
    {
        CatalogSource { uri: &self.uri, git_ref: self.git_ref.as_deref(), path: self.path.as_deref(), expected_id: None }
    }

    /// Source for display, e.g. `git@host:org/repo.git (path: templates, ref: develop)`
    fn display(&self) -> String
    {
        let details: Vec<String> = [self.path.as_ref().map(|path| format!("path: {}", path)), self.git_ref.as_ref().map(|git_ref| format!("ref: {}", git_ref))]
            .into_iter()
            .flatten()
            .collect();
        if details.is_empty() == true
        {
            self.uri.clone()
        }
        else
        {
            format!("{} ({})", self.uri, details.join(", "))
        }
    }
}

/// Resolves the baseline template source from CLI argument, config, or default
///
/// Priority: CLI `from` argument > effective config `templates.uri` (with `templates.ref` and
/// `templates.path` from the same scope) > default URL. The fallback is `templates.fallbackUri`.
fn resolve_source(manager: &TemplateManager, from: Option<String>) -> TemplateSource
{
    let effective = EffectiveConfig::load(manager.global_dir.as_deref(), &manager.workspace).ok();
    let fallback = effective.as_ref().and_then(|c| c.get("templates.fallbackUri"));

    if let Some(uri) = from
    {
        return TemplateSource { uri, git_ref: None, path: None, is_configured: false, fallback };
    }
    match effective.as_ref().and_then(EffectiveConfig::baseline_source)
    {
        | Some(baseline) => TemplateSource { uri: baseline.uri, git_ref: baseline.git_ref, path: baseline.path, is_configured: true, fallback },
        | None => TemplateSource { uri: DEFAULT_SOURCE_URL.to_string(), git_ref: None, path: None, is_configured: false, fallback }
    }
}

/// Downloads or copies templates with automatic fallback
///
/// Tries the primary source first. If it fails and a fallback is configured,
/// retries with the fallback source.
///
/// # Arguments
///
/// * `manager` - Template manager to use for download/copy
/// * `source` - Primary source (with `ref`/`path`) and optional fallback URL or path
///
/// # Errors
///
/// Returns an error if both primary and fallback sources fail
fn download_with_fallback(manager: &TemplateManager, source: &TemplateSource) -> Result<()>
{
    match manager.download_or_copy_templates_from(&source.catalog())
    {
        | Ok(()) => Ok(()),
        | Err(e) =>
        {
            if let Some(fallback_url) = &source.fallback
            {
                println!("{} Primary source failed: {}", "!".yellow(), e);
                println!("{} Trying fallback source: {}", "→".blue(), fallback_url.yellow());
                manager.download_or_copy_templates(fallback_url)
            }
            else
            {
                Err(e)
            }
        }
    }
}

/// A defaults catalog with its own `--update`/`--verify`/`--list` command (`agents`, `models`)
struct DefaultsCommand
{
    /// Command name, also the config key prefix (`agents.uri`, `agents.fallbackUri`)
    command:     &'static str,
    /// Human-readable name, e.g. `agent defaults`
    label:       &'static str,
    /// Catalog file in the template cache
    file:        &'static str,
    default_uri: &'static str,
    installed:   fn(&TemplateManager) -> bool,
    install:     fn(&TemplateManager, &str) -> Result<()>,
    verify:      fn(&TemplateManager, &str) -> Result<()>,
    list:        fn(&TemplateManager) -> Result<()>
}

const AGENTS_COMMAND: DefaultsCommand = DefaultsCommand {
    command:     "agents",
    label:       "agent defaults",
    file:        AGENT_DEFAULTS_FILE,
    default_uri: DEFAULT_AGENTS_SOURCE_URL,
    installed:   TemplateManager::has_agent_defaults,
    install:     TemplateManager::download_or_copy_agent_defaults,
    verify:      TemplateManager::verify_agents,
    list:        TemplateManager::list_agents
};

const MODELS_COMMAND: DefaultsCommand = DefaultsCommand {
    command:     "models",
    label:       "model defaults",
    file:        MODEL_DEFAULTS_FILE,
    default_uri: DEFAULT_MODELS_SOURCE_URL,
    installed:   TemplateManager::has_model_defaults,
    install:     TemplateManager::download_or_copy_model_defaults,
    verify:      TemplateManager::verify_models,
    list:        TemplateManager::list_models_catalog
};

/// A defaults catalog source resolved from the CLI, config, or default
struct DefaultsSource
{
    uri:           String,
    is_configured: bool,
    fallback:      Option<String>
}

/// Resolves a defaults catalog source: CLI `from` > config `<command>.uri` > default URL
///
/// The fallback is `<command>.fallbackUri`.
fn resolve_defaults_source(manager: &TemplateManager, defaults: &DefaultsCommand, from: Option<String>) -> DefaultsSource
{
    let effective = EffectiveConfig::load(manager.global_dir.as_deref(), &manager.workspace).ok();
    let configured = effective.as_ref().and_then(|c| c.get(&format!("{}.uri", defaults.command)));
    let fallback = effective.as_ref().and_then(|c| c.get(&format!("{}.fallbackUri", defaults.command)));
    match (from, configured)
    {
        | (Some(uri), _) => DefaultsSource { uri, is_configured: false, fallback },
        | (None, Some(uri)) => DefaultsSource { uri, is_configured: true, fallback },
        | (None, None) => DefaultsSource { uri: defaults.default_uri.to_string(), is_configured: false, fallback }
    }
}

/// Installs a defaults catalog from its source, retrying with the fallback when the source fails
///
/// # Errors
///
/// Returns an error if both the primary and the fallback source fail
fn install_defaults_with_fallback(manager: &TemplateManager, defaults: &DefaultsCommand, source: &DefaultsSource) -> Result<()>
{
    (defaults.install)(manager, &source.uri).or_else(|e| match &source.fallback
    {
        | Some(fallback_url) =>
        {
            println!("{} Primary {} source failed: {}", "!".yellow(), defaults.label, e);
            println!("{} Trying fallback source: {}", "→".blue(), fallback_url.yellow());
            (defaults.install)(manager, fallback_url)
        }
        | None => Err(e)
    })
}

/// Installs a missing defaults catalog after a template download
///
/// Tries the configured source, the configured fallback and the default URL in turn.
///
/// # Errors
///
/// Returns an error if every source fails
fn bootstrap_defaults_if_missing(manager: &TemplateManager, defaults: &DefaultsCommand, dry_run: bool) -> Result<()>
{
    require!((defaults.installed)(manager) == false, Ok(()));

    let effective = EffectiveConfig::load(manager.global_dir.as_deref(), &manager.workspace).ok();
    let mut candidates: Vec<String> = ["uri", "fallbackUri"]
        .into_iter()
        .filter_map(|key| effective.as_ref().and_then(|c| c.get(&format!("{}.{}", defaults.command, key))))
        .chain([defaults.default_uri.to_string()])
        .collect();
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|candidate| seen.insert(candidate.clone()) == true);

    if dry_run == true
    {
        println!("{} Missing {}; would bootstrap from {}", "→".blue(), defaults.file.yellow(), candidates.join(", ").yellow());
        return Ok(());
    }

    for source in candidates
    {
        match (defaults.install)(manager, &source)
        {
            | Ok(()) => return Ok(()),
            | Err(e) => println!("{} Could not bootstrap {} from {}: {}", "!".yellow(), defaults.file.yellow(), source.yellow(), e)
        }
    }

    Err(anyhow::anyhow!("Failed to bootstrap {}; run slopctl {} --update", defaults.file, defaults.command))
}

/// Fails with a usage message unless a catalog command was given an action
///
/// # Errors
///
/// Returns an already reported error when no action is given or `--from` lacks `--update`/`--verify`
fn require_catalog_action(command: &str, update: bool, list: bool, verify: bool, from: Option<&String>) -> Result<()>
{
    if update == false && list == false && verify == false
    {
        eprintln!("{} Must specify --update, --list, or --verify", "✗".red());
        eprintln!("{} Examples: slopctl {} --update", "→".blue(), command);
        eprintln!("{}          slopctl {} --list", "→".blue(), command);
        eprintln!("{}          slopctl {} --verify", "→".blue(), command);
        eprintln!("{}          slopctl {} --update --list", "→".blue(), command);
        return Err(Reported.into());
    }
    if from.is_some() == true && update == false && verify == false
    {
        eprintln!("{} --from requires --update or --verify", "✗".red());
        return Err(Reported.into());
    }
    Ok(())
}

/// Runs `slopctl agents` or `slopctl models`: update, then verify, then list, as requested
///
/// # Errors
///
/// Returns an error if a usage check or a requested step fails
fn run_defaults_command(
    manager: &TemplateManager, defaults: &DefaultsCommand, update: bool, list: bool, verify: bool, from: Option<String>, dry_run: bool
) -> Result<()>
{
    require_catalog_action(defaults.command, update, list, verify, from.as_ref())?;
    let source = resolve_defaults_source(manager, defaults, from);

    if update == true
    {
        if source.is_configured == true
        {
            println!("{} Using configured {} source", "→".blue(), defaults.label);
        }
        if dry_run == true
        {
            println!("{} Dry run: would update {} from {}", "→".blue(), defaults.label, source.uri.yellow());
            if let Some(fallback_url) = &source.fallback
            {
                println!("{} Fallback source configured: {}", "→".blue(), fallback_url.yellow());
            }
            println!("{} {} would be downloaded to: {}", "→".blue(), defaults.file, manager.config_dir.join(defaults.file).display().to_string().yellow());
            println!("\n{} Dry run complete. No files were modified.", "✓".green());
        }
        else
        {
            println!("{} Updating {} from {}", "→".blue(), defaults.label, source.uri.yellow());
            install_defaults_with_fallback(manager, defaults, &source)?;
        }
    }
    if verify == true
    {
        (defaults.verify)(manager, &source.uri)?;
    }
    if list == true
    {
        (defaults.list)(manager)?;
    }
    Ok(())
}

/// Resolves mission content from CLI argument
///
/// If the value starts with `@`, reads content from the specified file path.
/// Otherwise, returns the value as-is.
///
/// # Arguments
///
/// * `value` - The mission argument value (inline text or @filepath)
///
/// # Errors
///
/// Returns an error if the file cannot be read
fn resolve_mission_content(value: &str) -> Result<String>
{
    if let Some(file_path) = value.strip_prefix('@')
    {
        // Read content from file
        fs::read_to_string(file_path).map_err(|e| anyhow::anyhow!("Failed to read mission file '{}': {}", file_path, e))
    }
    else
    {
        // Return inline content as-is
        Ok(value.to_string())
    }
}

/// Handle config command operations
///
/// Without `--global`, writes target the workspace config (`.slopctl/config.yml`)
/// and reads show the merged effective view (workspace wins over global).
/// With `--global`, all operations target the global config only.
fn handle_config(manager: &TemplateManager, key: Option<String>, set: Vec<String>, list: bool, delete: Option<String>, global: bool) -> Result<()>
{
    let cwd = &manager.workspace;
    let global_dir = manager.global_dir.as_deref();
    // `--global` works on the global config only; everything else writes the workspace config.
    let scope_dir = if global == true
    {
        Some(global_dir.ok_or_else(|| anyhow::anyhow!("Could not determine the global config directory"))?)
    }
    else
    {
        None
    };
    let (scope, other_scope, other_hint, listing) = if global == true
    {
        ("global", "workspace", "try without --global", "Global configuration")
    }
    else
    {
        ("workspace", "global", "try --global", "Configuration")
    };
    let load = || match scope_dir
    {
        | Some(dir) => Config::load_global(dir),
        | None => Config::load_workspace(cwd)
    };
    let save = |config: &Config| match scope_dir
    {
        | Some(dir) => config.save_global(dir),
        | None => config.save_workspace(cwd)
    };

    if list == true
    {
        // Without --global the merged view is listed, each value with the scope it comes from.
        let mut entries: Vec<(String, String)> = match scope_dir
        {
            | Some(dir) => Config::load_global(dir)?.list().into_iter().map(|(k, v)| (k, v.yellow().to_string())).collect(),
            | None => EffectiveConfig::load(global_dir, cwd)?
                .list_with_origin()
                .into_iter()
                .map(|(k, (v, origin))| (k, format!("{} {}", v.yellow(), format!("[{}]", origin).dimmed())))
                .collect()
        };
        entries.sort();
        if entries.is_empty() == true
        {
            println!("{} No {} values set", "→".blue(), listing.to_lowercase());
            println!("{} Use 'slopctl config --set <key> <value>' to set a workspace value", "→".blue());
            println!("{} Use 'slopctl config --global --set <key> <value>' to set a global value", "→".blue());
            println!("{} Valid keys: {}", "→".blue(), Config::valid_keys().join(", ").yellow());
        }
        else
        {
            println!("{}", format!("{}:", listing).bold());
            for (k, v) in &entries
            {
                println!("  {} = {}", k.green(), v);
            }
        }
        return Ok(());
    }

    if set.len() == 2
    {
        load().and_then(|mut config| config.set(&set[0], &set[1]).and_then(|()| save(&config)))?;
        println!("{} Set {} = {} {}", "✓".green(), set[0].yellow(), set[1].green(), format!("[{}]", scope).dimmed());
        return Ok(());
    }

    if let Some(delete_key) = delete
    {
        let mut config = load()?;
        if config.get(&delete_key).is_some() == true
        {
            config.unset(&delete_key).and_then(|()| save(&config))?;
            println!("{} Deleted {} {}", "✓".green(), delete_key.yellow(), format!("[{}]", scope).dimmed());
        }
        else if EffectiveConfig::load(global_dir, cwd)?.get(&delete_key).is_some() == true
        {
            println!("{} Key '{}' is not set in {} config; it exists in {} config — {}", "→".blue(), delete_key.yellow(), scope, other_scope, other_hint);
        }
        else
        {
            println!("{} Key '{}' is not set in {} config", "→".blue(), delete_key.yellow(), scope);
        }
        return Ok(());
    }

    if let Some(k) = key
    {
        // Without --global the effective value is shown (workspace over global).
        let value = match scope_dir
        {
            | Some(_) => load()?.get(&k),
            | None => EffectiveConfig::load(global_dir, cwd)?.get(&k)
        };
        match value
        {
            | Some(v) => println!("{}", v),
            | None => println!("{} Key '{}' is not set", "→".blue(), k.yellow())
        }
        return Ok(());
    }

    // No flags or args: show help
    println!("{}", "slopctl config".bold());
    println!();
    println!("Usage:");
    println!("  slopctl config --set <key> <value>    Set a workspace configuration value");
    println!("  slopctl config --global --set <k> <v> Set a global configuration value");
    println!("  slopctl config <key>                  Get effective value (workspace > global)");
    println!("  slopctl config --list                 List effective configuration");
    println!("  slopctl config --global --list        List global configuration only");
    println!("  slopctl config --delete <key>         Delete from workspace configuration");
    println!("  slopctl config --global --delete <k>  Delete from global configuration");
    println!();
    println!("Workspace config: {}", Config::get_workspace_path(cwd).display().to_string().yellow());
    if let Some(dir) = global_dir
    {
        println!("Global config:    {}", Config::global_path_in(dir).display().to_string().yellow());
    }
    println!();
    println!("Valid keys:");
    for key in Config::valid_keys()
    {
        println!("  • {}", key.yellow());
    }
    Ok(())
}

/// Marker for a failure whose message was already printed to stderr
#[derive(Debug)]
struct Reported;

impl std::fmt::Display for Reported
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result
    {
        write!(f, "error already reported")
    }
}

impl std::error::Error for Reported
{
}

/// Parses command-line arguments, runs the command, and reports errors on stderr
///
/// This is the whole program behind `main()`: argument errors and `--help`/`--version`
/// are handled by clap, every other failure is printed once as `✗ <message>`.
///
/// # Arguments
///
/// * `args` - Command-line arguments including the program name
///
/// # Returns
///
/// The process exit code
pub fn run_from_args<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone
{
    run_with_manager(args.into_iter().map(Into::into).collect(), &TemplateManager::new)
}

/// Like `run_from_args`, with the template manager created by `make_manager`
///
/// Not generic, so the command flow compiles once whatever the argument and factory types are.
fn run_with_manager(args: Vec<OsString>, make_manager: &dyn Fn() -> Result<TemplateManager>) -> ExitCode
{
    let cli = match Cli::try_parse_from(args)
    {
        | Ok(cli) => cli,
        | Err(e) =>
        {
            let _ = e.print();
            return ExitCode::from(u8::try_from(e.exit_code()).unwrap_or(1));
        }
    };
    let result = make_manager()
        .map_err(|e| anyhow::anyhow!("Failed to initialize template manager: {}", e))
        .and_then(|manager| run(cli, &manager, &mut LinePrompt::new(Box::new(io::BufReader::new(io::stdin())), Box::new(io::stdout())), &mut io::stdout()));
    report(result)
}

/// Prints a failed command's error unless it was already reported, and maps the outcome to an exit code
fn report(result: Result<()>) -> ExitCode
{
    match result
    {
        | Ok(()) => ExitCode::SUCCESS,
        | Err(e) =>
        {
            if e.is::<Reported>() == false
            {
                eprintln!("{} {}", "✗".red(), e.to_string().red());
            }
            ExitCode::FAILURE
        }
    }
}

/// Runs a parsed command against a template manager
///
/// # Arguments
///
/// * `cli` - Parsed command line
/// * `manager` - Template manager for the global template cache
/// * `prompt` - Asks for confirmations (the terminal in production)
/// * `completions_out` - Destination for `completions` output
///
/// # Errors
///
/// Returns an error if the command fails; usage errors are printed here and returned as already reported
pub fn run(cli: Cli, manager: &TemplateManager, prompt: &mut dyn Prompt, completions_out: &mut dyn Write) -> Result<()>
{
    match cli.command
    {
        | Commands::Init { lang, agent, mission, force, dry_run } =>
        {
            if lang.is_none() == true && agent.is_none() == true
            {
                eprintln!("{} Must specify at least one of --lang or --agent", "✗".red());
                eprintln!("{} Examples: slopctl init --lang <language>", "→".blue());
                eprintln!("{}          slopctl init --agent <agent>", "→".blue());
                eprintln!("{}          slopctl init --lang <language> --agent <agent>", "→".blue());
                return Err(Reported.into());
            }

            let resolved_mission = mission.as_deref().map(resolve_mission_content).transpose()?;

            let options = UpdateOptions {
                lang: lang.as_deref(),
                agent: agent.as_deref(),
                mission: resolved_mission.as_deref(),
                force,
                dry_run,
                partial: None,
                local_cache_only: false
            };

            {
                if manager.has_global_templates() == false
                {
                    if dry_run == true
                    {
                        println!("{} Global templates not found (would download in non-dry-run mode)", "→".yellow());
                        return Ok(());
                    }

                    let source = resolve_source(manager, None);

                    if source.is_configured == true
                    {
                        println!("{} Using configured source", "→".blue());
                    }
                    println!("{} Global templates not found, downloading from {}", "→".blue(), source.display().yellow());

                    download_with_fallback(manager, &source).map_err(|e| anyhow::anyhow!("Failed to download global templates: {}", e))?;
                    for defaults in [&AGENTS_COMMAND, &MODELS_COMMAND]
                    {
                        bootstrap_defaults_if_missing(manager, defaults, false).map_err(|e| anyhow::anyhow!("Failed to bootstrap {}: {}", defaults.label, e))?;
                    }
                }

                let prefix = if dry_run == true
                {
                    "Dry run: previewing"
                }
                else
                {
                    "Installing"
                };
                let targets: Vec<String> = lang.iter().chain(agent.iter()).map(|target| target.green().to_string()).collect();
                println!("{} {} {}", "→".blue(), prefix, targets.join(" with "));

                manager.fetch_layers(true, dry_run).and_then(|()| manager.update(&options))
            }
        }
        | Commands::Templates { update, list, verify, from, dry_run } =>
        {
            require_catalog_action("templates", update, list, verify, from.as_ref())?;
            let source = resolve_source(manager, from);

            if update == true
            {
                if source.is_configured == true
                {
                    println!("{} Using configured source", "→".blue());
                }
                if dry_run == true
                {
                    println!("{} Dry run: would update global templates from {}", "→".blue(), source.display().yellow());
                    if let Some(fallback_url) = &source.fallback
                    {
                        println!("{} Fallback source configured: {}", "→".blue(), fallback_url.yellow());
                    }
                    println!("{} Templates would be downloaded to: {}", "→".blue(), manager.config_dir.display().to_string().yellow());
                    bootstrap_defaults_if_missing(manager, &AGENTS_COMMAND, true)
                        .and_then(|()| bootstrap_defaults_if_missing(manager, &MODELS_COMMAND, true))
                        .and_then(|()| manager.fetch_layers(false, true))?;
                    println!("\n{} Dry run complete. No files were modified.", "✓".green());
                }
                else
                {
                    println!("{} Updating global templates from {}", "→".blue(), source.display().yellow());
                    download_with_fallback(manager, &source)
                        .and_then(|()| bootstrap_defaults_if_missing(manager, &AGENTS_COMMAND, false))
                        .and_then(|()| bootstrap_defaults_if_missing(manager, &MODELS_COMMAND, false))
                        .and_then(|()| manager.fetch_layers(false, false))?;
                }
            }
            if verify == true
            {
                manager.verify_from(&source.catalog())?;
            }
            if list == true
            {
                manager.list_global()?;
            }
            Ok(())
        }
        | Commands::Agents { update, list, verify, from, dry_run } => run_defaults_command(manager, &AGENTS_COMMAND, update, list, verify, from, dry_run),
        | Commands::Remove { agent, lang, source, all, purge, force, dry_run } => match (purge, source, all, agent.as_deref(), lang.as_deref())
        {
            | (true, ..) => manager.remove_purge(force, dry_run, prompt),
            | (false, Some(source), ..) => manager.remove_source(&source, force, dry_run, prompt),
            | (false, None, true, None, None) | (false, None, false, Some(_), _) | (false, None, false, _, Some(_)) =>
                manager.remove(agent.as_deref(), lang.as_deref(), force, dry_run, prompt),
            | (false, None, true, ..) => Err(anyhow::anyhow!("Cannot specify --agent or --lang together with --all")),
            | (false, None, false, None, None) => Err(anyhow::anyhow!("Must specify at least one of --agent, --lang, --source, --all, or --purge"))
        },
        | Commands::Merge { lang, agent, mission, preview, dry_run, verbose } =>
        {
            let resolved_mission = mission.as_deref().map(resolve_mission_content).transpose()?;

            let merge_options = MergeOptions { lang: lang.as_deref(), agent: agent.as_deref(), mission: resolved_mission.as_deref() };

            if dry_run == true
            {
                println!("{} Dry run: previewing merge candidates", "→".blue());
            }
            else
            {
                println!("{} AI-assisted merge of customized files", "→".blue());
            }
            manager.merge(&merge_options, dry_run, preview, verbose)
        }
        | Commands::Update { file, skill, lang, agent, force, dry_run } =>
        {
            if file.is_empty() == true && skill.is_empty() == true
            {
                manager.update_full(lang.as_deref(), agent.as_deref(), force, dry_run)
            }
            else
            {
                manager.update_partial(&file, &skill, lang.as_deref(), agent.as_deref(), force, dry_run)
            }
        }
        | Commands::Models { update, list, verify, from, dry_run } => run_defaults_command(manager, &MODELS_COMMAND, update, list, verify, from, dry_run),
        | Commands::Completions { shell } =>
        {
            let shell: clap_complete::Shell = shell.into();
            generate(shell, &mut Cli::command(), "slopctl", completions_out);
            Ok(())
        }
        | Commands::Doctor { fix, dry_run, verbose, smart } => manager.doctor(fix, dry_run, verbose, smart),
        | Commands::Status { verbose } => manager.status(verbose),
        | Commands::Config { key, set, list, delete, global } => handle_config(manager, key, set, list, delete, global)
    }
}

#[cfg(test)] mod tests;
