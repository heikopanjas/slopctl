//! Agent and model defaults: the two single-file YAML catalogs in the config directory
//!
//! `agents --update` and `models --update` install and verify their catalogs the same way, so the
//! source handling, validation and freshness check live here once, and [`DefaultsCommand`]
//! describes each catalog command for the CLI.

use std::{fs, path::Path};

use owo_colors::OwoColorize;

use super::{CatalogSource, TemplateManager, catalog_root};
use crate::{
    Result,
    agent_defaults::{self, AGENT_DEFAULTS_FILE},
    git,
    github::{self, GitHub},
    model_defaults::{self, MODEL_DEFAULTS_FILE},
    template_layer::SourceManifest,
    ui::Mark
};

/// Manifest recording where `agent-defaults.yml` was fetched from (SPEC-08)
pub(crate) const AGENT_DEFAULTS_MANIFEST: &str = ".agent-defaults-source.yml";

/// Manifest recording where `model-defaults.yml` was fetched from (SPEC-08)
pub(crate) const MODEL_DEFAULTS_MANIFEST: &str = ".model-defaults-source.yml";

/// Default agent defaults source URL
const DEFAULT_AGENTS_SOURCE_URL: &str = "https://github.com/heikopanjas/slopctl-starter/tree/develop/defaults";

/// Default model defaults source URL
const DEFAULT_MODELS_SOURCE_URL: &str = "https://github.com/heikopanjas/slopctl-starter/tree/develop/defaults";

/// A YAML catalog stored as one file in the config directory and refreshed from a source
pub(crate) struct CatalogFile
{
    /// File name in the config directory and in the source
    pub file_name: &'static str,
    /// Manifest in the config directory recording the source the file was fetched from
    pub manifest:  &'static str,
    /// Command that refreshes the catalog, named in the freshness hint
    pub command:   &'static str,
    /// Parses and validates catalog content, returning a one-line summary
    pub validate:  fn(&str) -> Result<String>
}

