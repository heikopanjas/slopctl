//! Template remove command

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{
    TemplateManager, agents_md,
    scope::{assign_skill_owners, catalog_skill_names, stale_skill_copies},
    update::{apply_refresh, plan_refresh, report_dry_run}
};
use crate::{
    Result, agent_defaults,
    agent_defaults::resolve_placeholder_path,
    agent_overlay::EffectiveCatalogs,
    bom,
    bom::BillOfMaterials,
    file_tracker::{FileStatus, FileTracker, Owner},
    template_engine::{self, AGENTS_MD, ResolvedFile, ResolvedFiles, TemplateEngine, UpdateOptions},
    ui::{Mark, Ui},
    utils::{Prompt, collect_files_recursive, normalize_path, plural, remove_file_and_cleanup_parents}
};

/// Files selected for purge plus the preservation decisions for user-owned content
struct PurgeTargets
{
    files:             Vec<PathBuf>,
    agents_md_skipped: bool,
    agents_md_path:    PathBuf,
    changelog_skipped: Vec<PathBuf>,
    kept:              KeptFiles
}

/// Why a removal candidate stays on disk
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeepReason
{
    /// slopctl did not install the file
    Untracked,
    /// The user changed the file, or it holds merged content, and `force` was not given
    Modified,
    /// The file lies outside the workspace (installed by an older slopctl into the home directory) and may be shared
    OutsideWorkspace
}

impl KeepReason
{
    fn describe(self) -> &'static str
    {
        match self
        {
            | KeepReason::Untracked => "not installed by slopctl",
            | KeepReason::Modified => "modified, use --force to delete",
            | KeepReason::OutsideWorkspace => "outside the workspace and possibly used by other projects; delete it yourself if unused"
        }
    }
}

/// Files a removal keeps on disk, each with the reason
type KeptFiles = Vec<(PathBuf, KeepReason)>;

/// Splits removal candidates into (deletable files, files kept with the reason)
///
/// Removal only deletes what slopctl installed into this workspace and the user left alone.
/// Untracked files and files outside the workspace are never deleted, not even with `force`;
/// modified and merged files only with `force`.
fn split_user_owned(candidates: Vec<PathBuf>, tracker: &FileTracker, force: bool) -> Result<(Vec<PathBuf>, KeptFiles)>
{
    let mut deletable = Vec::with_capacity(candidates.len());
    let mut kept = Vec::new();
    for file in candidates
    {
        // Outside files are kept before their status is read; they are not this workspace's to inspect.
        let reason = if tracker.is_outside_workspace(&file) == true
        {
            Some(KeepReason::OutsideWorkspace)
        }
        else
        {
            keep_reason(tracker.check_modification(&file)?, force)
        };
        match reason
        {
            | Some(reason) => kept.push((file, reason)),
            | None => deletable.push(file)
        }
    }
    Ok((deletable, kept))
}

/// Why a workspace file with tracker `status` stays on disk, or `None` when removal may delete it
///
/// Untracked files are never deleted; modified and merged files only with `force`.
fn keep_reason(status: FileStatus, force: bool) -> Option<KeepReason>
{
    match status
    {
        | FileStatus::NotTracked => Some(KeepReason::Untracked),
        | FileStatus::Modified | FileStatus::Merged if force == false => Some(KeepReason::Modified),
        | FileStatus::Unmodified | FileStatus::Modified | FileStatus::Merged | FileStatus::Deleted => None
    }
}

/// Prints the files a removal keeps, with the reason for each
fn report_kept(ui: &Ui, kept: &[(PathBuf, KeepReason)])
{
    for (file, reason) in kept
    {
        ui.item(Mark::Skip, &format!("{} (kept - {})", file.display(), reason.describe()));
    }
}

/// Splits removal candidates into (preserved changelog files, deletable files)
///
/// A candidate is preserved whenever it carries the changelog marker, regardless of
/// `FileStatus`: keying on `Modified` alone misses a file whose tracker SHA was
/// re-recorded by `merge`, which still holds a user-owned, append-only log below the
/// marker that remove and purge operations must not delete.
fn split_changelog_preserved(candidates: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>)
{
    candidates.into_iter().partition(|file| template_engine::file_contains_changelog_marker(file) == true)
}

/// What a `remove` run collected: candidate files, directories to drop when empty, and a description
#[derive(Default)]
struct Removal
{
    files:       Vec<PathBuf>,
    dirs:        Vec<PathBuf>,
    description: Vec<String>
}

/// The listed workspace-relative files that exist, as normalized absolute paths
///
/// A bill of materials holds paths relative to the workspace (`./x`); they are joined with
/// `workspace`, never resolved against the process's working directory (SPEC-43).
fn existing_in_workspace<'a>(workspace: &'a Path, files: Option<&'a [PathBuf]>) -> impl Iterator<Item = PathBuf> + 'a
{
    files.into_iter().flatten().map(|file| workspace.join(file)).filter(|path| path.exists() == true).map(|path| normalize_path(&path))
}

