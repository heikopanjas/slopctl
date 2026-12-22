//! Command-line entry point: parses arguments, runs a command, and reports the outcome

use std::{collections::BTreeMap, ffi::OsString, fs, io, process::ExitCode};

use clap::Parser;
use clap_complete::generate;
use owo_colors::OwoColorize;

use crate::{
    CatalogSource, Config, EffectiveConfig, MergeOptions, PartialHandling, Result, TemplateManager, UpdateOptions,
    cli::{Cli, Commands},
    config::ConfiguredSource,
    starter::{self, DefaultSource},
    template_layer::SourceManifest,
    template_manager::{AGENTS_COMMAND, DefaultsCommand, MODELS_COMMAND},
    ui::Ui,
    utils::{AssumeYes, LinePrompt, Prompt}
};

/// Where a resolved catalog source comes from, in precedence order
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceOrigin
{
    /// `--from` on the command line
    Given,
    /// `<section>.uri` with its `ref` and `path`
    Configured,
    /// A defaults catalog the baseline template catalog ships itself (SPEC-07)
    Baseline,
    /// The built-in starter catalog ([`starter`])
    Default
}

/// A catalog source resolved from the CLI, config, the baseline, or the default, with its configured fallback
struct SourceChoice
{
    uri:      String,
    git_ref:  Option<String>,
    path:     Option<String>,
    origin:   SourceOrigin,
    fallback: Option<String>
}

impl SourceChoice
{
    /// A source with neither `ref` nor `path`
    fn plain(uri: String, origin: SourceOrigin, fallback: Option<String>) -> Self
    {
        Self { uri, git_ref: None, path: None, origin, fallback }
    }

    /// A source taken from config or a manifest, with its `ref` and `path`
    fn located(source: ConfiguredSource, origin: SourceOrigin, fallback: Option<String>) -> Self
    {
        Self { uri: source.uri, git_ref: source.git_ref, path: source.path, origin, fallback }
    }

    /// The built-in source on the site `manager` uses; a configured fallback wins over the built-in one
    fn built_in(manager: &TemplateManager, source: &DefaultSource, fallback: Option<String>) -> Self
    {
        Self {
            uri:      source.uri(&manager.github),
            git_ref:  None,
            path:     Some(source.path.to_string()),
            origin:   SourceOrigin::Default,
            fallback: fallback.or_else(|| Some(source.fallback.to_string()))
        }
    }

    fn catalog(&self) -> CatalogSource<'_>
    {
        CatalogSource { uri: &self.uri, git_ref: self.git_ref.as_deref(), path: self.path.as_deref(), expected_id: None }
    }

    /// Source for display, e.g. `git@host:org/repo.git (path: templates, ref: develop)`
    fn display(&self) -> String
    {
        self.catalog().describe()
    }
}

