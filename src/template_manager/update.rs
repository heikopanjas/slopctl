//! Template update command

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{Result, file_tracker::FileTracker, template_engine};

impl TemplateManager
{
    /// Updates local templates from global storage
    ///
    /// This method detects the template version and dispatches to the
    /// appropriate template engine for processing.
    ///
    /// # Arguments
    ///
    /// * `options` - Aggregated CLI parameters for the update operation
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - Global templates don't exist
    /// - Neither a language nor an agent is requested
    /// - Template version is unsupported
    /// - Template generation fails
    pub fn update(&self, options: &template_engine::UpdateOptions) -> Result<()>
    {
        require!(
            self.has_global_templates() == true,
            Err(anyhow::anyhow!("Global templates not found. Please run 'slopctl templates --update' first to download templates."))
        );
        require!(options.lang.is_some() == true || options.agent.is_some() == true, Err(anyhow::anyhow!("Specify at least one of --lang or --agent")));

        let workspace = &self.workspace;
        let _ = self.try_migrate_tracker(workspace, options.dry_run == false);

        // No-op re-init guard: when everything requested is already installed (per the
        // tracker, not agent-created marker dirs), init has nothing new to do; the
        // explicit refresh path is 'slopctl update'. --force bypasses for reinstalls.
        if options.force == false
        {
            let tracker = FileTracker::new(workspace)?;
            let lang_new = options.lang.is_some_and(|lang| tracker.get_installed_languages().iter().any(|installed| installed == lang) == false);
            let agent_new = options.agent.is_some_and(|agent| tracker.get_installed_agents().iter().any(|installed| installed == agent) == false);
            if lang_new == false && agent_new == false
            {
                let requested: Vec<String> =
                    options.agent.map(|agent| format!("agent '{}'", agent)).into_iter().chain(options.lang.map(|lang| format!("language '{}'", lang))).collect();
                return Err(anyhow::anyhow!(
                    "Workspace is already initialized with {}.\nUse 'slopctl update' to refresh templates, 'slopctl merge' to combine customized files, or --force \
                     to reinstall.",
                    requested.join(" and ")
                ));
            }
        }

        let config = template_engine::load_template_config(&self.config_dir)?;
        let version = config.version;

        match version
        {
            | 1 => Err(anyhow::anyhow!(
                "V1 templates are no longer supported. Migrate to V5: slopctl config --set templates.uri https://github.com/heikopanjas/slopctl-starter/tree/develop/templates"
            )),
            | 2..=5 =>
            {
                if options.lang.is_some() && options.agent.is_some()
                {
                    println!("{} Installing language setup + agent-specific files", "→".blue());
                }
                else if options.lang.is_some()
                {
                    println!("{} Installing language setup", "→".blue());
                }
                else
                {
                    println!("{} Installing agent-specific files", "→".blue());
                }

                let catalogs = crate::agent_overlay::load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), workspace)?;
                let engine = crate::template_engine::TemplateEngine::new(self);
                engine.update(options, &catalogs)
            }
            | _ => Err(anyhow::anyhow!("Unsupported template version: {}. Please update slopctl to the latest version.", version))
        }
    }
}

#[cfg(test)] mod tests;