/// The existing files every agent of a bill of materials provides, as normalized absolute paths
fn all_bom_files(workspace: &Path, bom: &BillOfMaterials) -> Vec<PathBuf>
{
    bom.get_agent_names().iter().flat_map(|agent| existing_in_workspace(workspace, bom.get_agent_files(agent)).collect::<Vec<_>>()).collect()
}

/// Prints the deletion preview shared by `remove` and `remove --source`: deleted, log-preserving and kept files
fn print_preview(ui: &Ui, files: &[PathBuf], changelog_kept: &[PathBuf], kept: &[(PathBuf, KeepReason)])
{
    for file in files
    {
        ui.item(Mark::Delete, &file.display().to_string());
    }
    for file in changelog_kept
    {
        ui.item(Mark::Skip, &format!("{} (kept - log entries preserved)", file.display()));
    }
    report_kept(ui, kept);
}

/// Lists the candidates the run keeps, with the reason
fn report_referenced(ui: &Ui, referenced: &[(PathBuf, String)])
{
    for (file, reason) in referenced
    {
        ui.item(Mark::Skip, &format!("{} (kept - {})", file.display(), reason));
    }
}

/// Asks `question`; prints the cancel line when the answer is no
///
/// `--force` never skips the question; `--yes` answers it through [`crate::utils::AssumeYes`]
/// (SPEC-41). Returns true when the removal should go ahead.
///
/// # Errors
///
/// Returns an error if the question cannot be asked or answered
fn confirm_or_cancel(prompt: &mut dyn Prompt, ui: &Ui, question: &str) -> Result<bool>
{
    let proceed = prompt.confirm(question)?;
    if proceed == false
    {
        ui.cancelled();
    }
    Ok(proceed)
}

/// Absolute paths of the tracked files of `category` that exist
fn tracked_existing(tracker: &FileTracker, category: &str) -> Vec<PathBuf>
{
    tracker.absolute_entries_by_category(category).map(|(path, _)| path).filter(|path| path.exists() == true).collect()
}

/// Adds every skill directory below `dir` and all their files; a missing directory adds nothing
fn scan_skill_dirs(dir: &Path, dirs: &mut Vec<PathBuf>, files: &mut Vec<PathBuf>)
{
    for skill in crate::utils::read_dir_lenient(dir).map(|entry| entry.path()).filter(|path| path.is_dir() == true)
    {
        let _ = collect_files_recursive(&skill, files);
        dirs.push(skill);
    }
}

/// Releases each owner on every tracker entry; true when any entry had one of them
///
/// The entries of files that are already gone and that only these owners had are dropped too, so
/// no ownerless record of a removed language or agent stays behind (SPEC-42).
fn release_owners(tracker: &mut FileTracker, owners: &[(Owner, String)]) -> bool
{
    let gone: Vec<PathBuf> = tracker
        .absolute_entries()
        .filter(|(path, meta)| path.exists() == false && owners.iter().any(|(kind, name)| meta.has_owner(*kind, name) == true) == true)
        .map(|(path, _)| path)
        .collect();
    // Not `any`: every owner must be released, not only the first one found.
    let released = owners.iter().filter(|(kind, name)| tracker.clear_owner(*kind, name) == true).count() > 0;
    let ownerless: Vec<&PathBuf> = gone.iter().filter(|path| tracker.get_metadata(path).is_some_and(|meta| meta.is_unreferenced() == true) == true).collect();
    for path in ownerless
    {
        tracker.remove_entry(path);
    }
    released
}

/// Deletes a file and drops its tracker entry; a failure is reported and keeps the entry
fn delete_tracked_file(ui: &Ui, file: &Path, tracker: &mut FileTracker) -> bool
{
    match remove_file_and_cleanup_parents(file)
    {
        | Ok(()) =>
        {
            tracker.remove_entry(file);
            true
        }
        | Err(e) =>
        {
            ui.error(&format!("Failed to remove {}: {}", file.display(), e));
            false
        }
    }
}

/// Removes the directories that are empty, deepest first as given
fn remove_empty_dirs(ui: &Ui, dirs: &[PathBuf])
{
    for dir in dirs.iter().filter(|dir| fs::remove_dir(dir).is_ok() == true)
    {
        ui.ok(&format!("Removed empty directory {}", dir.display()));
    }
}

