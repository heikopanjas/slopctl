//! Template update command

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
        self.require_global_templates()?;

        let workspace = &self.workspace;
        let _ = self.try_migrate_tracker(options.dry_run == false);

        // No-op re-init guard: when everything requested is already installed (per the
        // tracker, not agent-created marker dirs), init has nothing new to do; the
        // explicit refresh path is 'slopctl update'. --force bypasses for reinstalls.
        if options.force == false
        {
            let tracker = FileTracker::open(workspace, &self.ui, self.now)?;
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

        let config = crate::bom::TemplateConfig::load(&self.config_dir)?;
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
                    self.ui.info("Installing language setup + agent-specific files");
                }
                else if options.lang.is_some()
                {
                    self.ui.info("Installing language setup");
                }
                else
                {
                    self.ui.info("Installing agent-specific files");
                }

                let catalogs = self.catalogs()?;
                let engine = crate::template_engine::TemplateEngine::new(self);
                engine.update(options, &catalogs)
            }
            | _ => Err(anyhow::anyhow!("Unsupported template version: {}. Please update slopctl to the latest version.", version))
        }
    }
}

#[cfg(test)] mod tests;
