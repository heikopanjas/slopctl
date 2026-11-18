//! Command-line entry point: parses arguments, runs a command, and reports the outcome

use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    path::Path,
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
fn resolve_source(global_dir: Option<&Path>, from: Option<String>) -> TemplateSource
{
    let cwd = std::env::current_dir().ok();
    let effective = cwd.as_deref().and_then(|w| EffectiveConfig::load(global_dir, w).ok());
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

/// Resolves agent defaults source URL from CLI argument, config, or default
///
/// Returns (source_url, is_configured, fallback_url).
fn resolve_agents_source(global_dir: Option<&Path>, from: Option<String>) -> (String, bool, Option<String>)
{
    let cwd = std::env::current_dir().ok();
    let effective = cwd.as_deref().and_then(|w| EffectiveConfig::load(global_dir, w).ok());
    let configured_source = effective.as_ref().and_then(|c| c.get("agents.uri"));
    let fallback_source = effective.as_ref().and_then(|c| c.get("agents.fallbackUri"));

    let (source, is_configured) = if let Some(from_url) = from
    {
        (from_url, false)
    }
    else if let Some(config_url) = configured_source
    {
        (config_url, true)
    }
    else
    {
        (DEFAULT_AGENTS_SOURCE_URL.to_string(), false)
    };

    (source, is_configured, fallback_source)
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

/// Downloads or copies agent defaults with automatic fallback
///
/// # Errors
///
/// Returns an error if both primary and fallback sources fail.
fn download_agent_defaults_with_fallback(manager: &TemplateManager, source: &str, fallback: Option<String>) -> Result<()>
{
    match manager.download_or_copy_agent_defaults(source)
    {
        | Ok(()) => Ok(()),
        | Err(e) =>
        {
            if let Some(fallback_url) = fallback
            {
                println!("{} Primary agent defaults source failed: {}", "!".yellow(), e);
                println!("{} Trying fallback source: {}", "→".blue(), fallback_url.yellow());
                manager.download_or_copy_agent_defaults(&fallback_url)
            }
            else
            {
                Err(e)
            }
        }
    }
}

/// Bootstrap agent defaults after template download when the catalog is missing
///
/// # Errors
///
/// Returns an error if all bootstrap sources fail.
fn bootstrap_agent_defaults_if_missing(manager: &TemplateManager, dry_run: bool) -> Result<()>
{
    if manager.has_agent_defaults() == true
    {
        return Ok(());
    }

    let cwd = std::env::current_dir().ok();
    let effective = cwd.as_deref().and_then(|w| EffectiveConfig::load(manager.global_dir.as_deref(), w).ok());
    let configured_agent_source = effective.as_ref().and_then(|c| c.get("agents.uri"));
    let configured_agent_fallback = effective.as_ref().and_then(|c| c.get("agents.fallbackUri"));

    let mut candidates: Vec<String> = Vec::new();
    for candidate in [configured_agent_source, configured_agent_fallback, Some(DEFAULT_AGENTS_SOURCE_URL.to_string())].into_iter().flatten()
    {
        if candidates.contains(&candidate) == false
        {
            candidates.push(candidate);
        }
    }

    if dry_run == true
    {
        println!("{} Missing {}; would bootstrap from {}", "→".blue(), AGENT_DEFAULTS_FILE.yellow(), candidates.join(", ").yellow());
        return Ok(());
    }

    for source in candidates
    {
        match manager.download_or_copy_agent_defaults(&source)
        {
            | Ok(()) => return Ok(()),
            | Err(e) => println!("{} Could not bootstrap {} from {}: {}", "!".yellow(), AGENT_DEFAULTS_FILE.yellow(), source.yellow(), e)
        }
    }

    Err(anyhow::anyhow!("Failed to bootstrap {}; run slopctl agents --update", AGENT_DEFAULTS_FILE))
}

/// Resolves model defaults source URL from CLI argument, config, or default
///
/// Returns (source_url, is_configured, fallback_url).
fn resolve_models_source(global_dir: Option<&Path>, from: Option<String>) -> (String, bool, Option<String>)
{
    let cwd = std::env::current_dir().ok();
    let effective = cwd.as_deref().and_then(|w| EffectiveConfig::load(global_dir, w).ok());
    let configured_source = effective.as_ref().and_then(|c| c.get("models.uri"));
    let fallback_source = effective.as_ref().and_then(|c| c.get("models.fallbackUri"));

    let (source, is_configured) = if let Some(from_url) = from
    {
        (from_url, false)
    }
    else if let Some(config_url) = configured_source
    {
        (config_url, true)
    }
    else
    {
        (DEFAULT_MODELS_SOURCE_URL.to_string(), false)
    };

    (source, is_configured, fallback_source)
}

/// Downloads or copies model defaults with automatic fallback
///
/// # Errors
///
/// Returns an error if both primary and fallback sources fail.
fn download_model_defaults_with_fallback(manager: &TemplateManager, source: &str, fallback: Option<String>) -> Result<()>
{
    match manager.download_or_copy_model_defaults(source)
    {
        | Ok(()) => Ok(()),
        | Err(e) =>
        {
            if let Some(fallback_url) = fallback
            {
                println!("{} Primary model defaults source failed: {}", "!".yellow(), e);
                println!("{} Trying fallback source: {}", "→".blue(), fallback_url.yellow());
                manager.download_or_copy_model_defaults(&fallback_url)
            }
            else
            {
                Err(e)
            }
        }
    }
}

/// Bootstrap model defaults after template download when the catalog is missing
///
/// # Errors
///
/// Returns an error if all bootstrap sources fail.
fn bootstrap_model_defaults_if_missing(manager: &TemplateManager, dry_run: bool) -> Result<()>
{
    if manager.has_model_defaults() == true
    {
        return Ok(());
    }

    let cwd = std::env::current_dir().ok();
    let effective = cwd.as_deref().and_then(|w| EffectiveConfig::load(manager.global_dir.as_deref(), w).ok());
    let configured_model_source = effective.as_ref().and_then(|c| c.get("models.uri"));
    let configured_model_fallback = effective.as_ref().and_then(|c| c.get("models.fallbackUri"));

    let mut candidates: Vec<String> = Vec::new();
    for candidate in [configured_model_source, configured_model_fallback, Some(DEFAULT_MODELS_SOURCE_URL.to_string())].into_iter().flatten()
    {
        if candidates.contains(&candidate) == false
        {
            candidates.push(candidate);
        }
    }

    if dry_run == true
    {
        println!("{} Missing {}; would bootstrap from {}", "→".blue(), MODEL_DEFAULTS_FILE.yellow(), candidates.join(", ").yellow());
        return Ok(());
    }

    for source in candidates
    {
        match manager.download_or_copy_model_defaults(&source)
        {
            | Ok(()) => return Ok(()),
            | Err(e) => println!("{} Could not bootstrap {} from {}: {}", "!".yellow(), MODEL_DEFAULTS_FILE.yellow(), source.yellow(), e)
        }
    }

    Err(anyhow::anyhow!("Failed to bootstrap {}; run slopctl models --update", MODEL_DEFAULTS_FILE))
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
fn handle_config(global_dir: Option<&Path>, key: Option<String>, set: Vec<String>, list: bool, delete: Option<String>, global: bool) -> Result<()>
{
    let cwd = std::env::current_dir()?;
    let global_dir_required = || global_dir.ok_or_else(|| anyhow::anyhow!("Could not determine the global config directory"));

    if list == true
    {
        if global == true
        {
            let config = Config::load_global(global_dir_required()?)?;
            let values = config.list();

            if values.is_empty() == true
            {
                println!("{} No global configuration values set", "→".blue());
                println!("{} Use 'slopctl config --global --set <key> <value>' to set a value", "→".blue());
                println!("{} Valid keys: {}", "→".blue(), Config::valid_keys().join(", ").yellow());
            }
            else
            {
                println!("{}", "Global configuration:".bold());
                for (k, v) in &values
                {
                    println!("  {} = {}", k.green(), v.yellow());
                }
            }
        }
        else
        {
            let effective = EffectiveConfig::load(global_dir, &cwd)?;
            let values = effective.list_with_origin();

            if values.is_empty() == true
            {
                println!("{} No configuration values set", "→".blue());
                println!("{} Use 'slopctl config --set <key> <value>' to set a workspace value", "→".blue());
                println!("{} Use 'slopctl config --global --set <key> <value>' to set a global value", "→".blue());
                println!("{} Valid keys: {}", "→".blue(), Config::valid_keys().join(", ").yellow());
            }
            else
            {
                println!("{}", "Configuration:".bold());
                for (k, (v, scope)) in &values
                {
                    println!("  {} = {} {}", k.green(), v.yellow(), format!("[{}]", scope).dimmed());
                }
            }
        }
        return Ok(());
    }

    if set.len() == 2
    {
        if global == true
        {
            let mut config = Config::load_global(global_dir_required()?)?;
            config.set(&set[0], &set[1])?;
            config.save_global(global_dir_required()?)?;
            println!("{} Set {} = {} {}", "✓".green(), set[0].yellow(), set[1].green(), "[global]".dimmed());
        }
        else
        {
            let mut config = Config::load_workspace(&cwd)?;
            config.set(&set[0], &set[1])?;
            config.save_workspace(&cwd)?;
            println!("{} Set {} = {} {}", "✓".green(), set[0].yellow(), set[1].green(), "[workspace]".dimmed());
        }
        return Ok(());
    }

    if let Some(delete_key) = delete
    {
        if global == true
        {
            let mut config = Config::load_global(global_dir_required()?)?;
            if config.get(&delete_key).is_none() == true
            {
                let ws = Config::load_workspace(&cwd)?;
                if ws.get(&delete_key).is_some() == true
                {
                    println!("{} Key '{}' is not set in global config; it exists in workspace config — try without --global", "→".blue(), delete_key.yellow());
                }
                else
                {
                    println!("{} Key '{}' is not set in global config", "→".blue(), delete_key.yellow());
                }
            }
            else
            {
                config.unset(&delete_key)?;
                config.save_global(global_dir_required()?)?;
                println!("{} Deleted {} {}", "✓".green(), delete_key.yellow(), "[global]".dimmed());
            }
        }
        else
        {
            let mut config = Config::load_workspace(&cwd)?;
            if config.get(&delete_key).is_none() == true
            {
                let gl = Config::load_global(global_dir_required()?)?;
                if gl.get(&delete_key).is_some() == true
                {
                    println!("{} Key '{}' is not set in workspace config; it exists in global config — try --global", "→".blue(), delete_key.yellow());
                }
                else
                {
                    println!("{} Key '{}' is not set in workspace config", "→".blue(), delete_key.yellow());
                }
            }
            else
            {
                config.unset(&delete_key)?;
                config.save_workspace(&cwd)?;
                println!("{} Deleted {} {}", "✓".green(), delete_key.yellow(), "[workspace]".dimmed());
            }
        }
        return Ok(());
    }

    if let Some(k) = key
    {
        if global == true
        {
            let config = Config::load_global(global_dir_required()?)?;
            if let Some(v) = config.get(&k)
            {
                println!("{}", v);
            }
            else
            {
                println!("{} Key '{}' is not set in global config", "→".blue(), k.yellow());
            }
        }
        else
        {
            let effective = EffectiveConfig::load(global_dir, &cwd)?;
            if let Some(v) = effective.get(&k)
            {
                println!("{}", v);
            }
            else
            {
                println!("{} Key '{}' is not set", "→".blue(), k.yellow());
            }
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
    println!("Workspace config: {}", Config::get_workspace_path(&cwd).display().to_string().yellow());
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
    run_with_manager(args, TemplateManager::new)
}

/// Like `run_from_args`, with the template manager created by `make_manager`
fn run_with_manager<I, T>(args: I, make_manager: impl FnOnce() -> Result<TemplateManager>) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone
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
        .and_then(|manager| run(cli, &manager, &mut LinePrompt::new(io::BufReader::new(io::stdin()), io::stdout()), &mut io::stdout()));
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

            let resolved_mission = if let Some(ref mission_value) = mission
            {
                match resolve_mission_content(mission_value)
                {
                    | Ok(content) => Some(content),
                    | Err(e) => return Err(e)
                }
            }
            else
            {
                None
            };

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

                    let source = resolve_source(manager.global_dir.as_deref(), None);

                    if source.is_configured == true
                    {
                        println!("{} Using configured source", "→".blue());
                    }
                    println!("{} Global templates not found, downloading from {}", "→".blue(), source.display().yellow());

                    download_with_fallback(manager, &source).map_err(|e| anyhow::anyhow!("Failed to download global templates: {}", e))?;
                    bootstrap_agent_defaults_if_missing(manager, false).map_err(|e| anyhow::anyhow!("Failed to bootstrap agent defaults: {}", e))?;
                    bootstrap_model_defaults_if_missing(manager, false).map_err(|e| anyhow::anyhow!("Failed to bootstrap model defaults: {}", e))?;
                }

                let prefix = if dry_run == true
                {
                    "Dry run: previewing"
                }
                else
                {
                    "Installing"
                };
                match (lang.as_ref(), agent.as_ref())
                {
                    | (Some(l), Some(a)) => println!("{} {} {} with {}", "→".blue(), prefix, l.green(), a.green()),
                    | (Some(l), None) => println!("{} {} {}", "→".blue(), prefix, l.green()),
                    | (None, Some(a)) => println!("{} {} {}", "→".blue(), prefix, a.green()),
                    | (None, None) => unreachable!("validated at least one init target")
                }

                std::env::current_dir().map_err(anyhow::Error::from).and_then(|cwd| manager.fetch_layers(&cwd, true, dry_run)).and_then(|()| manager.update(&options))
            }
        }
        | Commands::Templates { update, list, verify, from, dry_run } =>
        {
            if update == false && list == false && verify == false
            {
                eprintln!("{} Must specify --update, --list, or --verify", "✗".red());
                eprintln!("{} Examples: slopctl templates --update", "→".blue());
                eprintln!("{}          slopctl templates --list", "→".blue());
                eprintln!("{}          slopctl templates --verify", "→".blue());
                eprintln!("{}          slopctl templates --update --list", "→".blue());
                return Err(Reported.into());
            }

            if from.is_some() == true && update == false && verify == false
            {
                eprintln!("{} --from requires --update or --verify", "✗".red());
                return Err(Reported.into());
            }

            let source = resolve_source(manager.global_dir.as_deref(), from);

            let update_result = if update == true
            {
                if dry_run == true
                {
                    if source.is_configured == true
                    {
                        println!("{} Using configured source", "→".blue());
                    }
                    println!("{} Dry run: would update global templates from {}", "→".blue(), source.display().yellow());
                    if let Some(ref fallback_url) = source.fallback
                    {
                        println!("{} Fallback source configured: {}", "→".blue(), fallback_url.yellow());
                    }
                    println!("{} Templates would be downloaded to: {}", "→".blue(), manager.get_config_dir().display().to_string().yellow());
                    if let Err(e) = bootstrap_agent_defaults_if_missing(manager, true)
                    {
                        Err(e)
                    }
                    else if let Err(e) = bootstrap_model_defaults_if_missing(manager, true)
                    {
                        Err(e)
                    }
                    else if let Err(e) = std::env::current_dir().map_err(anyhow::Error::from).and_then(|cwd| manager.fetch_layers(&cwd, false, true))
                    {
                        Err(e)
                    }
                    else
                    {
                        println!("\n{} Dry run complete. No files were modified.", "✓".green());
                        Ok(())
                    }
                }
                else
                {
                    if source.is_configured == true
                    {
                        println!("{} Using configured source", "→".blue());
                    }
                    println!("{} Updating global templates from {}", "→".blue(), source.display().yellow());
                    download_with_fallback(manager, &source)
                        .and_then(|()| bootstrap_agent_defaults_if_missing(manager, false))
                        .and_then(|()| bootstrap_model_defaults_if_missing(manager, false))
                        .and_then(|()| std::env::current_dir().map_err(anyhow::Error::from))
                        .and_then(|cwd| manager.fetch_layers(&cwd, false, false))
                }
            }
            else
            {
                Ok(())
            };

            update_result
                .and_then(|()| {
                    if verify == true
                    {
                        manager.verify_from(&source.catalog())
                    }
                    else
                    {
                        Ok(())
                    }
                })
                .and_then(|()| {
                    if list == true
                    {
                        manager.list_global()
                    }
                    else
                    {
                        Ok(())
                    }
                })
        }
        | Commands::Agents { update, list, verify, from, dry_run } =>
        {
            if update == false && list == false && verify == false
            {
                eprintln!("{} Must specify --update, --list, or --verify", "✗".red());
                eprintln!("{} Examples: slopctl agents --update", "→".blue());
                eprintln!("{}          slopctl agents --list", "→".blue());
                eprintln!("{}          slopctl agents --verify", "→".blue());
                eprintln!("{}          slopctl agents --update --list", "→".blue());
                return Err(Reported.into());
            }

            if from.is_some() == true && update == false && verify == false
            {
                eprintln!("{} --from requires --update or --verify", "✗".red());
                return Err(Reported.into());
            }

            let (source, is_configured, fallback) = resolve_agents_source(manager.global_dir.as_deref(), from);

            let update_result = if update == true
            {
                if dry_run == true
                {
                    if is_configured == true
                    {
                        println!("{} Using configured agent defaults source", "→".blue());
                    }
                    println!("{} Dry run: would update agent defaults from {}", "→".blue(), source.yellow());
                    if let Some(ref fallback_url) = fallback
                    {
                        println!("{} Fallback source configured: {}", "→".blue(), fallback_url.yellow());
                    }
                    println!(
                        "{} Agent defaults would be downloaded to: {}",
                        "→".blue(),
                        manager.get_config_dir().join(AGENT_DEFAULTS_FILE).display().to_string().yellow()
                    );
                    println!("\n{} Dry run complete. No files were modified.", "✓".green());
                    Ok(())
                }
                else
                {
                    if is_configured == true
                    {
                        println!("{} Using configured agent defaults source", "→".blue());
                    }
                    println!("{} Updating agent defaults from {}", "→".blue(), source.yellow());
                    download_agent_defaults_with_fallback(manager, &source, fallback)
                }
            }
            else
            {
                Ok(())
            };

            update_result
                .and_then(|()| {
                    if verify == true
                    {
                        manager.verify_agents(&source)
                    }
                    else
                    {
                        Ok(())
                    }
                })
                .and_then(|()| {
                    if list == true
                    {
                        manager.list_agents()
                    }
                    else
                    {
                        Ok(())
                    }
                })
        }
        | Commands::Remove { agent, lang, source, all, purge, force, dry_run } =>
        {
            if purge == true
            {
                manager.remove_purge(force, dry_run, prompt)
            }
            else if let Some(source) = source
            {
                manager.remove_source(&source, force, dry_run, prompt)
            }
            else if all == true && (agent.is_some() == true || lang.is_some() == true)
            {
                Err(anyhow::anyhow!("Cannot specify --agent or --lang together with --all"))
            }
            else if all == false && agent.is_none() == true && lang.is_none() == true
            {
                Err(anyhow::anyhow!("Must specify at least one of --agent, --lang, --source, --all, or --purge"))
            }
            else
            {
                manager.remove(agent.as_deref(), lang.as_deref(), force, dry_run, prompt)
            }
        }
        | Commands::Merge { lang, agent, mission, preview, dry_run, verbose } =>
        {
            let resolved_mission = if let Some(ref mission_value) = mission
            {
                match resolve_mission_content(mission_value)
                {
                    | Ok(content) => Some(content),
                    | Err(e) => return Err(e)
                }
            }
            else
            {
                None
            };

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
        | Commands::Models { update, list, verify, from, dry_run } =>
        {
            if update == false && list == false && verify == false
            {
                eprintln!("{} Must specify --update, --list, or --verify", "✗".red());
                eprintln!("{} Examples: slopctl models --update", "→".blue());
                eprintln!("{}          slopctl models --list", "→".blue());
                eprintln!("{}          slopctl models --verify", "→".blue());
                eprintln!("{}          slopctl models --update --list", "→".blue());
                return Err(Reported.into());
            }

            if from.is_some() == true && update == false && verify == false
            {
                eprintln!("{} --from requires --update or --verify", "✗".red());
                return Err(Reported.into());
            }

            let (source, is_configured, fallback) = resolve_models_source(manager.global_dir.as_deref(), from);

            let update_result = if update == true
            {
                if dry_run == true
                {
                    if is_configured == true
                    {
                        println!("{} Using configured model defaults source", "→".blue());
                    }
                    println!("{} Dry run: would update model defaults from {}", "→".blue(), source.yellow());
                    if let Some(ref fallback_url) = fallback
                    {
                        println!("{} Fallback source configured: {}", "→".blue(), fallback_url.yellow());
                    }
                    println!(
                        "{} Model defaults would be downloaded to: {}",
                        "→".blue(),
                        manager.get_config_dir().join(MODEL_DEFAULTS_FILE).display().to_string().yellow()
                    );
                    println!("\n{} Dry run complete. No files were modified.", "✓".green());
                    Ok(())
                }
                else
                {
                    if is_configured == true
                    {
                        println!("{} Using configured model defaults source", "→".blue());
                    }
                    println!("{} Updating model defaults from {}", "→".blue(), source.yellow());
                    download_model_defaults_with_fallback(manager, &source, fallback)
                }
            }
            else
            {
                Ok(())
            };

            update_result
                .and_then(|()| {
                    if verify == true
                    {
                        manager.verify_models(&source)
                    }
                    else
                    {
                        Ok(())
                    }
                })
                .and_then(|()| {
                    if list == true
                    {
                        manager.list_models_catalog()
                    }
                    else
                    {
                        Ok(())
                    }
                })
        }
        | Commands::Completions { shell } =>
        {
            let shell: clap_complete::Shell = shell.into();
            generate(shell, &mut Cli::command(), "slopctl", completions_out);
            Ok(())
        }
        | Commands::Doctor { fix, dry_run, verbose, smart } => manager.doctor(fix, dry_run, verbose, smart),
        | Commands::Status { verbose } => manager.status(verbose),
        | Commands::Config { key, set, list, delete, global } => handle_config(manager.global_dir.as_deref(), key, set, list, delete, global)
    }
}

#[cfg(test)] mod tests;