impl TemplateManager
{
    /// Remove agent-specific and/or language-specific files from the current directory
    ///
    /// Deletes files associated with the specified agent and/or language.
    /// Agent files come from the Bill of Materials; language files are resolved via
    /// `resolve_language_files`; language-associated skills are removed with the
    /// language. AGENTS.md stays; the parts of it the released owners provided are removed with
    /// them (SPEC-52), an edited part only with `force`.
    ///
    /// # Arguments
    ///
    /// * `agent` - Optional agent name. If Some, removes files for that agent only.
    /// * `lang` - Optional language name. If Some, removes disk files for that language.
    /// * `force` - If true, also delete installed files the user modified
    /// * `dry_run` - If true, only show what would be removed without actually removing
    /// * `prompt` - Asks for confirmation (`--yes` passes one that always agrees)
    ///
    /// # Errors
    ///
    /// Returns an error if file deletion fails or the current directory cannot be determined
    pub fn remove(&self, agent: Option<&str>, lang: Option<&str>, force: bool, dry_run: bool, prompt: &mut dyn Prompt) -> Result<()>
    {
        let catalogs = self.catalogs_lenient()?;
        let mut file_tracker = self.open_tracker(dry_run == false)?;
        // A catalog mismatch must not block removal: tracker records still identify the agent's files.
        if let Some(agent_name) = agent &&
            let Err(mismatch) = catalogs.require_agent_consistent(agent_name)
        {
            self.ui.warnings(&[mismatch.to_string()]);
        }
        let remove_all = agent.is_none() && lang.is_none();
        // The owners this run releases: the named agent and language, or with --all every
        // installed agent (languages keep their files and stay installed). Released in every
        // outcome except a dry run or a declined prompt (SPEC-38).
        let owners: Vec<(Owner, String)> = if remove_all == true
        {
            file_tracker.get_installed_agents().into_iter().map(|name| (Owner::Agent, name)).collect()
        }
        else
        {
            [(Owner::Lang, lang), (Owner::Agent, agent)].into_iter().filter_map(|(kind, name)| name.map(|name| (kind, name.to_string()))).collect()
        };

        let mut removal = Removal::default();
        // Directories of the agent being removed; tracked files inside them go with the agent.
        let agent_dirs = match agent
        {
            | Some(agent_name) => self.collect_agent_files(&catalogs, &file_tracker, agent_name, &mut removal),
            | None if remove_all == true =>
            {
                self.collect_all_agent_files(&catalogs, &file_tracker, &mut removal);
                Vec::new()
            }
            | None => Vec::new()
        };
        if let Some(lang_name) = lang
        {
            self.collect_language_files(&catalogs, &file_tracker, lang_name, &mut removal);
        }

        // Skills follow the placement of the installed set after this removal (SPEC 10.2): catalog
        // skills leave the candidate lists and are reconciled below; orphans keep the rules above.
        let resolved_after = self.resolve_after_removal(&catalogs, &file_tracker, &owners);
        let skill_candidates: BTreeMap<PathBuf, &ResolvedFile> = resolved_after
            .as_ref()
            .map(|resolved| resolved.files.iter().filter(|entry| entry.provenance.category == "skill").map(|entry| (normalize_path(&entry.target), entry)).collect())
            .unwrap_or_default();
        let known_skills = resolved_after.as_ref().map(|_| catalog_skill_names(&catalogs.templates)).unwrap_or_default();
        let stale = stale_skill_copies(&file_tracker, &known_skills, &skill_candidates.keys().cloned().collect());

        let Removal { files, dirs, description } = removal;
        // Candidates come from the catalog, the tracker and directory scans; one spelling per file
        // keeps a file from being listed twice (SPEC-43).
        let mut files: Vec<PathBuf> = files.iter().map(|file| normalize_path(file)).collect();
        let mut dirs: Vec<PathBuf> = dirs.iter().map(|dir| normalize_path(dir)).collect();
        files.retain(|file| TemplateManager::extract_skill_name_from_path(file).is_none_or(|name| known_skills.contains(&name) == false));
        files.sort();
        files.dedup();
        // Preserve user-owned changelog files regardless of how they were collected:
        // their log history is not stale template state.
        let (changelog_kept, deletable) = split_changelog_preserved(files);
        // The steps check tracked files on disk and read the stored mission; they share one error path.
        let ((candidates, kept), skills, main) = split_user_owned(deletable, &file_tracker, force)
            .and_then(|split| plan_refresh(&file_tracker, &self.workspace, &skill_candidates, &stale, force).map(|skills| (split, skills)))
            .and_then(|(split, skills)| {
                self.mission(None, true).map(|mission| (split, skills, self.plan_removal_sync(resolved_after.as_ref(), &file_tracker, mission.as_deref(), force)))
            })?;
        let main = main.filter(|main| main.sync.actions.is_empty() == false || main.sync.broken == true);
        // Decide now which candidates another language or agent still needs, so the preview, the
        // confirmation and the run agree (SPEC-40). Files inside the removed agent's directories go
        // with it, and --all removes every candidate. AGENTS.md, which an agent may name as its own
        // file, is otherwise removed only by --purge.
        let mut files_to_remove: Vec<PathBuf> = Vec::new();
        let mut referenced: Vec<(PathBuf, String)> = Vec::new();
        for file in candidates
        {
            let remaining = file_tracker.get_metadata(&file).map(|meta| meta.remaining_owners(&owners)).unwrap_or_default();
            if remove_all == true || Self::path_belongs_to_agent(&file, &agent_dirs) == true
            {
                files_to_remove.push(file);
            }
            else if file.file_name().is_some_and(|name| name == AGENTS_MD) == true
            {
                referenced.push((file, "AGENTS.md is removed only by --purge".to_string()));
            }
            else if remaining.is_empty() == true
            {
                files_to_remove.push(file);
            }
            else
            {
                referenced.push((file, format!("still used by {}", remaining.join(", "))));
            }
        }

        dirs.sort_by(|left, right| right.components().count().cmp(&left.components().count()).then_with(|| left.cmp(right)));
        dirs.dedup();
        dirs.retain(|dir| dir.exists() == true);

        let description = description.join(", ");

        let skills_unchanged = skills.to_refresh.is_empty() == true && skills.stale.is_empty() == true && skills.skips.total() == 0;
        if main.is_none() == true &&
            files_to_remove.is_empty() == true &&
            dirs.is_empty() == true &&
            changelog_kept.is_empty() == true &&
            kept.is_empty() == true &&
            referenced.is_empty() == true &&
            skills_unchanged == true
        {
            self.ui.info(&format!("No files found for {} in current directory", description));
            // Files deleted by hand must not leave their owner installed forever.
            if dry_run == false && release_owners(&mut file_tracker, &owners) == true
            {
                file_tracker.save()?;
                self.ui.ok(&format!("Released the tracker ownership of {}", description));
            }
            return Ok(());
        }

        if dry_run == true
        {
            self.ui.blank();
            self.ui.info(&format!("Files that would be deleted for {}:", description));
            print_preview(&self.ui, &files_to_remove, &changelog_kept, &kept);
            report_referenced(&self.ui, &referenced);
            self.report_removal_sync(main.as_ref());
            for dir in &dirs
            {
                self.ui.item(Mark::Skip, &format!("{} (removed if empty)", dir.display()));
            }
            skills.skips.print(&self.ui);
            if skills_unchanged == true
            {
                self.ui.dry_run_complete();
            }
            else
            {
                report_dry_run(&self.ui, &skills.to_refresh, &skills.stale, &self.workspace);
            }
            return Ok(());
        }

        self.ui.blank();
        self.ui.info(&format!("Files to be removed for {}:", description));
        for file in files_to_remove.iter().chain(skills.stale.iter().copied())
        {
            self.ui.line(&format!("  • {}", file.display().to_string().yellow()));
        }
        for (target, _) in &skills.to_refresh
        {
            self.ui.line(&format!("  + {} (placed for the remaining agents and languages)", target.display().to_string().green()));
        }
        report_kept(&self.ui, &kept);
        report_referenced(&self.ui, &referenced);
        self.report_removal_sync(main.as_ref());
        skills.skips.print(&self.ui);
        self.ui.blank();

        if confirm_or_cancel(prompt, &self.ui, &format!("{} Proceed with removal? [y/N]: ", "?".yellow()))? == false
        {
            return Ok(());
        }

        let mut removed_count = 0;
        for file in &files_to_remove
        {
            if delete_tracked_file(&self.ui, file, &mut file_tracker) == true
            {
                self.ui.ok(&format!("Removed {}", file.display()));
                removed_count += 1;
            }
        }
        report_referenced(&self.ui, &referenced);

        for file in &changelog_kept
        {
            self.ui.info(&format!("Kept {} (log entries preserved)", file.display().to_string().yellow()));
        }

        // Main AGENTS.md stays on disk during normal remove operations, so release
        // ownership there explicitly even when it was not in the deletion candidate list.
        release_owners(&mut file_tracker, &owners);
        assign_skill_owners(&mut file_tracker, &skill_candidates.values().copied().collect::<Vec<_>>());
        // AGENTS.md is written before the tracker is saved; a failed write is reported after the save (SPEC-14).
        let main_applied = main.as_ref().map_or(Ok(()), |main| {
            agents_md::apply_sync(&mut file_tracker, &main.target, &main.sync).map(|()| {
                if let Some(sha) = &main.installed_sha
                {
                    file_tracker.set_installed_sha(&main.target, sha.clone());
                }
                agents_md::report_sync(&self.ui, &main.sync, &main.target, &self.workspace, false);
            })
        });
        let refreshed = apply_refresh(&self.ui, &mut file_tracker, &self.workspace, catalogs.templates.version, &skills.to_refresh, &skills.stale);
        main_applied.and(refreshed)?;
        remove_empty_dirs(&self.ui, &dirs);

        self.ui.blank();
        self.ui.ok(&format!("Removed {} file{} for {}", removed_count, plural(removed_count, "", "s"), description));
        if kept.is_empty() == false
        {
            self.ui.info(&format!("Kept {} file{} {} not slopctl's to delete", kept.len(), plural(kept.len(), "", "s"), plural(kept.len(), "that is", "that are")));
        }

        Ok(())
    }

