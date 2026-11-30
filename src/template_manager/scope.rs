//! The language and agent scope of a workspace, and the resolution of every target it should have

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf
};

use super::TemplateManager;
use crate::{
    Result,
    agent_overlay::EffectiveCatalogs,
    bom::TemplateConfig,
    file_tracker::{FileTracker, Owner},
    template_engine::{PartialSelectors, ResolvedFile, ResolvedFiles, TemplateEngine, UpdateOptions},
    utils::normalize_path
};

impl TemplateManager
{
    /// Resolves the full template set for every (language, agent) scope of a workspace
    ///
    /// Languages and agents default to every tracker-installed one still in the catalog;
    /// `lang`/`agent` narrow the scope and must be installed (SPEC-31, SPEC-19). `partial` limits resolution to the
    /// selected files and skills (`update --file`/`--skill`). Shared by `update` and `doctor` so
    /// both agree on which targets the current catalog provides. AGENTS.md never appears in the
    /// file sets; it is carried in the resolved context and updated only through `merge`.
    ///
    /// # Errors
    ///
    /// Returns an error if a scope override is unknown or not installed, or resolution fails
    pub(super) fn resolve_workspace_sets(
        &self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, lang: Option<&str>, agent: Option<&str>, partial: Option<&PartialSelectors>
    ) -> Result<Vec<ResolvedFiles>>
    {
        let installed_languages = tracker.get_installed_languages();
        let installed_agents = tracker.get_installed_agents();
        let effective_langs = effective_language_scope(lang, catalogs, &installed_languages)?;
        let effective_agents = effective_agent_scope(agent, catalogs, &installed_agents)?;

        let engine = TemplateEngine::new(self);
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
                    installed_agents: &installed_agents,
                    ..Default::default()
                };
                resolved_sets.push(engine.resolve_all_files_with(&options, catalogs)?);
            }
        }

        Ok(resolved_sets)
    }
}

/// Resolves the effective language scope for update and merge
///
/// An explicit override must exist in the catalog and be installed, since only `init` installs a
/// language (SPEC-31); otherwise every installed language still in the catalog is used (SPEC-36),
/// falling back to a single language-less pass.
///
/// # Errors
///
/// Returns an error if the override is unknown or not installed
pub(super) fn effective_language_scope(lang: Option<&str>, catalogs: &EffectiveCatalogs, installed_languages: &[String]) -> Result<Vec<Option<String>>>
{
    match lang
    {
        | Some(l) =>
        {
            catalogs.require_known_language(l)?;
            Owner::Lang.require_installed(installed_languages, l)?;
            Ok(vec![Some(l.to_string())])
        }
        | None =>
        {
            let installed: Vec<Option<String>> =
                installed_languages.iter().filter(|l| catalogs.templates.languages.contains_key(*l) == true).cloned().map(Some).collect();
            if installed.is_empty() == true
            {
                Ok(vec![None])
            }
            else
            {
                Ok(installed)
            }
        }
    }
}

/// Resolves the effective agent scope for update and merge
///
/// An explicit override must exist in both catalogs (including overlays) and be installed;
/// otherwise every installed agent present in the catalog is used, falling back to a single
/// agent-less pass. Marker directories play no part: an agent the user merely ran in the
/// workspace is not installed (SPEC-19).
///
/// # Errors
///
/// Returns an error if the override is unknown or not installed
pub(super) fn effective_agent_scope(agent: Option<&str>, catalogs: &EffectiveCatalogs, installed_agents: &[String]) -> Result<Vec<Option<String>>>
{
    let config = &catalogs.templates;
    match agent
    {
        | Some(a) =>
        {
            catalogs.require_known_agent(a)?;
            Owner::Agent.require_installed(installed_agents, a)?;
            Ok(vec![Some(a.to_string())])
        }
        | None =>
        {
            let installed: Vec<Option<String>> = installed_agents.iter().filter(|name| config.agents.contains_key(*name)).cloned().map(Some).collect();
            if installed.is_empty() == true
            {
                Ok(vec![None])
            }
            else
            {
                Ok(installed)
            }
        }
    }
}

