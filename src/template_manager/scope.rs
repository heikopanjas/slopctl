//! The language and agent scope of a workspace, and the resolution of every target it should have

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf}
};

use super::TemplateManager;
use crate::{
    Result, agent_defaults,
    agent_overlay::EffectiveCatalogs,
    file_tracker::{FileTracker, Owner},
    template_engine::{PartialSelectors, ResolvedFiles, TemplateEngine, UpdateOptions},
    utils::normalize_path
};

impl TemplateManager
{
    /// Resolves the full template set for every (language, agent) scope of a workspace
    ///
    /// Languages default to every tracker-installed language still in the catalog and agents to
    /// every detected agent; `lang`/`agent` narrow the scope. `partial` limits resolution to the
    /// selected files and skills (`update --file`/`--skill`). Shared by `update` and `doctor` so
    /// both agree on which targets the current catalog provides. AGENTS.md never appears in the
    /// file sets; it is carried in the resolved context and updated only through `merge`.
    ///
    /// # Errors
    ///
    /// Returns an error if a scope override is unknown or resolution fails
    pub(super) fn resolve_workspace_sets(
        &self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, lang: Option<&str>, agent: Option<&str>, partial: Option<&PartialSelectors>
    ) -> Result<Vec<ResolvedFiles>>
    {
        let config = &catalogs.templates;
        // Language scope: an explicit override must exist in the catalog and be installed,
        // since only init installs a language (SPEC-31); otherwise refresh every installed
        // language that is still present in the catalog.
        let effective_langs: Vec<Option<String>> = match lang
        {
            | Some(l) =>
            {
                catalogs.require_known_language(l)?;
                tracker.require_installed(Owner::Lang, l)?;
                vec![Some(l.to_string())]
            }
            | None =>
            {
                let installed: Vec<Option<String>> = tracker.get_installed_languages().into_iter().filter(|l| config.languages.contains_key(l)).map(Some).collect();
                if installed.is_empty() == true
                {
                    vec![None]
                }
                else
                {
                    installed
                }
            }
        };

        let effective_agents = effective_agent_scope(agent, catalogs, &self.workspace)?;

        let engine = TemplateEngine::new(self);
        let installed_languages = tracker.get_installed_languages();
        let mut resolved_sets: Vec<ResolvedFiles> = Vec::with_capacity(effective_langs.len() * effective_agents.len());
        for lang_opt in &effective_langs
        {
            for agent_opt in &effective_agents
            {
                let options = UpdateOptions {
                    lang: lang_opt.as_deref(),
                    agent: agent_opt.as_deref(),
                    partial,
                    local_cache_only: true,
                    installed_languages: &installed_languages,
                    ..Default::default()
                };
                resolved_sets.push(engine.resolve_all_files_with(&options, catalogs)?);
            }
        }

        Ok(resolved_sets)
    }
}

/// Resolves the effective agent scope for update commands
///
/// An explicit override must exist in both catalogs (including overlays); otherwise detected agents present
/// in the catalog are used, falling back to a single agent-less pass.
pub(super) fn effective_agent_scope(agent: Option<&str>, catalogs: &EffectiveCatalogs, workspace: &Path) -> Result<Vec<Option<String>>>
{
    let config = &catalogs.templates;
    match agent
    {
        | Some(a) =>
        {
            catalogs.require_known_agent(a)?;
            Ok(vec![Some(a.to_string())])
        }
        | None =>
        {
            let detected: Vec<Option<String>> = agent_defaults::detect_all_installed_agents_from_catalog(&catalogs.agents, workspace)
                .into_iter()
                .filter(|name| config.agents.contains_key(name))
                .map(Some)
                .collect();
            if detected.is_empty() == true
            {
                Ok(vec![None])
            }
            else
            {
                Ok(detected)
            }
        }
    }
}

/// Every target the resolved sets provide, normalized
pub(super) fn target_set(sets: &[ResolvedFiles]) -> BTreeSet<PathBuf>
{
    sets.iter().flat_map(|set| set.files.iter().map(|entry| normalize_path(&entry.target))).collect()
}
