//! Partial update command: refresh individual template files or skills

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{
    Result, agent_defaults,
    agent_overlay::{EffectiveCatalogs, load_effective_catalogs},
    file_tracker::{FileStatus, FileTracker},
    template_engine::{self, PartialSelectors, ResolvedFile, ResolvedFiles, TemplateEngine, UpdateOptions, normalize_path},
    ui::{Mark, Ui}
};

impl TemplateManager
{
    /// Refreshes individual template files or skills from the global catalog
    ///
    /// Unlike `init`, which installs a language's complete file set, this refreshes
    /// only the selected targets from the local global template cache (no remote fetches).
    /// It uses scoped `TemplateEngine::resolve_all_files()` so only matching files/skills
    /// are resolved, while routing (native vs cross-client skill dirs, includes, shared
    /// groups) matches what `init` produced. Selected targets are overwritten directly; a locally
    /// customized or untracked target is skipped unless `force` is set. When a skill
    /// is refreshed, slopctl-managed files removed upstream are pruned from disk and
    /// the tracker; user-added untracked files inside the skill directory are preserved.
    ///
    /// # Arguments
    ///
    /// * `files` - Workspace file paths to refresh
    /// * `skills` - Skill names to refresh
    /// * `lang` - Language scope override (defaults to the installed language)
    /// * `agent` - Agent scope override (defaults to detected agents)
    /// * `force` - Overwrite customized or untracked files
    /// * `dry_run` - Preview changes without applying them
    ///
    /// # Errors
    ///
    /// Returns an error if global templates are missing, a scope override is unknown,
    /// a selector matches nothing, a customized file is targeted without `force`, or
    /// file I/O fails
    pub fn update_partial(&self, files: &[String], skills: &[String], lang: Option<&str>, agent: Option<&str>, force: bool, dry_run: bool) -> Result<()>
    {
        require!(
            self.has_global_templates() == true,
            Err(anyhow::anyhow!("Global templates not found. Please run 'slopctl templates --update' first to download templates."))
        );

        let workspace = &self.workspace;
        let _ = self.try_migrate_tracker(workspace, dry_run == false);

        let catalogs = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), workspace)?;
        let config = &catalogs.templates;

        // Resolve language scope: explicit override must exist; an auto-detected stale
        // language is quietly dropped so resolution still covers agent/top-level targets.
        let mut tracker = FileTracker::open(workspace, &self.ui, self.now)?;
        let effective_lang = match lang
        {
            | Some(l) =>
            {
                require!(
                    config.languages.contains_key(l) == true,
                    Err(anyhow::anyhow!("Language '{}' not found in templates.yml.\nAvailable languages: {}", l, sorted_keys(config.languages.keys())))
                );
                Some(l.to_string())
            }
            | None => tracker.get_installed_language().filter(|l| config.languages.contains_key(l))
        };

        let effective_agents = effective_agent_scope(agent, &catalogs, workspace)?;

        // Build partial selectors and resolve only matching targets from the local cache.
        let file_selectors: HashSet<String> = files.iter().cloned().collect();
        let skill_selectors: HashSet<String> = skills.iter().cloned().collect();
        let partial = PartialSelectors { files: &file_selectors, skills: &skill_selectors };

        // Build the candidate universe by resolving each effective agent scope and
        // unioning the results. The owned `ResolvedFiles` values are retained so their
        // temp directories (GitHub-downloaded sources) survive until the copy phase.
        let engine = TemplateEngine::new(self);
        let mut resolved_sets: Vec<ResolvedFiles> = Vec::with_capacity(effective_agents.len());
        for agent_opt in &effective_agents
        {
            let options = UpdateOptions {
                lang: effective_lang.as_deref(),
                agent: agent_opt.as_deref(),
                mission: None,
                force,
                dry_run,
                partial: Some(&partial),
                local_cache_only: true
            };
            resolved_sets.push(engine.resolve_all_files_with(&options, &catalogs)?);
        }

        let main_target = resolved_sets.first().map(|set| normalize_path(&set.context.target));

        let mut candidates: BTreeMap<PathBuf, &ResolvedFile> = BTreeMap::new();
        for set in &resolved_sets
        {
            for entry in &set.files
            {
                candidates.insert(normalize_path(&entry.target), entry);
            }
        }

        let mut selected: BTreeMap<PathBuf, &ResolvedFile> = BTreeMap::new();
        let mut unmatched: Vec<String> = Vec::new();

        for requested in files
        {
            let raw = Path::new(requested);
            let resolved = if raw.is_absolute() == true
            {
                normalize_path(raw)
            }
            else
            {
                normalize_path(&workspace.join(raw))
            };

            if main_target.as_ref() == Some(&resolved)
            {
                return Err(anyhow::anyhow!(
                    "'{}' is the merged AGENTS.md and cannot be refreshed as a single file. Use 'slopctl merge' or 'slopctl init' instead.", requested
                ));
            }

            if let Some(entry) = candidates.get(&resolved)
            {
                // Checked against the template source (not the on-disk target) so this
                // blocks the selector unconditionally, the same way AGENTS.md is blocked
                // above regardless of local state; 'merge' is the only refresh path.
                if template_engine::file_contains_changelog_marker(&entry.source) == true
                {
                    return Err(anyhow::anyhow!(
                        "'{}' holds a user-owned changelog log and cannot be refreshed as a single file. Use 'slopctl merge' instead.", requested
                    ));
                }
                selected.insert(resolved, entry);
            }
            else if let Some(skill_name) = skill_name_of(&resolved)
            {
                // Skills are refreshed as whole units so upstream-removed files get pruned.
                return Err(anyhow::anyhow!(
                    "'{}' is part of skill '{}' and cannot be refreshed as a single file. Use 'slopctl update --skill {}' instead.", requested, skill_name, skill_name
                ));
            }
            else
            {
                unmatched.push(format!("file '{}'", requested));
            }
        }

        for requested in skills
        {
            let mut matched = false;
            for (target, entry) in &candidates
            {
                if skill_name_of(target).as_deref() == Some(requested.as_str())
                {
                    selected.insert(target.clone(), entry);
                    matched = true;
                }
            }
            if matched == false
            {
                unmatched.push(format!("skill '{}'", requested));
            }
        }

        if unmatched.is_empty() == false
        {
            return Err(anyhow::anyhow!(
                "No template match for: {}.\n\nAvailable files:\n{}\n\nAvailable skills:\n{}",
                unmatched.join(", "),
                available_list(available_files(&candidates, workspace)),
                available_list(available_skills(&candidates))
            ));
        }

        let desired = self.desired_targets(&catalogs, &tracker, workspace, force, dry_run)?;
        let stale = collect_stale_skill_files(&tracker, workspace, skills, &selected, &desired, agent.is_some() == true || lang.is_some() == true);

        // Guard customized or untracked targets unless forced.
        let mut blocked: Vec<String> = Vec::new();
        for target in selected.keys().chain(stale.iter())
        {
            if target.exists() == true && force == false
            {
                match tracker.check_modification(target)?
                {
                    | FileStatus::Modified | FileStatus::Merged | FileStatus::NotTracked => blocked.push(display_path(target, workspace)),
                    | FileStatus::Unmodified | FileStatus::Deleted =>
                    {}
                }
            }
        }

        if blocked.is_empty() == false
        {
            let details = blocked.iter().map(|path| format!("- {}", path)).collect::<Vec<_>>().join("\n");
            return Err(anyhow::anyhow!("The following targets are customized or untracked:\n{}\n\nUse --force to overwrite them.", details));
        }

        let to_refresh: Vec<(&PathBuf, &ResolvedFile)> = selected.iter().map(|(target, entry)| (target, *entry)).collect();
        let stale: Vec<&PathBuf> = stale.iter().collect();
        if dry_run == true
        {
            report_dry_run(&self.ui, &to_refresh, &stale, workspace);
            return Ok(());
        }

        self.ui.info("Refreshing selected templates");
        apply_refresh(&self.ui, &mut tracker, workspace, config.version, &to_refresh, &stale)?;
        self.ui.ok("Refresh complete.");
        Ok(())
    }

    /// Refreshes the whole workspace from the global catalog
    ///
    /// Invoked by `slopctl update` without `--file`/`--skill` selectors. Resolves the
    /// full template set for every installed language and detected agent (overridable
    /// via `lang`/`agent`), then brings the workspace up to the cached template state:
    /// missing and deleted files are restored, unmodified files are overwritten, and
    /// locally modified or untracked files are skipped with a report unless `force`
    /// is set. Tracked skill files removed upstream are pruned; user-added files are
    /// preserved. AGENTS.md is never refreshed here; `slopctl merge` is its update path.
    ///
    /// # Arguments
    ///
    /// * `lang` - Language scope override (defaults to all installed languages)
    /// * `agent` - Agent scope override (defaults to detected agents)
    /// * `force` - Also overwrite customized or untracked files
    /// * `dry_run` - Preview changes without applying them
    ///
    /// # Errors
    ///
    /// Returns an error if global templates are missing, a scope override is unknown,
    /// or file I/O fails
    pub fn update_full(&self, lang: Option<&str>, agent: Option<&str>, force: bool, dry_run: bool) -> Result<()>
    {
        require!(
            self.has_global_templates() == true,
            Err(anyhow::anyhow!("Global templates not found. Please run 'slopctl templates --update' first to download templates."))
        );

        let workspace = &self.workspace;
        let _ = self.try_migrate_tracker(workspace, dry_run == false);

        let catalogs = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), workspace)?;
        let config = &catalogs.templates;
        let mut tracker = FileTracker::open(workspace, &self.ui, self.now)?;

        // An explicitly requested agent must already be tracker-installed: --agent narrows
        // scope, it never authorizes creating that agent's files (see the candidate-loop
        // gate below). Marker-detected scope (agent omitted) is unaffected.
        if let Some(name) = agent &&
            tracker.get_installed_agents().iter().any(|installed| installed == name) == false
        {
            return Err(anyhow::anyhow!("Agent '{}' is not installed in this workspace.\nUse 'slopctl init --agent {}' to install it.", name, name));
        }

        // The narrowed scope resolves first, so an unknown --lang is reported before anything else.
        let narrowed = lang.is_some() == true || agent.is_some() == true;
        let narrowed_sets = if narrowed == true
        {
            Some(self.resolve_workspace_sets(&catalogs, &tracker, workspace, lang, agent, force, dry_run)?)
        }
        else
        {
            None
        };
        let workspace_sets = self.resolve_workspace_sets(&catalogs, &tracker, workspace, None, None, force, dry_run)?;
        let resolved_sets = narrowed_sets.as_ref().unwrap_or(&workspace_sets);

        let mut candidates: BTreeMap<PathBuf, &ResolvedFile> = BTreeMap::new();
        for set in resolved_sets
        {
            for entry in &set.files
            {
                candidates.insert(normalize_path(&entry.target), entry);
            }
        }

        // Prune tracked files of still-resolved skills that were removed upstream.
        // Skills that left the catalog entirely are untouched; 'remove' owns that case.
        // Staleness is judged against the whole workspace, never a narrowed scope.
        let desired: BTreeSet<PathBuf> = workspace_sets.iter().flat_map(|set| set.files.iter().map(|entry| normalize_path(&entry.target))).collect();
        let resolved_skill_names: Vec<String> = candidates.keys().filter_map(|target| skill_name_of(target)).collect::<BTreeSet<String>>().into_iter().collect();
        let stale = collect_stale_skill_files(&tracker, workspace, &resolved_skill_names, &candidates, &desired, narrowed);

        // Per-agent installed-ness, probed once: an agent counts as installed when it owns
        // at least one tracker entry. Never derived from marker dirs (agents create their
        // own) and never from a per-file lookup, which misses a newly catalogued or
        // previously deleted file belonging to an agent the user genuinely installed.
        let installed_agents: BTreeSet<String> = tracker.get_installed_agents().into_iter().collect();

        // Classify: refresh unmodified/missing/deleted targets, skip modified or
        // untracked ones (kept with a report; --force overwrites), drop up-to-date copies.
        let mut to_refresh: Vec<(&PathBuf, &ResolvedFile)> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        let mut merged_skipped: Vec<String> = Vec::new();
        let mut changelog_skipped: Vec<String> = Vec::new();
        let mut agent_skipped: BTreeMap<String, usize> = BTreeMap::new();
        let mut up_to_date = 0usize;
        let mut origin_switches: Vec<String> = Vec::new();
        for (target, entry) in &candidates
        {
            if target.exists() == false
            {
                if may_create_missing(entry, target, &tracker, &installed_agents) == true
                {
                    to_refresh.push((target, entry));
                }
                else
                {
                    for owner in &entry.agent
                    {
                        *agent_skipped.entry(owner.clone()).or_insert(0) += 1;
                    }
                }
            }
            else if template_engine::is_changelog_protected(target) == true
            {
                // Changelog-marker files (e.g. UPDATES.md) hold a user-owned, append-only
                // log below the marker. Keying protection on FileStatus::Modified alone
                // misses the common case where 'merge' already re-recorded the tracker SHA,
                // so key on the marker itself instead; 'merge' is the only refresh path,
                // and unlike ordinary modified files, --force does not override this.
                changelog_skipped.push(display_path(target, workspace));
            }
            else
            {
                // An unmodified or merged file is current while the template it came from is unchanged.
                // For an unmodified file that template is its installed content (`template_sha()`).
                let (status, source_sha) =
                    tracker.check_modification(target).and_then(|status| FileTracker::calculate_sha256(&entry.source).map(|source_sha| (status, source_sha)))?;
                let current = tracker.get_metadata(target).is_some_and(|metadata| metadata.template_sha() == source_sha);
                match status
                {
                    | FileStatus::Unmodified | FileStatus::Merged if current == true => up_to_date += 1,
                    | FileStatus::Unmodified | FileStatus::Deleted =>
                    {
                        origin_switches.extend(describe_origin_switch(&tracker, target, entry, workspace));
                        to_refresh.push((target, entry));
                    }
                    // Once the template of a merged file moves on, 'merge' is the update path and --force overwrites.
                    | FileStatus::Merged if force == true =>
                    {
                        origin_switches.extend(describe_origin_switch(&tracker, target, entry, workspace));
                        to_refresh.push((target, entry));
                    }
                    | FileStatus::Merged => merged_skipped.push(display_path(target, workspace)),
                    | FileStatus::Modified | FileStatus::NotTracked =>
                    {
                        origin_switches.extend(describe_origin_switch(&tracker, target, entry, workspace));
                        if force == true
                        {
                            to_refresh.push((target, entry));
                        }
                        else
                        {
                            skipped.push(display_path(target, workspace));
                        }
                    }
                }
            }
        }

        // Modified stale files are kept unless forced; user edits are not slopctl's to delete.
        let mut stale_to_remove: Vec<&PathBuf> = Vec::new();
        for target in &stale
        {
            if force == false && matches!(tracker.check_modification(target)?, FileStatus::Modified | FileStatus::Merged) == true
            {
                skipped.push(display_path(target, workspace));
            }
            else
            {
                stale_to_remove.push(target);
            }
        }

        let agent_skipped_total: usize = agent_skipped.values().sum();
        for switch in &origin_switches
        {
            self.ui.info(switch);
        }

        if to_refresh.is_empty() == true && stale_to_remove.is_empty() == true
        {
            self.ui.ok(&format!(
                "Workspace is up to date ({} file(s) checked)",
                up_to_date + skipped.len() + merged_skipped.len() + changelog_skipped.len() + agent_skipped_total
            ));
            report_skipped(&self.ui, &skipped);
            report_merged_skipped(&self.ui, &merged_skipped);
            report_changelog_skipped(&self.ui, &changelog_skipped);
            report_agent_skipped(&self.ui, &agent_skipped);
            self.ui.info("AGENTS.md is not refreshed by update; use 'slopctl merge' to update it");
            return Ok(());
        }

        if dry_run == true
        {
            report_skipped(&self.ui, &skipped);
            report_merged_skipped(&self.ui, &merged_skipped);
            report_changelog_skipped(&self.ui, &changelog_skipped);
            report_agent_skipped(&self.ui, &agent_skipped);
            report_dry_run(&self.ui, &to_refresh, &stale_to_remove, workspace);
            return Ok(());
        }

        self.ui.info("Refreshing workspace templates");
        apply_refresh(&self.ui, &mut tracker, workspace, config.version, &to_refresh, &stale_to_remove)?;

        report_skipped(&self.ui, &skipped);
        report_merged_skipped(&self.ui, &merged_skipped);
        report_changelog_skipped(&self.ui, &changelog_skipped);
        report_agent_skipped(&self.ui, &agent_skipped);
        self.ui.ok(&format!("Refreshed {} file(s); {} already up to date", to_refresh.len(), up_to_date));
        self.ui.info("AGENTS.md is not refreshed by update; use 'slopctl merge' to update it");
        Ok(())
    }

    /// Resolves the full template set for every (language, agent) scope of a workspace
    ///
    /// Languages default to every tracker-installed language still in the catalog and agents to
    /// every detected agent; `lang`/`agent` narrow the scope. Shared by `update` and `doctor` so
    /// both agree on which targets the current catalog provides. AGENTS.md never appears in the
    /// file sets; it is carried in the resolved context and updated only through `merge`.
    ///
    /// # Errors
    ///
    /// Returns an error if a scope override is unknown or resolution fails
    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolve_workspace_sets(
        &self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, workspace: &Path, lang: Option<&str>, agent: Option<&str>, force: bool, dry_run: bool
    ) -> Result<Vec<ResolvedFiles>>
    {
        let config = &catalogs.templates;
        // Language scope: explicit override must exist; otherwise refresh every
        // installed language that is still present in the catalog.
        let effective_langs: Vec<Option<String>> = match lang
        {
            | Some(l) =>
            {
                require!(
                    config.languages.contains_key(l) == true,
                    Err(anyhow::anyhow!("Language '{}' not found in templates.yml.\nAvailable languages: {}", l, sorted_keys(config.languages.keys())))
                );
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

        let effective_agents = effective_agent_scope(agent, catalogs, workspace)?;

        let engine = TemplateEngine::new(self);
        let mut resolved_sets: Vec<ResolvedFiles> = Vec::with_capacity(effective_langs.len() * effective_agents.len());
        for lang_opt in &effective_langs
        {
            for agent_opt in &effective_agents
            {
                let options =
                    UpdateOptions { lang: lang_opt.as_deref(), agent: agent_opt.as_deref(), mission: None, force, dry_run, partial: None, local_cache_only: true };
                resolved_sets.push(engine.resolve_all_files_with(&options, catalogs)?);
            }
        }

        Ok(resolved_sets)
    }

    /// Resolves every target the whole workspace should have, ignoring `--lang`/`--agent` narrowing
    ///
    /// # Errors
    ///
    /// Returns an error if resolution fails
    fn desired_targets(&self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, workspace: &Path, force: bool, dry_run: bool) -> Result<BTreeSet<PathBuf>>
    {
        let sets = self.resolve_workspace_sets(catalogs, tracker, workspace, None, None, force, dry_run)?;
        Ok(sets.iter().flat_map(|set| set.files.iter().map(|entry| normalize_path(&entry.target))).collect())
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

/// Prints what a refresh would write and delete, without touching the workspace
fn report_dry_run(ui: &Ui, to_refresh: &[(&PathBuf, &ResolvedFile)], stale: &[&PathBuf], workspace: &Path)
{
    ui.info("Files that would be refreshed:");
    for (target, _) in to_refresh
    {
        let display = display_path(target, workspace);
        if target.exists() == true
        {
            ui.item(Mark::Overwrite, &format!("{} (would be overwritten)", display.yellow()));
        }
        else
        {
            ui.item(Mark::Create, &format!("{} (would be created)", display.green()));
        }
    }
    for target in stale
    {
        ui.item(Mark::Delete, &format!("{} (would be removed as stale)", display_path(target, workspace).red()));
    }
    ui.dry_run_complete();
}

/// Copies refreshed targets, deletes stale ones, and records both in the tracker
///
/// # Errors
///
/// Returns an error if a target cannot be written or hashed, a stale file cannot be deleted, or
/// the tracker cannot be saved
fn apply_refresh(ui: &Ui, tracker: &mut FileTracker, workspace: &Path, version: u32, to_refresh: &[(&PathBuf, &ResolvedFile)], stale: &[&PathBuf]) -> Result<()>
{
    for (target, entry) in to_refresh
    {
        let sha = crate::utils::copy_file_with_mkdir(&entry.source, target).and_then(|()| FileTracker::calculate_sha256(target))?;
        tracker.record_installation_with_owners(target, sha, version, &entry.lang, &entry.agent, entry.category.clone());
        tracker.set_origin(target, entry.origin.as_deref());
        ui.item(Mark::Ok, &display_path(target, workspace).yellow().to_string());
    }
    for target in stale
    {
        // A stale file the user already deleted only leaves the tracker.
        if target.exists() == true
        {
            crate::utils::remove_file_and_cleanup_parents(target)?;
        }
        tracker.remove_entry(target);
        ui.item(Mark::Ok, &format!("{} (removed stale)", display_path(target, workspace).red()));
    }
    tracker.save()
}

/// Returns true when a missing target may be created by a full update
///
/// Non-agent files are always created. Agent-category files are gated so that marker
/// detection alone (the agent app created its own marker dir) cannot conjure prompt or
/// instruction files for an agent the user never installed. An agent qualifies when it
/// owns at least one tracker entry; a target that is still tracked itself is restored
/// regardless, covering a tracked-but-deleted file of any category. Neither side can carry
/// the `AGENT_ALL` sentinel: `owner_list` maps it to an empty owner vector and
/// `normalize_owner_list` strips it from tracker entries, so the set test is sentinel-safe.
fn may_create_missing(entry: &ResolvedFile, target: &Path, tracker: &FileTracker, installed_agents: &BTreeSet<String>) -> bool
{
    entry.category != "agent" || tracker.get_metadata(target).is_some() == true || entry.agent.iter().any(|owner| installed_agents.contains(owner)) == true
}

/// Reports agent-category files update refused to create, grouped by agent
///
/// Unlike `report_skipped`, `--force` does not override this: a marker directory is not
/// an install record, so `init` is the command that adds an agent's files.
fn report_agent_skipped(ui: &Ui, skipped: &BTreeMap<String, usize>)
{
    for (agent, count) in skipped
    {
        ui.item(Mark::Skip, &format!("agent '{}' not installed by slopctl; {} file(s) not created (use 'slopctl init --agent {}')", agent.yellow(), count, agent));
    }
}

/// Prints the skipped-files report shared by the up-to-date and refresh paths
fn report_skipped(ui: &Ui, skipped: &[String])
{
    for path in skipped
    {
        ui.item(Mark::Skip, &format!("{} (skipped - local modifications preserved; use 'slopctl merge' or --force)", path.yellow()));
    }
}

/// Reports merged targets whose template changed since the merge
///
/// The installed content is a merge of an older template; refreshing it would drop
/// the merged changes, so `merge` is the update path and `--force` overwrites.
fn report_merged_skipped(ui: &Ui, skipped: &[String])
{
    for path in skipped
    {
        ui.item(Mark::Skip, &format!("{} (skipped - merged file, template changed; use 'slopctl merge' or --force)", path.yellow()));
    }
}

/// Reports changelog-marker targets skipped by update
///
/// Unlike `report_skipped`, `--force` does not override this: `merge` is the
/// only command that may refresh a changelog-marker file's template half.
fn report_changelog_skipped(ui: &Ui, skipped: &[String])
{
    for path in skipped
    {
        ui.item(Mark::Skip, &format!("{} (skipped - changelog log preserved; use 'slopctl merge')", path.yellow()));
    }
}

/// Returns the skill name for a target path that lives under a `skills/<name>/` segment
fn skill_name_of(target: &Path) -> Option<String>
{
    TemplateManager::extract_skill_name_from_path(target)
}

/// Collects tracked skill files of the requested skills that no longer have a template source
///
/// A file is stale only when neither the selected set nor the complete workspace resolution
/// (`desired`) produces it. Comparing against the selected set alone treated other agents'
/// copies of a same-named skill as stale whenever `--agent` narrowed the scope (SPEC-22).
/// When `narrowed`, pruning is further limited to the skill directories the selected set
/// writes to, so a narrowed run never deletes outside its own scope. Files outside the
/// workspace (`$userprofile` skills) are never pruned; other projects may use them (SPEC-25).
fn collect_stale_skill_files(
    tracker: &FileTracker, workspace: &Path, requested_skills: &[String], selected: &BTreeMap<PathBuf, &ResolvedFile>, desired: &BTreeSet<PathBuf>, narrowed: bool
) -> Vec<PathBuf>
{
    if requested_skills.is_empty() == true
    {
        return Vec::new();
    }

    let requested: HashSet<&str> = requested_skills.iter().map(|s| s.as_str()).collect();
    let is_requested = |target: &Path| skill_name_of(target).is_some_and(|name| requested.contains(name.as_str()));
    let selected_roots: BTreeSet<PathBuf> =
        selected.keys().filter(|target| is_requested(target) == true).filter_map(|target| TemplateManager::skill_root_from_path(target)).collect();

    let mut stale: Vec<PathBuf> = tracker
        .get_entries_by_category("skill")
        .into_iter()
        .filter_map(|(relative_path, _meta)| {
            let absolute = normalize_path(&workspace.join(relative_path));
            let in_scope = narrowed == false || TemplateManager::skill_root_from_path(&absolute).is_some_and(|root| selected_roots.contains(&root));
            if is_requested(&absolute) == true &&
                selected.contains_key(&absolute) == false &&
                desired.contains(&absolute) == false &&
                in_scope == true &&
                tracker.is_outside_workspace(&absolute) == false
            {
                Some(absolute)
            }
            else
            {
                None
            }
        })
        .collect();
    stale.sort();
    stale.dedup();
    stale
}

/// Describes a tracked file whose providing template system changed since it was installed
///
/// Happens when a layer is added, removed or reordered. Legacy entries without a recorded origin
/// are not reported; the refresh records their origin.
fn describe_origin_switch(tracker: &FileTracker, target: &Path, entry: &ResolvedFile, workspace: &Path) -> Option<String>
{
    let previous = tracker.get_metadata(target).and_then(|metadata| metadata.origin.as_deref());
    previous
        .zip(entry.origin.as_deref())
        .filter(|(previous, current)| previous != current)
        .map(|(previous, current)| format!("{}: now from template system '{}' (was '{}')", display_path(target, workspace), current, previous))
}

/// Renders a target path relative to the workspace for display
fn display_path(target: &Path, workspace: &Path) -> String
{
    target.strip_prefix(workspace).unwrap_or(target).display().to_string()
}

/// Collects sorted, workspace-relative display paths for non-skill candidates
fn available_files(candidates: &BTreeMap<PathBuf, &ResolvedFile>, workspace: &Path) -> Vec<String>
{
    let mut names: Vec<String> = candidates.keys().filter(|target| skill_name_of(target).is_none()).map(|target| display_path(target, workspace)).collect();
    names.sort();
    names.dedup();
    names
}

/// Collects sorted, unique skill names from the candidate set
fn available_skills(candidates: &BTreeMap<PathBuf, &ResolvedFile>) -> Vec<String>
{
    let mut names: Vec<String> = candidates.keys().filter_map(|target| skill_name_of(target)).collect();
    names.sort();
    names.dedup();
    names
}

/// Formats a list for error output, using a placeholder when empty
fn available_list(items: Vec<String>) -> String
{
    if items.is_empty() == true
    {
        "  (none)".to_string()
    }
    else
    {
        items.iter().map(|item| format!("  {}", item)).collect::<Vec<_>>().join("\n")
    }
}

/// Joins sorted map keys into a comma-separated list for error messages
fn sorted_keys<'a, I>(keys: I) -> String
where I: Iterator<Item = &'a String>
{
    let mut names: Vec<&str> = keys.map(|k| k.as_str()).collect();
    names.sort();
    names.join(", ")
}

#[cfg(test)] mod tests;
