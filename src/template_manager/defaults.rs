//! Agent and model defaults: the two single-file YAML catalogs in the config directory
//!
//! `agents --update` and `models --update` install and verify their catalogs the same way, so the
//! source handling, validation and freshness check live here once, and [`DefaultsCommand`]
//! describes each catalog command for the CLI.

use std::{fs, path::Path};

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{
    Result,
    agent_defaults::{self, AGENT_DEFAULTS_FILE},
    github::{self, GitHub},
    model_defaults::{self, MODEL_DEFAULTS_FILE},
    ui::{Mark, Ui}
};

/// Default agent defaults source URL
const DEFAULT_AGENTS_SOURCE_URL: &str = "https://github.com/heikopanjas/slopctl-starter/tree/develop/defaults";

/// Default model defaults source URL
const DEFAULT_MODELS_SOURCE_URL: &str = "https://github.com/heikopanjas/slopctl-starter/tree/develop/defaults";

/// A YAML catalog stored as one file in the config directory and refreshed from a source
pub(crate) struct CatalogFile
{
    /// File name in the config directory and in the source
    pub file_name: &'static str,
    /// Command that refreshes the catalog, named in the freshness hint
    pub command:   &'static str,
    /// Parses and validates catalog content, returning a one-line summary
    pub validate:  fn(&str) -> Result<String>
}

impl CatalogFile
{
    /// Reads the catalog from a GitHub URL, a catalog file, or a directory containing one
    ///
    /// # Errors
    ///
    /// Returns an error if the URL is not a GitHub URL, the download fails, or the file cannot be read
    pub fn fetch(&self, github: &GitHub, source: &str) -> Result<String>
    {
        if github::is_url(source) == true
        {
            let parsed = github::parse_github_url(source)
                .ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL format. Expected: https://github.com/owner/repo/tree/branch/path"))?;
            return github.download_text(&github.raw_file_url(&parsed, self.file_name)).map_err(|e| anyhow::anyhow!("Failed to download {}: {}", self.file_name, e));
        }

        let source_path = Path::new(source);
        let path = if source_path.is_file() == true
        {
            source_path.to_path_buf()
        }
        else
        {
            source_path.join(self.file_name)
        };
        fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("Cannot read {}: {}", path.display(), e))
    }

    /// Validates the catalog from `source` and writes it into `config_dir`
    ///
    /// # Errors
    ///
    /// Returns an error if the source cannot be fetched, is invalid, or cannot be written
    pub fn install(&self, ui: &Ui, github: &GitHub, config_dir: &Path, source: &str) -> Result<()>
    {
        ui.info(&format!("Fetching {} from {}", self.file_name.yellow(), source.yellow()));
        let content = self.fetch(github, source)?;
        (self.validate)(&content)?;
        fs::create_dir_all(config_dir).and_then(|()| fs::write(config_dir.join(self.file_name), content))?;
        Ok(())
    }

    /// Checks that the installed catalog is valid and matches its source
    ///
    /// # Errors
    ///
    /// Returns an error naming the first issue found
    pub fn verify(&self, ui: &Ui, github: &GitHub, config_dir: &Path, source: &str) -> Result<()>
    {
        match self.check(ui, github, config_dir, source)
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
    fn check(&self, ui: &Ui, github: &GitHub, config_dir: &Path, source: &str) -> std::result::Result<(), String>
    {
        ui.info(&format!("{} YAML", self.file_name));
        let local = fs::read_to_string(config_dir.join(self.file_name)).map_err(|e| format!("cannot read local {}: {}", self.file_name, e))?;
        let summary = (self.validate)(&local).map_err(|e| format!("local {} is invalid: {}", self.file_name, e))?;
        ui.item(Mark::Ok, &summary);

        ui.info("Source freshness");
        let remote = self.fetch(github, source).map_err(|e| format!("cannot fetch source {}: {}", self.file_name, e))?;
        (self.validate)(&remote).map_err(|e| format!("source {} is invalid: {}", self.file_name, e))?;
        require!(local == remote, Err(format!("local {} differs from source; run slopctl {} --update", self.file_name, self.command)));
        ui.item(Mark::Ok, "local catalog matches source");
        Ok(())
    }
}

/// The agent defaults catalog in the config directory
const AGENT_CATALOG: CatalogFile = CatalogFile {
    file_name: AGENT_DEFAULTS_FILE,
    command:   "agents",
    validate:  |content| {
        agent_defaults::parse_agent_catalog(content)
            .map(|catalog| format!("version {}, {} agent{}", catalog.version, catalog.agents.len(), crate::utils::plural(catalog.agents.len(), "", "s")))
    }
};

/// The model defaults catalog in the config directory
const MODEL_CATALOG: CatalogFile = CatalogFile {
    file_name: MODEL_DEFAULTS_FILE,
    command:   "models",
    validate:  |content| {
        model_defaults::parse_model_catalog(content)
            .map(|catalog| format!("version {}, {} provider{}", catalog.version, catalog.providers.len(), crate::utils::plural(catalog.providers.len(), "", "s")))
    }
};

