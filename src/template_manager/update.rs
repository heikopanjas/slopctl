//! Partial update command: refresh individual template files or skills

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{
    TemplateManager,
    agents_md::{self, MainPlan},
    changelog::{self, HeadSync},
    scope::{assign_skill_owners, candidates_of, catalog_skill_names, stale_skill_copies, target_set}
};
use crate::{
    Result,
    decision::{self, PartAction, RefreshBucket, TargetState},
    file_tracker::{FileStatus, FileTracker},
    template_engine::{self, PartialSelectors, ResolvedFile, ResolvedFiles},
    ui::{Mark, Ui},
    utils::{display_path, normalize_path, plural}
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
    /// * `agent` - Agent scope override (defaults to the installed agents; must be installed)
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
        self.require_global_templates()?;

        let workspace = &self.workspace;
        let catalogs = self.catalogs()?;

        let mut tracker = self.open_tracker(dry_run == false)?;
        let config = &catalogs.templates;

        // Resolve only the selected targets, from the local cache, over the same language and agent
        // scope as a full update. The owned `ResolvedFiles` values are retained so their temp
        // directories (GitHub-downloaded sources) survive until the copy phase.
        let file_selectors: HashSet<String> = files.iter().cloned().collect();
        let skill_selectors: HashSet<String> = skills.iter().cloned().collect();
        let partial = PartialSelectors { files: &file_selectors, skills: &skill_selectors };
        let resolved_sets = self.resolve_workspace_sets(&catalogs, &tracker, lang, agent, Some(&partial))?;

        let main_target = resolved_sets.first().map(|set| normalize_path(&set.context.target));
        let candidates = candidates_of(&resolved_sets)?;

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
                    "'{}' is AGENTS.md, which is assembled from every installed language and agent. Run 'slopctl update' without --file to sync its sections.",
                    requested
                ));
            }

            if let Some(entry) = candidates.get(&resolved)
            {
                selected.insert(resolved, entry);
            }
            else if let Some(skill_name) = TemplateManager::extract_skill_name_from_path(&resolved)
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
                if TemplateManager::extract_skill_name_from_path(target).as_deref() == Some(requested.as_str())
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

        // A selected target that is a symbolic link is never written through (SPEC-49).
        let linked: Vec<PathBuf> = selected.keys().filter(|target| crate::utils::is_symlink(target) == true).cloned().collect();
        for target in &linked
        {
            selected.remove(target);
            self.ui.item(Mark::Skip, &format!("{} (skipped - a symbolic link; slopctl never writes through it)", display_path(target, workspace).yellow()));
        }

        // A target holding a user log gets only its header refreshed, whether selected as a file or as
        // part of a skill; the target decides, as everywhere else (SPEC-17, SPEC-52). Links are gone already.
        let logs: Vec<PathBuf> = selected.keys().filter(|target| template_engine::is_changelog_protected(target) == true).cloned().collect();
        let heads = logs
            .iter()
            .filter_map(|target| selected.remove(target).map(|entry| changelog::plan_head(&tracker, target, &entry.source, force)))
            .collect::<Result<Vec<HeadSync>>>();
        // Copies of the selected skills that the full placement no longer contains are stale (SPEC 10.2).
        // Planning a header reads files that were just found readable; it shares the resolution's error path.
        let (heads, desired) = heads.and_then(|heads| self.resolve_workspace_sets(&catalogs, &tracker, None, None, None).map(|sets| (heads, target_set(&sets))))?;
        let stale = stale_skill_copies(&tracker, &skills.iter().cloned().collect(), &desired);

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

        blocked.extend(
            heads
                .iter()
                .filter(|head| head.action == PartAction::KeepEdited)
                .map(|head| format!("{} (the part above the changelog marker)", display_path(&head.target, workspace)))
        );
        if blocked.is_empty() == false
        {
            let details = blocked.iter().map(|path| format!("- {}", path)).collect::<Vec<_>>().join("\n");
            return Err(anyhow::anyhow!("The following targets are customized or untracked:\n{}\n\nUse --force to overwrite them.", details));
        }

        let to_refresh: Vec<(&PathBuf, &ResolvedFile)> = selected.iter().map(|(target, entry)| (target, *entry)).collect();
        let stale: Vec<&PathBuf> = stale.iter().collect();
        if dry_run == true
        {
            heads.iter().for_each(|head| changelog::report_head(&self.ui, head, workspace, true));
            report_dry_run(&self.ui, &to_refresh, &stale, workspace);
            return Ok(());
        }

        self.ui.info("Refreshing selected templates");
        assign_skill_owners(&mut tracker, &selected.values().copied().collect::<Vec<_>>());
        // Headers are written before the tracker is saved; a failed write is reported after the save (SPEC-14).
        let heads_applied = apply_heads(&self.ui, &mut tracker, &heads, workspace);
        let refreshed = apply_refresh(&self.ui, &mut tracker, workspace, config.version, &to_refresh, &stale);
        heads_applied.and(refreshed)?;
        self.ui.ok("Refresh complete.");
        Ok(())
    }

    /// Refreshes the whole workspace from the global catalog
    ///
    /// Invoked by `slopctl update` without `--file`/`--skill` selectors. Resolves the
    /// full template set for every installed language and agent (overridable
    /// via `lang`/`agent`), then brings the workspace up to the cached template state:
    /// missing and deleted files are restored, unmodified files are overwritten, and
    /// locally modified or untracked files are skipped with a report unless `force`
    /// is set. Tracked skill files removed upstream are pruned; user-added files are
    /// preserved. AGENTS.md is regenerated while unedited; in an edited one only the parts slopctl
    /// wrote are synced (SPEC-52), and `force` replaces edited parts and restores deleted ones.
    ///
    /// # Arguments
    ///
    /// * `lang` - Language scope override (defaults to all installed languages)
    /// * `agent` - Agent scope override (defaults to the installed agents; must be installed)
    /// * `force` - Also overwrite customized or untracked files
    /// * `dry_run` - Preview changes without applying them
    ///
    /// # Errors
    ///
    /// Returns an error if global templates are missing, a scope override is unknown,
    /// or file I/O fails
    pub fn update_full(&self, lang: Option<&str>, agent: Option<&str>, force: bool, dry_run: bool) -> Result<()>
    {
        self.require_global_templates()?;

        let workspace = &self.workspace;
        let catalogs = self.catalogs()?;

        let mut tracker = self.open_tracker(dry_run == false)?;
        let config = &catalogs.templates;

        // The narrowed scope resolves first, so an unknown --lang is reported before anything else.
        let narrowed = lang.is_some() == true || agent.is_some() == true;
        let narrowed_sets = if narrowed == true
        {
            Some(self.resolve_workspace_sets(&catalogs, &tracker, lang, agent, None)?)
        }
        else
        {
            None
        };
        let workspace_sets = self.resolve_workspace_sets(&catalogs, &tracker, None, None, None)?;
        let scope = narrowed_sets.as_ref().unwrap_or(&workspace_sets);
        // The workspace directories of the installed agents are created as init creates them (SPEC-29).
        let candidates = candidates_of(scope).and_then(|candidates| create_missing_directories(&self.ui, scope, workspace, dry_run).map(|()| candidates))?;

        // Skills are reconciled against the complete placement, whatever the narrowing: copies of
        // catalog skills it no longer contains are stale (SPEC 10.2). Orphans of skills that left
        // the catalog are untouched; 'remove' owns that case.
        let stale = stale_skill_copies(&tracker, &catalog_skill_names(config), &target_set(&workspace_sets));
        let owners_changed = assign_skill_owners(&mut tracker, &candidates.values().copied().collect::<Vec<_>>());
        // AGENTS.md is assembled from every installed language and agent and the stored mission, whatever the narrowing.
        // The scope always has one pass at least (a language- and agent-less one), so the first set exists.
        let ctx = &workspace_sets[0].context;
        let (RefreshPlan { to_refresh, stale: stale_to_remove, mut skips, mut up_to_date, origin_switches, changelog: _ }, main, heads) =
            plan_refresh(&tracker, workspace, &candidates, &stale, force)
                .and_then(|plan| self.mission(None, true).and_then(|mission| self.plan_main(ctx, &tracker, mission.as_deref(), force)).map(|main| (plan, main)))
                .and_then(|(plan, main)| {
                    let heads = plan.changelog.iter().map(|(target, entry)| changelog::plan_head(&tracker, target, &entry.source, force)).collect::<Result<Vec<_>>>();
                    heads.map(|heads| (plan, main, heads))
                })?;
        let heads_written = heads.iter().filter(|head| head.action == PartAction::Refresh).count();
        let heads_change = heads.iter().any(|head| head.changes(&tracker));
        for head in &heads
        {
            match head.action
            {
                | PartAction::Refresh =>
                {}
                | PartAction::KeepEdited => skips.skip(RefreshBucket::SkipChangelog, display_path(&head.target, workspace)),
                | _ => up_to_date += 1
            }
        }
        let recorded = agents_md::recorded_parts(&tracker, &ctx.target);
        let main_changes = main.changes(&recorded);
        let main_written = match &main
        {
            | MainPlan::Write(_) => true,
            | MainPlan::Sync(sync) =>
            {
                skips.sections.extend(agents_md::sync_skips(sync, &ctx.target, workspace));
                sync.content.is_some()
            }
            | MainPlan::Skip(bucket) =>
            {
                skips.skip(*bucket, display_path(&ctx.target, workspace));
                false
            }
            | MainPlan::UpToDate => false
        };
        up_to_date += usize::from(main_written == false && matches!(main, MainPlan::Skip(_)) == false);

        for switch in &origin_switches
        {
            self.ui.info(switch);
        }

        if to_refresh.is_empty() == true && stale_to_remove.is_empty() == true && main_written == false && heads_written == 0
        {
            let checked = up_to_date + skips.total();
            self.ui.ok(&format!("Workspace is up to date ({} file{} checked)", checked, plural(checked, "", "s")));
            skips.print(&self.ui);
            // Only the owners of skill copies or recorded parts changed: record them, unless this is a dry run.
            return if (owners_changed == true || main_changes == true || heads_change == true) && dry_run == false
            {
                agents_md::apply_main(&mut tracker, &ctx.target, &main, config.version)
                    .and_then(|()| apply_heads(&self.ui, &mut tracker, &heads, workspace))
                    .and_then(|()| tracker.save())
            }
            else
            {
                Ok(())
            };
        }

        if dry_run == true
        {
            skips.print(&self.ui);
            agents_md::report_main(&self.ui, &main, &ctx.target, workspace, true);
            heads.iter().for_each(|head| changelog::report_head(&self.ui, head, workspace, true));
            report_dry_run(&self.ui, &to_refresh, &stale_to_remove, workspace);
            return Ok(());
        }

        self.ui.info("Refreshing workspace templates");
        // AGENTS.md first; a failed write still saves what is recorded so far (SPEC-14).
        let written = agents_md::apply_main(&mut tracker, &ctx.target, &main, config.version)
            .map(|()| agents_md::report_main(&self.ui, &main, &ctx.target, workspace, false))
            .and_then(|()| apply_heads(&self.ui, &mut tracker, &heads, workspace));
        if let Err(error) = written
        {
            return tracker.save().and(Err(error));
        }
        apply_refresh(&self.ui, &mut tracker, workspace, config.version, &to_refresh, &stale_to_remove)?;

        skips.print(&self.ui);
        let refreshed = to_refresh.len() + usize::from(main_written) + heads_written;
        self.ui.ok(&format!("Refreshed {} file{}; {} already up to date", refreshed, plural(refreshed, "", "s"), up_to_date));
        Ok(())
    }
}