/// Resolves the baseline template source from CLI argument, config, or default
///
/// Priority: CLI `from` argument > effective config `templates.uri` (with `templates.ref` and
/// `templates.path` from the same scope) > the built-in starter catalog. The fallback is
/// `templates.fallbackUri`; the built-in source falls back to the starter on GitHub without one.
fn resolve_source(manager: &TemplateManager, from: Option<String>) -> Result<SourceChoice>
{
    let effective = manager.effective_config()?;
    let fallback = effective.get("templates.fallbackUri");

    if let Some(uri) = from
    {
        return Ok(SourceChoice::plain(uri, SourceOrigin::Given, fallback));
    }
    Ok(match effective.configured_source("templates")
    {
        | Some(baseline) => SourceChoice::located(baseline, SourceOrigin::Configured, fallback),
        | None => SourceChoice::built_in(manager, &starter::TEMPLATES, fallback)
    })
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
fn download_with_fallback(manager: &TemplateManager, source: &SourceChoice) -> Result<()>
{
    with_fallback(manager, source, "Primary source", manager.download_or_copy_templates_from(&source.catalog()), &|uri| manager.download_or_copy_templates(uri))
}

/// Returns the outcome of the primary install, or retries with the configured fallback when it failed
///
/// `what` names the primary source in the warning, e.g. `Primary agent defaults source`.
///
/// # Errors
///
/// Returns the primary error without a fallback, otherwise the fallback's error
fn with_fallback(manager: &TemplateManager, source: &SourceChoice, what: &str, primary: Result<()>, fallback: &dyn Fn(&str) -> Result<()>) -> Result<()>
{
    primary.or_else(|e| match &source.fallback
    {
        | Some(fallback_url) =>
        {
            manager.ui.warn(&format!("{} failed: {}", what, e));
            manager.ui.info(&format!("Trying fallback source: {}", fallback_url.yellow()));
            fallback(fallback_url)
        }
        | None => Err(e)
    })
}

/// Resolves a defaults catalog source (SPEC-07)
///
/// Priority: CLI `from` > config `<command>.uri` with its `ref` and `path` > the file the baseline
/// template catalog ships, fetched from the baseline's source > the built-in starter catalog. The
/// fallback is `<command>.fallbackUri`; the built-in source falls back to the starter on GitHub
/// without one.
fn resolve_defaults_source(manager: &TemplateManager, defaults: &DefaultsCommand, from: Option<String>) -> Result<SourceChoice>
{
    let effective = manager.effective_config()?;
    let fallback = effective.get(&format!("{}.fallbackUri", defaults.command));
    if let Some(uri) = from
    {
        return Ok(SourceChoice::plain(uri, SourceOrigin::Given, fallback));
    }
    if let Some(configured) = effective.configured_source(defaults.command)
    {
        return Ok(SourceChoice::located(configured, SourceOrigin::Configured, fallback));
    }
    let shipped = SourceManifest::read(&manager.config_dir).ok().flatten().filter(|manifest| manifest.ships.iter().any(|file| file == defaults.catalog.file_name));
    Ok(match shipped
    {
        | Some(baseline) =>
            SourceChoice::located(ConfiguredSource { uri: baseline.uri, git_ref: baseline.git_ref, path: baseline.path }, SourceOrigin::Baseline, fallback),
        | None => SourceChoice::built_in(manager, &starter::DEFAULTS, fallback)
    })
}

/// Installs a defaults catalog from its source, retrying with the fallback when the source fails
///
/// # Errors
///
/// Returns an error if both the primary and the fallback source fail
fn install_defaults_with_fallback(manager: &TemplateManager, defaults: &DefaultsCommand, source: &SourceChoice) -> Result<()>
{
    let what = format!("Primary {} source", defaults.label);
    let primary = defaults.catalog.install(manager, &source.catalog());
    with_fallback(manager, source, &what, primary, &|uri| defaults.catalog.install(manager, &CatalogSource::uri(uri)))
}

/// Brings a defaults catalog up to date after the template catalog was fetched (SPEC-07)
///
/// The catalog is fetched from its source by precedence (see [`resolve_defaults_source`]), with the
/// fallback. When a cached copy exists, a failed refresh keeps it with a warning.
///
/// # Errors
///
/// Returns an error if the catalog cannot be resolved, or it is missing and cannot be fetched
fn refresh_defaults(manager: &TemplateManager, defaults: &DefaultsCommand, dry_run: bool) -> Result<()>
{
    let source = resolve_defaults_source(manager, defaults, None)?;
    if dry_run == true
    {
        manager.ui.info(&format!("Dry run: would update {} from {}", defaults.label, source.display().yellow()));
        return Ok(());
    }
    match install_defaults_with_fallback(manager, defaults, &source)
    {
        | Err(e) if manager.config_dir.join(defaults.catalog.file_name).is_file() == true =>
        {
            manager.ui.warn(&format!("Could not refresh {}; keeping the cached copy: {}", defaults.catalog.file_name.yellow(), e));
            Ok(())
        }
        | other => other
    }
}

/// Fails with a usage message unless a catalog command was given an action
///
/// # Errors
///
/// Returns an already reported error when no action is given or `--from` lacks `--update`/`--verify`
fn require_catalog_action(ui: &Ui, command: &str, update: bool, list: bool, verify: bool, from: Option<&String>) -> Result<()>
{
    if update == false && list == false && verify == false
    {
        let examples = ["--update", "--list", "--verify", "--update --list"].map(|flags| format!("slopctl {} {}", command, flags));
        return Err(usage_error(ui, "Must specify --update, --list, or --verify", &examples));
    }
    if from.is_some() == true && update == false && verify == false
    {
        return Err(usage_error(ui, "--from requires --update or --verify", &[]));
    }
    Ok(())
}

/// Prints a usage error and its example command lines to stderr, returning the already reported error
fn usage_error(ui: &Ui, message: &str, examples: &[String]) -> anyhow::Error
{
    ui.error(message);
    for (index, example) in examples.iter().enumerate()
    {
        let lead = if index == 0
        {
            "Examples:"
        }
        else
        {
            "        "
        };
        ui.hint(&format!("{} {}", lead, example));
    }
    Reported.into()
}

/// Runs `slopctl agents` or `slopctl models`: update, then verify, then list, as requested
///
/// # Errors
///
/// Returns an error if a usage check or a requested step fails
fn run_defaults_command(manager: &TemplateManager, defaults: &DefaultsCommand, actions: CatalogActions, from: Option<String>) -> Result<()>
{
    let CatalogActions { update, list, verify, strict, dry_run } = actions;
    let given = from.is_some();
    let source =
        require_catalog_action(&manager.ui, defaults.command, update, list, verify, from.as_ref()).and_then(|()| resolve_defaults_source(manager, defaults, from))?;

    if update == true
    {
        match source.origin
        {
            | SourceOrigin::Configured => manager.ui.info(&format!("Using configured {} source", defaults.label)),
            | SourceOrigin::Baseline => manager.ui.info(&format!("Using the {} the template catalog ships", defaults.label)),
            | SourceOrigin::Given | SourceOrigin::Default =>
            {}
        }
        if dry_run == true
        {
            manager.ui.info(&format!("Dry run: would update {} from {}", defaults.label, source.display().yellow()));
            if let Some(fallback_url) = &source.fallback
            {
                manager.ui.info(&format!("Fallback source configured: {}", fallback_url.yellow()));
            }
            let file = defaults.catalog.file_name;
            manager.ui.info(&format!("{} would be downloaded to: {}", file, manager.config_dir.join(file).display().to_string().yellow()));
            manager.ui.dry_run_complete();
        }
        else
        {
            manager.ui.info(&format!("Updating {} from {}", defaults.label, source.display().yellow()));
            install_defaults_with_fallback(manager, defaults, &source)?;
        }
    }
    if verify == true
    {
        let from = given.then(|| source.catalog());
        defaults.catalog.verify(manager, from.as_ref(), &source.catalog(), strict)?;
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

/// Resolves an optional `--mission` argument (see [`resolve_mission_content`])
///
/// # Errors
///
/// Returns an error if a mission file cannot be read
fn mission_content(mission: Option<&str>) -> Result<Option<String>>
{
    mission.map(resolve_mission_content).transpose()
}

/// What `slopctl config` was asked to do, decided from its flags alone
#[derive(Debug, PartialEq, Eq)]
enum ConfigAction
{
    List
    {
        all: bool
    },
    Set(String, String),
    Delete(String),
    Get(String),
    Help
}

impl ConfigAction
{
    /// Picks the action: `--list` wins over `--set`, `--set` over `--delete`, `--delete` over a key
    ///
    /// `set` holds the `--set <KEY> <VALUE>` pair; clap gives it exactly two values or none.
    /// `all` only counts with `--list`, which clap enforces.
    fn from_flags(key: Option<String>, set: Vec<String>, list: bool, all: bool, delete: Option<String>) -> Self
    {
        match (list, <[String; 2]>::try_from(set), delete, key)
        {
            | (true, ..) => Self::List { all },
            | (false, Ok([key, value]), ..) => Self::Set(key, value),
            | (false, Err(_), Some(key), _) => Self::Delete(key),
            | (false, Err(_), None, Some(key)) => Self::Get(key),
            | (false, Err(_), None, None) => Self::Help
        }
    }
}

/// Handle config command operations
///
/// Without `--global`, writes target the workspace config (`.slopctl/config.yml`)
/// and reads show the merged effective view (workspace wins over global).
/// With `--global`, all operations target the global config only.
/// Refuses a `merge.provider` value that the model catalog does not define
///
/// Without a model catalog the name cannot be checked yet; setting the provider before the first
/// `templates --update` is fine, and `merge` reports an unknown provider later.
///
/// # Errors
///
/// Returns an error when the model catalog does not list the provider
fn check_provider(manager: &TemplateManager, key: &str, value: &str) -> Result<()>
{
    require!(key == "merge.provider", Ok(()));
    let Ok(catalog) = crate::model_defaults::load_model_catalog_from_dir(&manager.config_dir)
    else
    {
        return Ok(());
    };
    catalog.provider(value).map(|_| ())
}

fn handle_config(manager: &TemplateManager, action: ConfigAction, global: bool) -> Result<()>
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

    match action
    {
        | ConfigAction::List { all } =>
        {
            // Without --global the merged view is listed, each value with the scope it comes from.
            let (mut entries, keys): (BTreeMap<String, String>, Vec<String>) = match scope_dir
            {
                | Some(dir) =>
                {
                    let config = Config::load_global(dir)?;
                    (config.list().into_iter().map(|(k, v)| (k, v.yellow().to_string())).collect(), config.keys())
                }
                | None =>
                {
                    let effective = EffectiveConfig::load(global_dir, cwd)?;
                    let inactive = effective.inactive_keys();
                    let entries = effective
                        .list_with_origin()
                        .into_iter()
                        .map(|(k, (v, origin))| {
                            // A value that has no effect says so (SPEC-02).
                            let note = inactive
                                .iter()
                                .find(|(key, _)| *key == k)
                                .map(|(_, uri_key)| format!(" (inactive: {} is set in another scope or not at all)", uri_key))
                                .unwrap_or_default();
                            let shown = format!("{} {}", v.yellow(), format!("[{}]{}", origin, note).dimmed());
                            (k, shown)
                        })
                        .collect();
                    (entries, effective.keys().into_iter().collect())
                }
            };
            if all == true
            {
                for key in keys
                {
                    entries.entry(key).or_insert_with(|| "(not set)".dimmed().to_string());
                }
            }
            if entries.is_empty() == true
            {
                manager.ui.info(&format!("No {} values set", listing.to_lowercase()));
                manager.ui.info("Use 'slopctl config --set <key> <value>' to set a workspace value");
                manager.ui.info("Use 'slopctl config --global --set <key> <value>' to set a global value");
                manager.ui.info(&format!("Valid keys: {}", Config::valid_keys().join(", ").yellow()));
            }
            else
            {
                manager.ui.heading(&format!("{}:", listing));
                for (k, v) in &entries
                {
                    manager.ui.line(&format!("  {} = {}", k.green(), v));
                }
            }
        }
        | ConfigAction::Set(key, value) =>
        {
            // Values are checked before they are stored (SPEC-02): the form per key, the other
            // scope's layer ids, and a provider name against the model catalog.
            let other = match scope_dir
            {
                | Some(_) => Config::load_workspace(cwd),
                | None => global_dir.map(Config::load_global).unwrap_or_else(|| Ok(Config::default()))
            };
            other
                .and_then(|other| Config::check_value(&key, &other))
                .and_then(|()| check_provider(manager, &key, &value))
                .and_then(|()| load())
                .and_then(|mut config| config.set(&key, &value).and_then(|()| save(&config)))?;
            manager.ui.ok(&format!("Set {} = {} {}", key.yellow(), value.green(), format!("[{}]", scope).dimmed()));
        }
        | ConfigAction::Delete(delete_key) =>
        {
            let mut config = load()?;
            if config.get(&delete_key).is_some() == true
            {
                config.unset(&delete_key).and_then(|()| save(&config))?;
                manager.ui.ok(&format!("Deleted {} {}", delete_key.yellow(), format!("[{}]", scope).dimmed()));
            }
            else if EffectiveConfig::load(global_dir, cwd)?.get(&delete_key).is_some() == true
            {
                manager.ui.info(&format!("Key '{}' is not set in {} config; it exists in {} config — {}", delete_key.yellow(), scope, other_scope, other_hint));
            }
            else
            {
                manager.ui.info(&format!("Key '{}' is not set in {} config", delete_key.yellow(), scope));
            }
        }
        | ConfigAction::Get(k) =>
        {
            // Without --global the effective value is shown (workspace over global).
            let value = match scope_dir
            {
                | Some(_) => load()?.get(&k),
                | None => EffectiveConfig::load(global_dir, cwd)?.get(&k)
            };
            match value
            {
                | Some(v) => manager.ui.line(&v),
                | None => manager.ui.info(&format!("Key '{}' is not set", k.yellow()))
            }
        }
        | ConfigAction::Help => print_config_help(manager)
    }
    Ok(())
}

/// Prints the usage of `slopctl config`, the config file locations and the valid keys
fn print_config_help(manager: &TemplateManager)
{
    let cwd = &manager.workspace;
    let global_dir = manager.global_dir.as_deref();
    manager.ui.heading("slopctl config");
    manager.ui.blank();
    manager.ui.line("Usage:");
    manager.ui.line("  slopctl config --set <key> <value>    Set a workspace configuration value");
    manager.ui.line("  slopctl config --global --set <k> <v> Set a global configuration value");
    manager.ui.line("  slopctl config <key>                  Get effective value (workspace > global)");
    manager.ui.line("  slopctl config --list                 List effective configuration");
    manager.ui.line("  slopctl config --global --list        List global configuration only");
    manager.ui.line("  slopctl config --list --all           List every key, unset ones too");
    manager.ui.line("  slopctl config --delete <key>         Delete from workspace configuration");
    manager.ui.line("  slopctl config --global --delete <k>  Delete from global configuration");
    manager.ui.blank();
    manager.ui.line(&format!("Workspace config: {}", Config::get_workspace_path(cwd).display().to_string().yellow()));
    if let Some(dir) = global_dir
    {
        manager.ui.line(&format!("Global config:    {}", Config::global_path_in(dir).display().to_string().yellow()));
    }
    manager.ui.blank();
    manager.ui.line("Valid keys:");
    for key in Config::valid_keys()
    {
        manager.ui.line(&format!("  • {}", key.yellow()));
    }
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
    run_with_manager(args.into_iter().map(Into::into).collect(), &TemplateManager::new, Ui::stdio())
}

/// Like `run_from_args`, with the template manager created by `make_manager` on the sink `ui`
///
/// Not generic, so the command flow compiles once whatever the argument and factory types are.
fn run_with_manager(args: Vec<OsString>, make_manager: &dyn Fn(Ui) -> Result<TemplateManager>, ui: Ui) -> ExitCode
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
    let result = make_manager(ui.clone())
        .map_err(|e| anyhow::anyhow!("Failed to initialize template manager: {}", e))
        .and_then(|manager| run(cli, &manager, &mut LinePrompt::new(Box::new(io::BufReader::new(io::stdin())), Box::new(io::stdout()))));
    report(result, &ui)
}

/// Prints a failed command's error to `ui` unless it was already reported, and maps the outcome to an exit code
fn report(result: Result<()>, ui: &Ui) -> ExitCode
{
    match result
    {
        | Ok(()) => ExitCode::SUCCESS,
        | Err(e) =>
        {
            if e.is::<Reported>() == false
            {
                ui.error(&e.to_string().red().to_string());
            }
            ExitCode::FAILURE
        }
    }
}

/// Runs `slopctl init`: downloads missing templates and defaults, fetches missing layers, then installs
///
/// # Errors
///
/// Returns an already reported usage error without `--lang` and `--agent`, or the error of a failed step
fn run_init(manager: &TemplateManager, lang: Option<&str>, agent: Option<&str>, mission: Option<&str>, force: bool, dry_run: bool) -> Result<()>
{
    if lang.is_none() == true && agent.is_none() == true
    {
        let examples = ["--lang <language>", "--agent <agent>", "--lang <language> --agent <agent>"].map(|flags| format!("slopctl init {}", flags));
        return Err(usage_error(&manager.ui, "Must specify at least one of --lang or --agent", &examples));
    }

    let mission = mission_content(mission)?;
    let options = UpdateOptions { lang, agent, mission: mission.as_deref(), force, dry_run, ..Default::default() };

    if manager.has_global_templates() == false
    {
        // A dry run previews against the cache and never fetches, so without a cache it has nothing to show (SPEC-29).
        if dry_run == true
        {
            return Err(anyhow::anyhow!(
                "No template cache to preview against; a dry run does not download templates. Run 'slopctl templates --update' first, or init without --dry-run."
            ));
        }

        let source = resolve_source(manager, None)?;
        if source.origin == SourceOrigin::Configured
        {
            manager.ui.info("Using configured source");
        }
        manager.ui.info(&format!("Global templates not found, downloading from {}", source.display().yellow()));

        download_with_fallback(manager, &source).map_err(|e| anyhow::anyhow!("Failed to download global templates: {}", e))?;
        for defaults in [&AGENTS_COMMAND, &MODELS_COMMAND]
        {
            refresh_defaults(manager, defaults, false).map_err(|e| anyhow::anyhow!("Failed to fetch {}: {}", defaults.label, e))?;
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
    manager.ui.info(&format!("{} {}", prefix, targets.join(" with ")));

    manager.fetch_layers(true, dry_run).and_then(|()| manager.init(&options))
}

/// The actions of a catalog command (`templates`, `agents`, `models`)
#[derive(Debug, Clone, Copy)]
struct CatalogActions
{
    update:  bool,
    list:    bool,
    verify:  bool,
    /// `--verify` fails when the source cannot be reached (SPEC-08)
    strict:  bool,
    dry_run: bool
}

/// Runs `slopctl templates`: update (with the defaults catalogs and layers), then verify, then list, as requested
///
/// # Errors
///
/// Returns an error if a usage check or a requested step fails
fn run_templates(manager: &TemplateManager, actions: CatalogActions, from: Option<String>) -> Result<()>
{
    let CatalogActions { update, list, verify, strict, dry_run } = actions;
    let given = from.is_some();
    let source = require_catalog_action(&manager.ui, "templates", update, list, verify, from.as_ref()).and_then(|()| resolve_source(manager, from))?;

    if update == true
    {
        if source.origin == SourceOrigin::Configured
        {
            manager.ui.info("Using configured source");
        }
        if dry_run == true
        {
            manager.ui.info(&format!("Dry run: would update global templates from {}", source.display().yellow()));
            if let Some(fallback_url) = &source.fallback
            {
                manager.ui.info(&format!("Fallback source configured: {}", fallback_url.yellow()));
            }
            manager.ui.info(&format!("Templates would be downloaded to: {}", manager.config_dir.display().to_string().yellow()));
            refresh_defaults(manager, &AGENTS_COMMAND, true)
                .and_then(|()| refresh_defaults(manager, &MODELS_COMMAND, true))
                .and_then(|()| manager.fetch_layers(false, true))?;
            manager.ui.dry_run_complete();
        }
        else
        {
            manager.ui.info(&format!("Updating global templates from {}", source.display().yellow()));
            download_with_fallback(manager, &source)
                .and_then(|()| refresh_defaults(manager, &AGENTS_COMMAND, false))
                .and_then(|()| refresh_defaults(manager, &MODELS_COMMAND, false))
                .and_then(|()| manager.fetch_layers(false, false))?;
        }
    }
    if verify == true
    {
        let from = given.then(|| source.catalog());
        manager.verify_from(from.as_ref(), &source.catalog(), strict)?;
    }
    if list == true
    {
        manager.list_global()?;
    }
    Ok(())
}

/// Runs a parsed command against a template manager
///
/// # Arguments
///
/// * `cli` - Parsed command line
/// * `manager` - Template manager for the global template cache
/// * `prompt` - Asks for confirmations (the terminal in production)
///
/// # Errors
///
/// Returns an error if the command fails; usage errors are printed here and returned as already reported
pub fn run(cli: Cli, manager: &TemplateManager, prompt: &mut dyn Prompt) -> Result<()>
{
    // Commands that work on an existing workspace never create one where they run (SPEC-50).
    if matches!(cli.command, Commands::Update { .. } | Commands::Merge { .. } | Commands::Remove { .. } | Commands::Doctor { .. } | Commands::Diff { .. }) == true
    {
        manager.require_workspace()?;
    }
    match cli.command
    {
        | Commands::Init { lang, agent, mission, force, dry_run } => run_init(manager, lang.as_deref(), agent.as_deref(), mission.as_deref(), force, dry_run),
        | Commands::Templates { update, list, verify, strict, from, dry_run } =>
            run_templates(manager, CatalogActions { update, list, verify, strict, dry_run }, from),
        | Commands::Agents { update, list, verify, strict, from, dry_run } =>
            run_defaults_command(manager, &AGENTS_COMMAND, CatalogActions { update, list, verify, strict, dry_run }, from),
        | Commands::Remove { agent, lang, source, all, purge, force, yes, dry_run } =>
        {
            // --yes answers the confirmation; --force only widens what is deleted (SPEC-41).
            let prompt: &mut dyn Prompt = if yes == true
            {
                &mut AssumeYes
            }
            else
            {
                prompt
            };
            match (purge, source, all, agent.as_deref(), lang.as_deref())
            {
                | (true, ..) => manager.remove_purge(force, dry_run, prompt),
                | (false, Some(source), ..) => manager.remove_source(&source, force, dry_run, prompt),
                | (false, None, true, None, None) | (false, None, false, Some(_), _) | (false, None, false, _, Some(_)) =>
                    manager.remove(agent.as_deref(), lang.as_deref(), force, dry_run, prompt),
                | (false, None, true, ..) => Err(anyhow::anyhow!("Cannot specify --agent or --lang together with --all")),
                | (false, None, false, None, None) => Err(anyhow::anyhow!("Must specify at least one of --agent, --lang, --source, --all, or --purge"))
            }
        }
        | Commands::Merge { lang, agent, mission, preview, dry_run, resume, discard_partial, verbose } =>
        {
            let resolved_mission = mission_content(mission.as_deref())?;
            let partials = match (resume, discard_partial)
            {
                | (true, _) => PartialHandling::Resume,
                | (false, true) => PartialHandling::Discard,
                | (false, false) => PartialHandling::Stop
            };
            let merge_options = MergeOptions { lang: lang.as_deref(), agent: agent.as_deref(), mission: resolved_mission.as_deref(), partials };

            if dry_run == true
            {
                manager.ui.info("Dry run: previewing merge candidates");
            }
            else
            {
                manager.ui.info("AI-assisted merge of customized files");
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
        | Commands::Models { update, list, verify, strict, from, dry_run } =>
            run_defaults_command(manager, &MODELS_COMMAND, CatalogActions { update, list, verify, strict, dry_run }, from),
        | Commands::Completions { shell } =>
        {
            let shell: clap_complete::Shell = shell.into();
            generate(shell, &mut Cli::command(), "slopctl", &mut *manager.ui.stdout());
            Ok(())
        }
        | Commands::Doctor { fix, dry_run, verbose, smart } => manager.doctor(fix, dry_run, verbose, smart),
        | Commands::Diff { paths, name_only } => manager.diff(&paths, name_only),
        | Commands::Status { verbose } => manager.status(verbose),
        | Commands::Config { key, set, list, all, delete, global } => handle_config(manager, ConfigAction::from_flags(key, set, list, all, delete), global)
    }
}

#[cfg(test)] mod tests;