    /// Lists the AGENTS.md parts a removal takes out, and the ones it keeps
    fn report_removal_sync(&self, main: Option<&agents_md::RemovalSync>)
    {
        if let Some(main) = main
        {
            agents_md::report_sync(&self.ui, &main.sync, &main.target, &self.workspace, true);
            for line in agents_md::sync_skips(&main.sync, &main.target, &self.workspace)
            {
                self.ui.item(Mark::Skip, &line);
            }
        }
    }

    /// Resolves the workspace for the installed set left after releasing `owners`, from the local cache
    ///
    /// `None` when there is no template cache, or resolution fails (reported); skills are then left
    /// as they are and the next `update` reconciles them.
    fn resolve_after_removal(&self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, owners: &[(Owner, String)]) -> Option<ResolvedFiles>
    {
        require!(self.has_global_templates() == true, None);
        let config = &catalogs.templates;
        let remaining = |kind: Owner, known: &dyn Fn(&str) -> bool| -> Vec<String> {
            tracker.installed_owners(kind).into_iter().filter(|name| known(name) == true && owners.iter().any(|(k, n)| *k == kind && n == name) == false).collect()
        };
        let languages = remaining(Owner::Lang, &|name| config.languages.contains_key(name));
        let agents = remaining(Owner::Agent, &|name| config.agents.contains_key(name));
        let options = UpdateOptions { installed_languages: &languages, installed_agents: &agents, local_cache_only: true, ..Default::default() };
        TemplateEngine::new(self)
            .resolve_all_files_with(&options, catalogs)
            .inspect_err(|e| self.ui.warn(&format!("Skills were not reconciled: {}; run 'slopctl update' once the template cache is complete", e)))
            .ok()
    }