/// Every target the resolved sets provide, normalized
pub(super) fn target_set(sets: &[ResolvedFiles]) -> BTreeSet<PathBuf>
{
    sets.iter().flat_map(|set| set.files.iter().map(|entry| normalize_path(&entry.target))).collect()
}

/// The resolved entries of a workspace scope keyed by normalized target
///
/// The sets of a scope resolve shared files more than once; identical sources collapse into one
/// entry, but two different sources for one target are a conflict, as in `init`'s preflight (SPEC-34).
///
/// # Errors
///
/// Returns an error naming both sources and their owners when two sets write one target differently
pub(super) fn candidates_of(sets: &[ResolvedFiles]) -> Result<BTreeMap<PathBuf, &ResolvedFile>>
{
    let mut candidates: BTreeMap<PathBuf, &ResolvedFile> = BTreeMap::new();
    for entry in sets.iter().flat_map(|set| &set.files)
    {
        let target = normalize_path(&entry.target);
        match candidates.get(&target)
        {
            | Some(existing) if existing.source != entry.source =>
            {
                return Err(anyhow::anyhow!(
                    "duplicate target '{}': '{}' ({}) and '{}' ({}) both write to the same file",
                    target.display(),
                    existing.source.display(),
                    owner_names(existing),
                    entry.source.display(),
                    owner_names(entry)
                ));
            }
            | Some(_) =>
            {}
            | None =>
            {
                candidates.insert(target, entry);
            }
        }
    }
    Ok(candidates)
}

/// The languages and agents an entry is resolved for, or `workspace` when it has none
fn owner_names(entry: &ResolvedFile) -> String
{
    let names: Vec<&str> = entry.provenance.lang.iter().chain(&entry.provenance.agent).map(String::as_str).collect();
    if names.is_empty() == true
    {
        "workspace".to_string()
    }
    else
    {
        names.join(", ")
    }
}

/// Every skill name the catalog knows, in any skill list
///
/// Reconciliation only judges copies of these skills; a skill that left the catalog is an
/// orphan that `doctor` reports and `remove` cleans up.
pub(super) fn catalog_skill_names(config: &TemplateConfig) -> BTreeSet<String>
{
    config.skill_lists().flatten().map(|skill| skill.derive_name().to_string()).collect()
}

/// Tracked copies of the `names` skills that the placement (`desired`) no longer contains
///
/// `desired` is always the complete placement of the workspace, never a narrowed scope
/// (SPEC-22). Files outside the workspace, left by slopctl versions that installed into the
/// home directory, are never stale: other projects may use them (SPEC-25).
pub(super) fn stale_skill_copies(tracker: &FileTracker, names: &BTreeSet<String>, desired: &BTreeSet<PathBuf>) -> Vec<PathBuf>
{
    let mut stale: Vec<PathBuf> = tracker
        .absolute_entries_by_category("skill")
        .map(|(path, _)| normalize_path(&path))
        .filter(|path| {
            TemplateManager::extract_skill_name_from_path(path).is_some_and(|name| names.contains(&name)) == true &&
                desired.contains(path) == false &&
                tracker.is_outside_workspace(path) == false
        })
        .collect();
    stale.sort();
    stale.dedup();
    stale
}

/// Records the placement owners on every tracked skill copy among `entries`; true when any changed
pub(super) fn assign_skill_owners(tracker: &mut FileTracker, entries: &[&ResolvedFile]) -> bool
{
    entries
        .iter()
        .filter(|entry| entry.provenance.category == "skill")
        .map(|entry| tracker.assign_owners(&entry.target, &entry.provenance))
        .filter(|changed| *changed == true)
        .count() >
        0
}