/// Writes and records the changelog headers of a refresh, reporting each replaced one
///
/// # Errors
///
/// Returns the first header that cannot be written
fn apply_heads(ui: &Ui, tracker: &mut FileTracker, heads: &[HeadSync], workspace: &Path) -> Result<()>
{
    heads
        .iter()
        .filter(|head| head.action != PartAction::KeepEdited)
        .try_for_each(|head| changelog::apply_head(tracker, head).map(|()| changelog::report_head(ui, head, workspace, false)))
}

/// Files a full update left alone, by reason
#[derive(Default)]
pub(super) struct SkipReport
{
    /// AGENTS.md parts a sync left alone, one finished line each (not counted as files)
    pub(super) sections: Vec<String>,
    /// Locally modified or untracked files (`--force` overwrites)
    modified:            Vec<String>,
    /// Merged files whose template changed (`merge` updates, `--force` overwrites)
    merged:              Vec<String>,
    /// Changelog-marker files (`merge` only; `--force` does not override)
    changelog:           Vec<String>,
    /// Files slopctl did not install at catalog targets (`--force` replaces, `merge` combines)
    untracked:           Vec<String>,
    /// Symbolic links at catalog targets (never written, SPEC-49)
    linked:              Vec<String>
}

impl SkipReport
{
    /// Number of skipped files
    pub(super) fn total(&self) -> usize
    {
        self.modified.len() + self.merged.len() + self.changelog.len() + self.untracked.len() + self.linked.len()
    }