    /// Collects the files of one agent and returns the agent's workspace directories
    ///
    /// Sources are the Bill of Materials, tracked files owned by this agent alone, the agent's
    /// workspace skill directory, and tracked skill files inside the agent's directories. Copies of
    /// catalog skills are dropped from these candidates later; reconciliation decides them.
    fn collect_agent_files(&self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, agent_name: &str, removal: &mut Removal) -> Vec<PathBuf>
    {
        let current_dir = &self.workspace;
        let agent_catalog = &catalogs.agents;
        let agent_dirs = self.agent_workspace_dirs(agent_catalog, agent_name);

        let bom = BillOfMaterials::from_template_config(&catalogs.templates);
        removal.files.extend(existing_in_workspace(current_dir, bom.get_agent_files(agent_name)));

        // Tracked files owned by this agent alone. Ownership is authoritative and catalog-free, so
        // this also covers agents removed from templates.yml after installation. Shared entries
        // (other owners remain) are not deletion candidates; their ownership is released
        // tracker-wide after the removal loop.
        let owned: Vec<PathBuf> = tracker
            .absolute_entries()
            .filter(|(path, meta)| meta.agent == [agent_name] && meta.lang.is_empty() == true && meta.category != "main" && path.exists() == true)
            .map(|(path, _)| path)
            .collect();
        if bom.has_agent(agent_name) == false && owned.is_empty() == false
        {
            self.ui.info(&format!("Agent '{}' not in templates.yml, using installation records", agent_name.yellow()));
        }
        removal.files.extend(owned);

        // Skill directories catch untracked, manually placed skills.
        if let Some(raw_skill_dir) = agent_defaults::get_skill_dir_from_catalog(agent_catalog, agent_name)
        {
            scan_skill_dirs(&resolve_placeholder_path(raw_skill_dir, current_dir), &mut removal.dirs, &mut removal.files);
        }

        // Tracked skill files of this agent outside the standard skill directory tree
        for path in tracked_existing(tracker, "skill").into_iter().filter(|path| Self::path_belongs_to_agent(path, &agent_dirs) == true)
        {
            removal.dirs.extend(Self::skill_root_from_path(&path));
            removal.files.push(path);
        }

        removal.description.push(format!("agent '{}'", agent_name.yellow()));
        removal.dirs.extend(agent_defaults::get_workspace_marker_dirs_from_catalog(agent_catalog, agent_name, current_dir));
        agent_dirs
    }