impl CatalogFile
{
    /// Reads the catalog from a source, returning its content and, for a git source, the commit
    ///
    /// Sources are what template sources are (SPEC-07): a git URL (cloned at `ref`, the file in
    /// `path`), a GitHub tree URL, or a local catalog file or directory (with `path` below it).
    ///
    /// # Errors
    ///
    /// Returns an error if the source is invalid, the clone or download fails, or the file cannot be read
    pub fn fetch(&self, github: &GitHub, source: &CatalogSource) -> Result<(String, Option<String>)>
    {
        if git::is_git_url(source.uri) == true
        {
            // Creating the checkout and cloning share one error path, as for template catalogs.
            return tempfile::TempDir::new().map_err(anyhow::Error::from).and_then(|checkout| {
                let commit = git::clone_shallow(source.uri, source.git_ref, checkout.path())?;
                let file = catalog_root(checkout.path(), source.path)?.join(self.file_name);
                let content = fs::read_to_string(&file).map_err(|e| anyhow::anyhow!("Cannot read {} from {}: {}", self.file_name, source.uri, e))?;
                Ok((content, Some(commit)))
            });
        }
        require!(source.git_ref.is_none() == true, Err(anyhow::anyhow!("'ref' only applies to git sources, not to '{}'", source.uri)));
        if github::is_url(source.uri) == true
        {
            require!(
                source.path.is_none() == true,
                Err(anyhow::anyhow!("'path' does not apply to a GitHub tree URL, which already names its directory: '{}'", source.uri))
            );
            let parsed = github::parse_github_url(source.uri)
                .ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL format. Expected: https://github.com/owner/repo/tree/branch/path"))?;
            let content =
                github.download_text(&github.raw_file_url(&parsed, self.file_name)).map_err(|e| anyhow::anyhow!("Failed to download {}: {}", self.file_name, e))?;
            return Ok((content, None));
        }

        let root = catalog_root(Path::new(source.uri), source.path)?;
        let path = if root.is_file() == true
        {
            root
        }
        else
        {
            root.join(self.file_name)
        };
        let content = fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("Cannot read {}: {}", path.display(), e))?;
        Ok((content, None))
    }

    /// Validates the catalog from `source`, writes it into the config directory and records its source
    ///
    /// # Errors
    ///
    /// Returns an error if the source cannot be fetched, is invalid, or cannot be written
    pub fn install(&self, manager: &TemplateManager, source: &CatalogSource) -> Result<()>
    {
        manager.ui.info(&format!("Fetching {} from {}", self.file_name.yellow(), source.describe().yellow()));
        let (content, commit) = self.fetch(&manager.github, source)?;
        (self.validate)(&content)?;
        let config_dir = &manager.config_dir;
        let manifest = SourceManifest {
            uri: source.uri.to_string(),
            git_ref: source.git_ref.map(str::to_string),
            path: source.path.map(str::to_string),
            commit,
            fetched: (manager.now)(),
            ..Default::default()
        };
        // Writing the catalog and its manifest fail only together (a read-only cache); one error path.
        fs::create_dir_all(config_dir)
            .and_then(|()| fs::write(config_dir.join(self.file_name), content))
            .map_err(anyhow::Error::from)
            .and_then(|()| manifest.write_file(&config_dir.join(self.manifest)))
    }

    /// The source the installed catalog was fetched from, when its manifest records one
    pub fn recorded_source(&self, config_dir: &Path) -> Option<SourceManifest>
    {
        SourceManifest::read_file(&config_dir.join(self.manifest)).ok().flatten()
    }

    /// Checks that the installed catalog is valid and matches its source
    ///
    /// Without `from`, the catalog is compared with the source it was fetched from, noting when that
    /// is not the `configured` one (SPEC-08). An unreachable source is a warning unless `strict`.
    ///
    /// # Errors
    ///
    /// Returns an error naming the first issue found
    pub fn verify(&self, manager: &TemplateManager, from: Option<&CatalogSource>, configured: &CatalogSource, strict: bool) -> Result<()>
    {
        let ui = &manager.ui;
        let recorded = self.recorded_source(&manager.config_dir);
        let source = super::verify::verification_source(ui, from, recorded.as_ref().map(SourceManifest::source), configured);
        match self.check(manager, &source, strict)
        {
            | Ok(()) =>
            {
                ui.blank();
                ui.ok("All checks passed");
                Ok(())
            }
            | Err(issue) =>
            {
                ui.item(Mark::Fail, &issue);
                Err(anyhow::anyhow!("Verification failed: {}", issue))
            }
        }
    }

    /// Runs the verification steps, stopping at the first issue
    fn check(&self, manager: &TemplateManager, source: &CatalogSource, strict: bool) -> std::result::Result<(), String>
    {
        let ui = &manager.ui;
        ui.info(&format!("{} YAML", self.file_name));
        let local = fs::read_to_string(manager.config_dir.join(self.file_name)).map_err(|e| format!("cannot read local {}: {}", self.file_name, e))?;
        let summary = (self.validate)(&local).map_err(|e| format!("local {} is invalid: {}", self.file_name, e))?;
        ui.item(Mark::Ok, &summary);

        ui.info("Source freshness");
        let remote = match self.fetch(&manager.github, source)
        {
            | Ok((remote, _)) => remote,
            // The network may be down; only --strict makes an unreachable source an issue (SPEC-08).
            | Err(e) if strict == false =>
            {
                ui.item(Mark::Warn, &format!("could not compare with source {}: {}", source.describe(), e));
                return Ok(());
            }
            | Err(e) => return Err(format!("cannot fetch source {}: {}", self.file_name, e))
        };
        (self.validate)(&remote).map_err(|e| format!("source {} is invalid: {}", self.file_name, e))?;
        require!(local == remote, Err(format!("local {} differs from source; run slopctl {} --update", self.file_name, self.command)));
        ui.item(Mark::Ok, "local catalog matches source");
        Ok(())
    }
}

/// The agent defaults catalog in the config directory
const AGENT_CATALOG: CatalogFile = CatalogFile {
    file_name: AGENT_DEFAULTS_FILE,
    manifest:  AGENT_DEFAULTS_MANIFEST,
    command:   "agents",
    validate:  |content| {
        agent_defaults::parse_agent_catalog(content)
            .map(|catalog| format!("version {}, {} agent{}", catalog.version, catalog.agents.len(), crate::utils::plural(catalog.agents.len(), "", "s")))
    }
};