    /// Records a file left alone; `bucket` is one of the skip buckets of [`decision::classify_refresh`]
    pub(super) fn skip(&mut self, bucket: RefreshBucket, path: String)
    {
        let list = match bucket
        {
            | RefreshBucket::SkipMerged => &mut self.merged,
            | RefreshBucket::SkipChangelog => &mut self.changelog,
            | RefreshBucket::SkipUntracked => &mut self.untracked,
            | RefreshBucket::SkipSymlink => &mut self.linked,
            // Refresh and UpToDate are never skips; callers handle them first.
            | RefreshBucket::SkipModified | RefreshBucket::Refresh | RefreshBucket::UpToDate => &mut self.modified
        };
        list.push(path);
    }

    /// Prints one line per skipped file
    pub(super) fn print(&self, ui: &Ui)
    {
        for line in &self.sections
        {
            ui.item(Mark::Skip, line);
        }
        for path in &self.modified
        {
            ui.item(
                Mark::Skip,
                &format!("{} (skipped - local modifications preserved; 'slopctl diff' shows the template changes, --force takes them)", path.yellow())
            );
        }
        for path in &self.merged
        {
            ui.item(
                Mark::Skip,
                &format!("{} (skipped - merged file, template changed; 'slopctl diff' shows the template changes, --force takes them)", path.yellow())
            );
        }
        for path in &self.changelog
        {
            ui.item(
                Mark::Skip,
                &format!(
                    "{} (skipped - the part above the changelog marker differs from the template; 'slopctl diff' shows how, --force replaces it and keeps the log)",
                    path.yellow()
                )
            );
        }
        // Not "local modifications": slopctl never installed these (SPEC-35).
        for path in &self.untracked
        {
            ui.item(
                Mark::Skip,
                &format!("{} (skipped - exists but not installed by slopctl; 'slopctl diff' shows how it differs, --force replaces it)", path.yellow())
            );
        }
        for path in &self.linked
        {
            ui.item(Mark::Skip, &format!("{} (skipped - a symbolic link; slopctl never writes through it)", path.yellow()));
        }
    }
}