    /// Collects the files of every agent and every skill (`remove` without `--agent` or `--lang`)
    fn collect_all_agent_files(&self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, removal: &mut Removal)
    {
        let current_dir = &self.workspace;
        let agent_catalog = &catalogs.agents;
        removal.files.extend(all_bom_files(current_dir, &BillOfMaterials::from_template_config(&catalogs.templates)));
        removal.files.extend(tracked_existing(tracker, "agent"));
        self.scan_all_skill_dirs(catalogs, &mut removal.dirs, &mut removal.files);
        for path in tracked_existing(tracker, "skill")
        {
            removal.dirs.extend(Self::skill_root_from_path(&path));
            removal.files.push(path);
        }

        removal.description.push("all agents and skills".to_string());
        removal.dirs.extend(agent_defaults::all_workspace_marker_dirs(agent_catalog, current_dir));
    }

    /// Adds every skill below the workspace skill directories
    ///
    /// Catches untracked, manually placed skills that the catalog and tracker do not know.
    fn scan_all_skill_dirs(&self, catalogs: &EffectiveCatalogs, dirs: &mut Vec<PathBuf>, files: &mut Vec<PathBuf>)
    {
        for dir in agent_defaults::get_workspace_skill_search_dirs_from_catalog(&catalogs.agents, &self.workspace)
        {
            scan_skill_dirs(&dir, dirs, files);
        }
    }

    /// Collects the files of one language
    ///
    /// The current catalog discovers untracked files, while installation records remain
    /// authoritative for every tracked language-owned file.
    fn collect_language_files(&self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, lang_name: &str, removal: &mut Removal)
    {
        let current_dir = &self.workspace;
        let config = &catalogs.templates;
        if config.languages.contains_key(lang_name) == true
        {
            for mapping in bom::resolve_language_files(lang_name, config).into_iter().flatten()
            {
                removal.files.extend(BillOfMaterials::resolve_workspace_path(&mapping.target).map(|path| current_dir.join(path)).filter(|path| path.exists() == true));
            }
            let skill_search_dirs = agent_defaults::get_workspace_skill_search_dirs_from_catalog(&catalogs.agents, current_dir);
            for skill in bom::resolve_language_skills(lang_name, config).into_iter().flatten()
            {
                for candidate in skill_search_dirs.iter().map(|dir| dir.join(skill.derive_name())).filter(|candidate| candidate.is_dir() == true)
                {
                    let _ = collect_files_recursive(&candidate, &mut removal.files);
                    removal.dirs.push(candidate);
                }
            }
        }
        else
        {
            self.ui.info(&format!("Language '{}' not in templates.yml, using installation records", lang_name.yellow()));
        }

        for (abs_path, meta) in tracker.absolute_entries()
        {
            if meta.has_lang(lang_name) == true && meta.category != "main" && abs_path.exists() == true
            {
                if meta.category == "skill"
                {
                    removal.dirs.extend(Self::skill_root_from_path(&abs_path));
                }
                removal.files.push(abs_path);
            }
        }

        removal.description.push(format!("language '{}'", lang_name.yellow()));
    }

    /// Remove every tracked file that one template system provided
    ///
    /// The counterpart to dropping a template layer from the configuration: deletes tracked files
    /// whose recorded origin is `source` and drops their tracker entries (also for files already
    /// gone from disk). Changelog-marker files are kept like in `remove --lang`; AGENTS.md has no
    /// single origin and is never touched (re-run `slopctl merge` to drop a system's fragments).
    ///
    /// # Arguments
    ///
    /// * `source` - Template system id, as recorded in the tracker
    /// * `force` - Also delete installed files the user modified
    /// * `dry_run` - Preview what would be removed without making changes
    /// * `prompt` - Asks for confirmation (`--yes` passes one that always agrees)
    ///
    /// # Errors
    ///
    /// Returns an error if the tracker cannot be read or written
    pub fn remove_source(&self, source: &str, force: bool, dry_run: bool, prompt: &mut dyn Prompt) -> Result<()>
    {
        let current_dir = &self.workspace;
        let mut file_tracker = FileTracker::open(current_dir, &self.ui, self.now)?;
        let tracked: Vec<PathBuf> = file_tracker.absolute_entries().filter(|(_, metadata)| metadata.origin.as_deref() == Some(source)).map(|(path, _)| path).collect();
        let (present, missing): (Vec<PathBuf>, Vec<PathBuf>) = tracked.into_iter().partition(|path| path.exists() == true);
        let (changelog_kept, deletable) = split_changelog_preserved(present);
        let (mut files_to_remove, kept) = split_user_owned(deletable, &file_tracker, force)?;
        files_to_remove.sort();

        if files_to_remove.is_empty() == true && missing.is_empty() == true && kept.is_empty() == true
        {
            self.ui.info(&format!("No files from template system '{}' are tracked in this workspace", source.yellow()));
            return Ok(());
        }

        self.ui.blank();
        self.ui.info(&format!("Files from template system '{}':", source.yellow()));
        print_preview(&self.ui, &files_to_remove, &changelog_kept, &kept);
        if missing.is_empty() == false
        {
            self.ui.item(Mark::Skip, &format!("{} tracker {} for files already deleted", missing.len(), plural(missing.len(), "entry", "entries")));
        }

        if dry_run == true
        {
            self.ui.dry_run_complete();
            return Ok(());
        }
        if confirm_or_cancel(prompt, &self.ui, &format!("\n{} Proceed with removal? [y/N]: ", "?".yellow()))? == false
        {
            return Ok(());
        }

        let removed_count = files_to_remove.iter().filter(|file| delete_tracked_file(&self.ui, file, &mut file_tracker) == true).count();
        for file in &missing
        {
            file_tracker.remove_entry(file);
        }
        file_tracker.save()?;

        self.ui.blank();
        self.ui.ok(&format!("Removed {} file{} from template system '{}'", removed_count, plural(removed_count, "", "s"), source.yellow()));
        Ok(())
    }