/// The model defaults catalog in the config directory
const MODEL_CATALOG: CatalogFile = CatalogFile {
    file_name: MODEL_DEFAULTS_FILE,
    manifest:  MODEL_DEFAULTS_MANIFEST,
    command:   "models",
    validate:  |content| {
        model_defaults::parse_model_catalog(content)
            .map(|catalog| format!("version {}, {} provider{}", catalog.version, catalog.providers.len(), crate::utils::plural(catalog.providers.len(), "", "s")))
    }
};

impl TemplateManager
{
    /// List known agent defaults
    ///
    /// # Errors
    ///
    /// Returns an error if the effective catalog cannot be loaded.
    pub fn list_agents(&self) -> Result<()>
    {
        let catalogs = self.catalogs_lenient()?;
        let catalog = &catalogs.agents;
        let source = self.config_dir.join(AGENT_DEFAULTS_FILE).display().to_string();

        self.ui.heading("Agent Defaults:");
        self.ui.item(Mark::Info, &format!("Source: {}", source.yellow()));
        self.ui.item(Mark::Info, &format!("Version: {}", catalog.version.to_string().green()));
        self.ui.blank();

        for agent in &catalog.agents
        {
            self.ui.heading(&catalogs.agent_label(&agent.name));
            if let Some(overlay) = catalogs.overlay(&agent.name)
            {
                self.ui.item(Mark::Info, &format!("origin: {}", overlay.dir.display().to_string().yellow()));
            }
            if let Some(prompt_dir) = &agent.prompt_dir
            {
                self.ui.item(Mark::Info, &format!("prompts: {}", prompt_dir.yellow()));
            }
            self.ui.item(Mark::Info, &format!("skills: {}", agent.skill_dir.yellow()));
            self.ui.item(Mark::Info, &format!("cross-client skills: {}", agent.reads_cross_client_skills.to_string().green()));
            let markers = agent.markers.join(", ");
            self.ui.item(Mark::Info, &format!("markers: {}", markers.yellow()));
        }

        Ok(())
    }

    /// List known model defaults from the catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the effective catalog cannot be loaded.
    pub fn list_models_catalog(&self) -> Result<()>
    {
        let catalog = model_defaults::load_model_catalog_from_dir(&self.config_dir).map_err(|e| anyhow::anyhow!("{}\nRun: slopctl models --update", e))?;
        let source = self.config_dir.join(MODEL_DEFAULTS_FILE).display().to_string();

        self.ui.heading("Model Defaults:");
        self.ui.item(Mark::Info, &format!("Source: {}", source.yellow()));
        self.ui.item(Mark::Info, &format!("Version: {}", catalog.version.to_string().green()));
        self.ui.blank();

        for provider in &catalog.providers
        {
            self.ui.heading(&provider.name);
            self.ui.item(Mark::Info, &format!("default model: {}", provider.default_model.yellow()));
            self.ui.item(Mark::Info, &format!("endpoint: {}", provider.endpoint.yellow()));
            self.ui.item(Mark::Info, &format!("models endpoint: {}", provider.models_endpoint.yellow()));
            if let Some(env_var) = &provider.api_key_env
            {
                self.ui.item(Mark::Info, &format!("api key env: {}", env_var.yellow()));
            }
        }

        Ok(())
    }
}

/// A defaults catalog with its own `--update`/`--verify`/`--list` command (`agents`, `models`)
pub(crate) struct DefaultsCommand
{
    /// Command name, also the config section (`agents.uri`, `agents.ref`, `agents.fallbackUri`)
    pub(crate) command:     &'static str,
    /// Human-readable name, e.g. `agent defaults`
    pub(crate) label:       &'static str,
    pub(crate) default_uri: &'static str,
    /// The catalog file, its manifest, fetching and verification
    pub(crate) catalog:     &'static CatalogFile,
    pub(crate) list:        fn(&TemplateManager) -> Result<()>
}

pub(crate) const AGENTS_COMMAND: DefaultsCommand = DefaultsCommand {
    command:     "agents",
    label:       "agent defaults",
    default_uri: DEFAULT_AGENTS_SOURCE_URL,
    catalog:     &AGENT_CATALOG,
    list:        TemplateManager::list_agents
};

pub(crate) const MODELS_COMMAND: DefaultsCommand = DefaultsCommand {
    command:     "models",
    label:       "model defaults",
    default_uri: DEFAULT_MODELS_SOURCE_URL,
    catalog:     &MODEL_CATALOG,
    list:        TemplateManager::list_models_catalog
};

#[cfg(test)] mod tests;