/// What a refresh writes, deletes and leaves alone
pub(super) struct RefreshPlan<'a>
{
    /// Targets to write from their template
    pub(super) to_refresh:      Vec<(&'a PathBuf, &'a ResolvedFile)>,
    /// Stale tracked files to delete
    pub(super) stale:           Vec<&'a PathBuf>,
    /// Files left alone, by reason
    pub(super) skips:           SkipReport,
    /// Targets already installed from the current template
    pub(super) up_to_date:      usize,
    /// Messages about files whose template system changed
    pub(super) origin_switches: Vec<String>,
    /// Changelog files, whose header is refreshed on its own (`changelog::plan_head`)
    pub(super) changelog:       Vec<(&'a PathBuf, &'a ResolvedFile)>
}

/// Classifies every candidate and stale file of a refresh
///
/// Unmodified, missing and deleted targets are refreshed; modified, merged, untracked and
/// changelog files are skipped with a report (`--force` overwrites all but changelog files).
/// Modified stale files are kept unless forced: user edits are not slopctl's to delete.
///
/// # Errors
///
/// Returns an error if a source or target cannot be hashed, or a directory is in the way
pub(super) fn plan_refresh<'a>(
    tracker: &FileTracker, workspace: &Path, candidates: &'a BTreeMap<PathBuf, &'a ResolvedFile>, stale: &'a [PathBuf], force: bool
) -> Result<RefreshPlan<'a>>
{
    let mut plan = RefreshPlan {
        to_refresh:      Vec::new(),
        stale:           Vec::new(),
        skips:           SkipReport::default(),
        up_to_date:      0,
        origin_switches: Vec::new(),
        changelog:       Vec::new()
    };
    for (target, entry) in candidates
    {
        let state = FileTracker::calculate_sha256(&entry.source).and_then(|source_sha| decision::inspect_target(tracker, target, &source_sha, &entry.provenance))?;
        let bucket = decision::classify_refresh(&state, force).map_err(|conflict| anyhow::anyhow!(conflict.describe(target)))?;
        if matches!(state, TargetState::File(_)) == true && matches!(bucket, RefreshBucket::Refresh | RefreshBucket::SkipModified) == true
        {
            plan.origin_switches.extend(describe_origin_switch(tracker, target, entry, workspace));
        }
        match bucket
        {
            | RefreshBucket::Refresh => plan.to_refresh.push((target, *entry)),
            | RefreshBucket::UpToDate => plan.up_to_date += 1,
            | RefreshBucket::SkipChangelog => plan.changelog.push((target, *entry)),
            | skip @ (RefreshBucket::SkipModified | RefreshBucket::SkipMerged | RefreshBucket::SkipUntracked | RefreshBucket::SkipSymlink) =>
            {
                plan.skips.skip(skip, display_path(target, workspace));
            }
        }
    }
    for target in stale
    {
        if force == false && tracker.check_modification(target)?.has_local_changes() == true
        {
            plan.skips.skip(RefreshBucket::SkipModified, display_path(target, workspace));
        }
        else
        {
            plan.stale.push(target);
        }
    }
    Ok(plan)
}