    /// Remove all slopctl-installed files from the current workspace, including AGENTS.md
    ///
    /// This is the `--purge` mode of `remove`. It discovers files from three sources
    /// (BoM, FileTracker, filesystem scan) and removes them all. AGENTS.md is included
    /// unless it has been customized and `force` is false.
    ///
    /// # Arguments
    ///
    /// * `force` - Also delete modified files, a customized AGENTS.md and changelog files
    /// * `dry_run` - Preview what would be removed without making changes
    /// * `prompt` - Asks for confirmation (`--yes` passes one that always agrees)
    ///
    /// # Errors
    ///
    /// Returns an error if file deletion fails or the current directory cannot be determined
    pub fn remove_purge(&self, force: bool, dry_run: bool, prompt: &mut dyn Prompt) -> Result<()>
    {
        let current_dir = &self.workspace;
        let catalogs = self.catalogs_lenient()?;

        let mut file_tracker = self.open_tracker(dry_run == false)?;

        let PurgeTargets { files: files_to_purge, agents_md_skipped, agents_md_path, changelog_skipped, kept } =
            self.collect_purge_targets(&catalogs, &file_tracker, force)?;

        if files_to_purge.is_empty() == true && agents_md_skipped == false && changelog_skipped.is_empty() == true && kept.is_empty() == true
        {
            self.ui.info("No slopctl files found to purge");
            // Entries of files deleted by hand would otherwise keep their owners installed (SPEC-38).
            if dry_run == false && file_tracker.release_all() == true
            {
                file_tracker.save()?;
                self.ui.ok("Dropped the tracker entries of files that are already gone");
            }
            return Ok(());
        }

        if dry_run == true
        {
            self.ui.blank();
            self.ui.info("Files that would be deleted:");

            for file in &files_to_purge
            {
                self.ui.item(Mark::Delete, &file.display().to_string());
            }

            if agents_md_skipped == true
            {
                self.ui.item(Mark::Skip, &format!("{} (skipped - customized, use --force)", agents_md_path.display()));
            }

            for file in &changelog_skipped
            {
                self.ui.item(Mark::Skip, &format!("{} (skipped - log entries preserved, use --force)", file.display()));
            }
            report_kept(&self.ui, &kept);

            self.ui.dry_run_complete();
            return Ok(());
        }

        if confirm_or_cancel(prompt, &self.ui, &format!("{} Are you sure you want to purge all slopctl files? (y/N): ", "?".yellow()))? == false
        {
            return Ok(());
        }

        let purged_count = files_to_purge
            .iter()
            .inspect(|file| self.ui.info(&format!("Removing {}", file.display().to_string().yellow())))
            .filter(|file| delete_tracked_file(&self.ui, file, &mut file_tracker) == true)
            .count();
        // Kept files stay recorded without owners, so nothing counts as installed afterwards.
        file_tracker.release_all();
        file_tracker.save()?;

        remove_empty_dirs(&self.ui, &agent_defaults::all_workspace_marker_dirs(&catalogs.agents, current_dir));

        if agents_md_skipped == true
        {
            self.ui.line(&format!("{} AGENTS.md has been customized and was not deleted", "→".yellow()));
            self.ui.line(&format!("{} Use --force to delete it anyway", "→".yellow()));
        }

        for file in &changelog_skipped
        {
            self.ui.line(&format!("{} {} contains user log entries and was not deleted; use --force to delete it anyway", "→".yellow(), file.display()));
        }
        report_kept(&self.ui, &kept);

        if purged_count == 0
        {
            self.ui.info("No slopctl files found to purge");
        }
        else
        {
            self.ui.ok(&format!("Purged {} file{} successfully", purged_count, plural(purged_count, "", "s")));
        }

        Ok(())
    }

