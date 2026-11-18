//! Agent defaults catalog command

use owo_colors::OwoColorize;

use super::{TemplateManager, catalog_file::CatalogFile};
use crate::{
    Result,
    agent_defaults::{self, AGENT_DEFAULTS_FILE},
    agent_overlay::load_effective_catalogs_lenient
};

/// The agent defaults catalog in the config directory
const AGENT_CATALOG: CatalogFile = CatalogFile {
    file_name: AGENT_DEFAULTS_FILE,
    command:   "agents",
    validate:  |content| agent_defaults::parse_agent_catalog(content).map(|catalog| format!("version {}, {} agent(s)", catalog.version, catalog.agents.len()))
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
        AGENT_CATALOG.install(&self.github, &self.config_dir, source)
    }

    /// List known agent defaults
    ///
    /// # Errors
    ///
    /// Returns an error if the effective catalog cannot be loaded.
    pub fn list_agents(&self) -> Result<()>
    {
        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), &self.workspace)?;
        let catalog = &catalogs.agents;
        let source = self.config_dir.join(AGENT_DEFAULTS_FILE).display().to_string();

        println!("{}", "Agent Defaults:".bold());
        println!("  {} Source: {}", "→".blue(), source.yellow());
        println!("  {} Version: {}", "→".blue(), catalog.version.to_string().green());
        println!();

        for agent in &catalog.agents
        {
            println!("{}", catalogs.agent_label(&agent.name).bold());
            if let Some(overlay) = catalogs.overlay(&agent.name)
            {
                println!("  {} origin: {}", "→".blue(), overlay.dir.display().to_string().yellow());
            }
            println!("  {} prompts: {}", "→".blue(), agent.prompt_dir.yellow());
            println!("  {} skills: {}", "→".blue(), agent.skill_dir.yellow());
            if let Some(userprofile_skill_dir) = &agent.userprofile_skill_dir
            {
                println!("  {} userprofile skills: {}", "→".blue(), userprofile_skill_dir.yellow());
            }
            println!("  {} cross-client skills: {}", "→".blue(), agent.reads_cross_client_skills.to_string().green());
            let markers = agent.markers.join(", ");
            println!("  {} markers: {}", "→".blue(), markers.yellow());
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
        AGENT_CATALOG.verify(&self.github, &self.config_dir, source)
    }
}

#[cfg(test)] mod tests;
