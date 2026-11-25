//! Agent defaults catalog command

use owo_colors::OwoColorize;

use super::{TemplateManager, catalog_file::CatalogFile};
use crate::{
    Result,
    agent_defaults::{self, AGENT_DEFAULTS_FILE},
    agent_overlay::load_effective_catalogs_lenient,
    ui::Mark
};

/// The agent defaults catalog in the config directory
const AGENT_CATALOG: CatalogFile = CatalogFile {
    file_name: AGENT_DEFAULTS_FILE,
    command:   "agents",
    validate:  |content| {
        agent_defaults::parse_agent_catalog(content)
            .map(|catalog| format!("version {}, {} agent{}", catalog.version, catalog.agents.len(), crate::utils::plural(catalog.agents.len(), "", "s")))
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
        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), &self.workspace)?;
        self.ui.warnings(&catalogs.warnings);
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
}

#[cfg(test)] mod tests;