    /// Collects every workspace file slopctl is responsible for, plus the AGENTS.md
    /// preservation decision.
    ///
    /// Pulls candidates from three sources (BoM, FileTracker, filesystem scan),
    /// deduplicates them, then resolves the AGENTS.md handling: if AGENTS.md is
    /// customized and `force` is false it is removed from the list and
    /// `agents_md_skipped` is set; otherwise it is added if not already present.
    /// Tracked, locally modified files carrying the changelog marker are likewise
    /// moved to `changelog_skipped` unless `force` is true, so user-owned log
    /// entries survive a purge.
    ///
    /// # Errors
    ///
    /// Returns an error if reading AGENTS.md fails.
    fn collect_purge_targets(&self, catalogs: &EffectiveCatalogs, file_tracker: &FileTracker, force: bool) -> Result<PurgeTargets>
    {
        let current_dir = &self.workspace;
        // BoM files are canonicalized so they dedup against tracker entries.
        let mut files_to_purge = all_bom_files(current_dir, &BillOfMaterials::from_template_config(&catalogs.templates));

        // Every tracked file of the workspace (catches top-level skills and files from older slopctl versions)
        files_to_purge.extend(file_tracker.absolute_entries().map(|(path, _)| path).filter(|path| path.exists() == true));

        // Workspace skill directories catch untracked, manually placed skills.
        self.scan_all_skill_dirs(catalogs, &mut Vec::new(), &mut files_to_purge);

        // One spelling per file, whatever source found it (SPEC-43).
        let mut files_to_purge: Vec<PathBuf> = files_to_purge.iter().map(|file| normalize_path(file)).collect();
        files_to_purge.sort();
        files_to_purge.dedup();

        // A customized AGENTS.md stays unless forced; with --force the user-file gate below still keeps an untracked one.
        let agents_md_path = current_dir.join(AGENTS_MD);
        let mut agents_md_skipped = false;
        if agents_md_path.exists() == true
        {
            let agents_md_canonical = crate::utils::normalize_path(&agents_md_path);
            files_to_purge.retain(|file| crate::utils::normalize_path(file) != agents_md_canonical);
            // Customized means changed since slopctl wrote it, or never written by slopctl (SPEC-15); a
            // file that cannot be read counts as customized.
            agents_md_skipped = file_tracker.check_modification(&agents_md_path).unwrap_or(FileStatus::Modified) != FileStatus::Unmodified && force == false;
            if agents_md_skipped == false
            {
                files_to_purge.push(agents_md_path.clone());
            }
        }

        // Preserve user-owned changelog files (marker present); --force overrides.
        let (changelog_skipped, files_to_purge) = if force == true
        {
            (Vec::new(), files_to_purge)
        }
        else
        {
            split_changelog_preserved(files_to_purge)
        };

        let (files_to_purge, kept) = split_user_owned(files_to_purge, file_tracker, force)?;

        Ok(PurgeTargets { files: files_to_purge, agents_md_skipped, agents_md_path, changelog_skipped, kept })
    }

    /// Collects the workspace directories that belong to an agent
    ///
    /// Returns the agent's marker directories plus its workspace-scoped skill and
    /// prompt directories from the catalog. Agents absent from the catalog yield an
    /// empty list; their files are removed via owner-based selection instead.
    fn agent_workspace_dirs(&self, catalog: &agent_defaults::AgentCatalog, agent_name: &str) -> Vec<PathBuf>
    {
        let mut dirs_list = agent_defaults::get_workspace_marker_dirs_from_catalog(catalog, agent_name, &self.workspace);
        dirs_list.extend(
            [agent_defaults::get_skill_dir_from_catalog(catalog, agent_name), agent_defaults::get_prompt_dir_from_catalog(catalog, agent_name)]
                .into_iter()
                .flatten()
                .map(|raw| resolve_placeholder_path(raw, &self.workspace))
        );
        dirs_list.sort();
        dirs_list.dedup();
        dirs_list
    }

    /// Check if a file path lives inside one of the agent's workspace directories
    ///
    /// Matches by path prefix against the precomputed directory list (never by
    /// substring), so path components elsewhere that happen to equal the agent
    /// name cannot cause false positives.
    fn path_belongs_to_agent(path: &std::path::Path, agent_dirs: &[PathBuf]) -> bool
    {
        let canonical_path = crate::utils::normalize_path(path);
        agent_dirs.iter().any(|dir| {
            let canonical_dir = crate::utils::normalize_path(dir);
            path.starts_with(dir) == true || canonical_path.starts_with(&canonical_dir) == true
        })
    }
}

#[cfg(test)] mod tests;