/// Prints what a refresh would write and delete, without touching the workspace
pub(super) fn report_dry_run(ui: &Ui, to_refresh: &[(&PathBuf, &ResolvedFile)], stale: &[&PathBuf], workspace: &Path)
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

/// Copies refreshed targets, deletes stale ones, records both in the tracker and saves it
///
/// Each file is recorded right after it is written or deleted, and the tracker is saved even when
/// a step fails, so it always matches the disk (SPEC-14).
///
/// # Errors
///
/// Returns the first error: a target that cannot be written or hashed, a stale file that cannot be
/// deleted, or a tracker that cannot be saved
pub(super) fn apply_refresh(
    ui: &Ui, tracker: &mut FileTracker, workspace: &Path, version: u32, to_refresh: &[(&PathBuf, &ResolvedFile)], stale: &[&PathBuf]
) -> Result<()>
{
    let applied = refresh_files(ui, tracker, workspace, version, to_refresh, stale);
    let saved = tracker.save();
    applied.and(saved)
}

/// Writes and deletes the files of a refresh, recording each step; stops at the first failure
fn refresh_files(ui: &Ui, tracker: &mut FileTracker, workspace: &Path, version: u32, to_refresh: &[(&PathBuf, &ResolvedFile)], stale: &[&PathBuf]) -> Result<()>
{
    for (target, entry) in to_refresh
    {
        let sha = crate::utils::copy_file_with_mkdir(&entry.source, target).and_then(|()| FileTracker::calculate_sha256(target))?;
        tracker.record(target, sha, None, version, &entry.provenance);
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
    Ok(())
}

/// Creates the agent directories of `sets` that do not exist yet; a dry run only lists them (SPEC-29)
///
/// # Errors
///
/// Returns an error if a directory cannot be created, e.g. because a file is in the way
fn create_missing_directories(ui: &Ui, sets: &[ResolvedFiles], workspace: &Path, dry_run: bool) -> Result<()>
{
    let missing: BTreeSet<&PathBuf> = sets.iter().flat_map(|set| &set.directories).filter(|dir| dir.exists() == false).collect();
    for dir in missing
    {
        if dry_run == true
        {
            ui.item(Mark::Create, &format!("{} (directory would be created)", display_path(dir, workspace).green()));
        }
        else
        {
            fs::create_dir_all(dir)?;
            ui.item(Mark::Ok, &format!("{} (directory)", display_path(dir, workspace).yellow()));
        }
    }
    Ok(())
}

/// Describes a tracked file whose providing template system changed since it was installed
///
/// Happens when a layer is added, removed or reordered. Legacy entries without a recorded origin
/// are not reported; the refresh records their origin.
fn describe_origin_switch(tracker: &FileTracker, target: &Path, entry: &ResolvedFile, workspace: &Path) -> Option<String>
{
    let previous = tracker.get_metadata(target).and_then(|metadata| metadata.origin.as_deref());
    previous
        .zip(entry.provenance.origin.as_deref())
        .filter(|(previous, current)| previous != current)
        .map(|(previous, current)| format!("{}: now from template system '{}' (was '{}')", display_path(target, workspace), current, previous))
}

/// Collects sorted, workspace-relative display paths for non-skill candidates
fn available_files(candidates: &BTreeMap<PathBuf, &ResolvedFile>, workspace: &Path) -> Vec<String>
{
    let mut names: Vec<String> =
        candidates.keys().filter(|target| TemplateManager::extract_skill_name_from_path(target).is_none()).map(|target| display_path(target, workspace)).collect();
    names.sort();
    names.dedup();
    names
}

/// Collects sorted, unique skill names from the candidate set
fn available_skills(candidates: &BTreeMap<PathBuf, &ResolvedFile>) -> Vec<String>
{
    let mut names: Vec<String> = candidates.keys().filter_map(|target| TemplateManager::extract_skill_name_from_path(target)).collect();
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

#[cfg(test)] mod tests;