impl TemplateManager
{
    /// Returns true if the global agent defaults catalog exists
    pub fn has_agent_defaults(&self) -> bool
    {
        self.config_dir.join(AGENT_DEFAULTS_FILE).exists()
    }

    /// Downloads or copies agent defaults from a source
    ///
    /// Supports the same source forms as templates: GitHub URL or local path.
    ///
    /// # Errors
    ///
    /// Returns an error if the source cannot be read, copied, downloaded, or parsed.
    pub fn download_or_copy_agent_defaults(&self, source: &str) -> Result<()>
    {
        AGENT_CATALOG.install(&self.ui, &self.github, &self.config_dir, source)
    }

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
            self.ui.item(Mark::Info, &format!("prompts: {}", agent.prompt_dir.yellow()));
            self.ui.item(Mark::Info, &format!("skills: {}", agent.skill_dir.yellow()));
            if let Some(userprofile_skill_dir) = &agent.userprofile_skill_dir
            {
                self.ui.item(Mark::Info, &format!("userprofile skills: {}", userprofile_skill_dir.yellow()));
            }
            self.ui.item(Mark::Info, &format!("cross-client skills: {}", agent.reads_cross_client_skills.to_string().green()));
            let markers = agent.markers.join(", ");
            self.ui.item(Mark::Info, &format!("markers: {}", markers.yellow()));
        }

        Ok(())
    }

    /// Verify local agent defaults for YAML validity and source freshness
    ///
    /// # Arguments
    ///
    /// * `source` - URL or local path used as the agent defaults source
    ///
    /// # Errors
    ///
    /// Returns an error summarising the number of issues found.
    pub fn verify_agents(&self, source: &str) -> Result<()>
    {
        AGENT_CATALOG.verify(&self.ui, &self.github, &self.config_dir, source)
    }

    /// Returns true if the global model defaults catalog exists
    pub fn has_model_defaults(&self) -> bool
    {
        self.config_dir.join(MODEL_DEFAULTS_FILE).exists()
    }

    /// Downloads or copies model defaults from a source
    ///
    /// Supports the same source forms as templates: GitHub URL or local path.
    ///
    /// # Errors
    ///
    /// Returns an error if the source cannot be read, copied, downloaded, or parsed.
    pub fn download_or_copy_model_defaults(&self, source: &str) -> Result<()>
    {
        MODEL_CATALOG.install(&self.ui, &self.github, &self.config_dir, source)
    }

    /// List known model defaults from the catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the effective catalog cannot be loaded.
    pub fn list_models_catalog(&self) -> Result<()>
    {
        let catalog = model_defaults::load_model_catalog_from_dir(&self.config_dir)?;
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

    /// Verify local model defaults for YAML validity and source freshness
    ///
    /// # Arguments
    ///
    /// * `source` - URL or local path used as the model defaults source
    ///
    /// # Errors
    ///
    /// Returns an error summarising the number of issues found.
    pub fn verify_models(&self, source: &str) -> Result<()>
    {
        MODEL_CATALOG.verify(&self.ui, &self.github, &self.config_dir, source)
    }
}

/// A defaults catalog with its own `--update`/`--verify`/`--list` command (`agents`, `models`)
pub(crate) struct DefaultsCommand
{
    /// Command name, also the config key prefix (`agents.uri`, `agents.fallbackUri`)
    pub(crate) command:     &'static str,
    /// Human-readable name, e.g. `agent defaults`
    pub(crate) label:       &'static str,
    /// Catalog file in the template cache
    pub(crate) file:        &'static str,
    pub(crate) default_uri: &'static str,
    pub(crate) installed:   fn(&TemplateManager) -> bool,
    pub(crate) install:     fn(&TemplateManager, &str) -> Result<()>,
    pub(crate) verify:      fn(&TemplateManager, &str) -> Result<()>,
    pub(crate) list:        fn(&TemplateManager) -> Result<()>
}

pub(crate) const AGENTS_COMMAND: DefaultsCommand = DefaultsCommand {
    command:     "agents",
    label:       "agent defaults",
    file:        AGENT_DEFAULTS_FILE,
    default_uri: DEFAULT_AGENTS_SOURCE_URL,
    installed:   TemplateManager::has_agent_defaults,
    install:     TemplateManager::download_or_copy_agent_defaults,
    verify:      TemplateManager::verify_agents,
    list:        TemplateManager::list_agents
};

pub(crate) const MODELS_COMMAND: DefaultsCommand = DefaultsCommand {
    command:     "models",
    label:       "model defaults",
    file:        MODEL_DEFAULTS_FILE,
    default_uri: DEFAULT_MODELS_SOURCE_URL,
    installed:   TemplateManager::has_model_defaults,
    install:     TemplateManager::download_or_copy_model_defaults,
    verify:      TemplateManager::verify_models,
    list:        TemplateManager::list_models_catalog
};

#[cfg(test)] mod tests;
