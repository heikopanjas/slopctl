//! Template remove command

use std::{
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{
    Result, agent_defaults,
    agent_defaults::resolve_placeholder_path,
    agent_overlay::{EffectiveCatalogs, load_effective_catalogs_lenient},
    bom,
    bom::BillOfMaterials,
    file_tracker::{FileStatus, FileTracker},
    template_engine,
    ui::{Mark, Ui},
    utils::{Prompt, collect_files_recursive, plural, remove_file_and_cleanup_parents}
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
    /// The file lies outside the workspace (e.g. a `$userprofile` skill) and may be shared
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
        if tracker.is_outside_workspace(&file) == true
        {
            kept.push((file, KeepReason::OutsideWorkspace));
        }
        else
        {
            match tracker.check_modification(&file)?
            {
                | FileStatus::NotTracked => kept.push((file, KeepReason::Untracked)),
                | FileStatus::Modified | FileStatus::Merged if force == false => kept.push((file, KeepReason::Modified)),
                | FileStatus::Unmodified | FileStatus::Modified | FileStatus::Merged | FileStatus::Deleted => deletable.push(file)
            }
        }
    }
    Ok((deletable, kept))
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

/// Canonical paths of the listed files that exist
fn existing_canonical(files: Option<&[PathBuf]>) -> impl Iterator<Item = PathBuf> + '_
{
    files.into_iter().flatten().filter_map(|file| fs::canonicalize(file).ok())
}

/// Absolute paths of the tracked files of `category` that exist
fn tracked_existing(tracker: &FileTracker, category: &str, workspace: &Path) -> Vec<PathBuf>
{
    tracker.get_entries_by_category(category).into_iter().map(|(rel_path, _)| workspace.join(rel_path)).filter(|path| path.exists() == true).collect()
}

/// Adds every skill directory below `dir` and all their files; a missing directory adds nothing
fn scan_skill_dirs(dir: &Path, dirs: &mut Vec<PathBuf>, files: &mut Vec<PathBuf>)
{
    for skill in fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir() == true)
    {
        let _ = collect_files_recursive(&skill, files);
        dirs.push(skill);
    }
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
    /// language. AGENTS.md is never touched.
    ///
    /// # Arguments
    ///
    /// * `agent` - Optional agent name. If Some, removes files for that agent only.
    /// * `lang` - Optional language name. If Some, removes disk files for that language.
    /// * `force` - If true, skip confirmation prompt
    /// * `dry_run` - If true, only show what would be removed without actually removing
    /// * `prompt` - Asks for confirmation unless `force` is set
    ///
    /// # Errors
    ///
    /// Returns an error if file deletion fails or the current directory cannot be determined
    pub fn remove(&self, agent: Option<&str>, lang: Option<&str>, force: bool, dry_run: bool, prompt: &mut dyn Prompt) -> Result<()>
    {
        let current_dir = &self.workspace;
        let _ = self.try_migrate_tracker(current_dir, dry_run == false);
        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), current_dir)?;
        self.ui.warnings(&catalogs.warnings);
        // A catalog mismatch must not block removal: tracker records still identify the agent's files.
        if let Some(agent_name) = agent &&
            let Err(mismatch) = catalogs.require_agent_consistent(agent_name)
        {
            self.ui.warnings(&[mismatch.to_string()]);
        }
        let mut file_tracker = FileTracker::open(current_dir, &self.ui, self.now)?;
        let remove_all = agent.is_none() && lang.is_none();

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

        let Removal { mut files, mut dirs, description } = removal;
        files.sort();
        files.dedup();
        // Preserve user-owned changelog files regardless of how they were collected:
        // their log history is not stale template state.
        let (changelog_kept, deletable) = split_changelog_preserved(files);
        let (files_to_remove, kept) = split_user_owned(deletable, &file_tracker, force)?;

        dirs.sort_by(|left, right| right.components().count().cmp(&left.components().count()).then_with(|| left.cmp(right)));
        dirs.dedup();
        dirs.retain(|dir| dir.exists() == true);

        let description = description.join(", ");

        if files_to_remove.is_empty() == true && dirs.is_empty() == true && changelog_kept.is_empty() == true && kept.is_empty() == true
        {
            self.ui.info(&format!("No files found for {} in current directory", description));
            return Ok(());
        }

        if dry_run == true
        {
            self.ui.blank();
            self.ui.info(&format!("Files that would be deleted for {}:", description));
            for file in &files_to_remove
            {
                self.ui.item(Mark::Delete, &file.display().to_string());
            }
            for file in &changelog_kept
            {
                self.ui.item(Mark::Skip, &format!("{} (kept - log entries preserved)", file.display()));
            }
            report_kept(&self.ui, &kept);
            for dir in &dirs
            {
                self.ui.item(Mark::Skip, &format!("{} (removed if empty)", dir.display()));
            }
            self.ui.dry_run_complete();
            return Ok(());
        }

        self.ui.blank();
        self.ui.info(&format!("Files to be removed for {}:", description));
        for file in &files_to_remove
        {
            self.ui.line(&format!("  • {}", file.display().to_string().yellow()));
        }
        report_kept(&self.ui, &kept);
        self.ui.blank();

        if force == false && prompt.confirm(&format!("{} Proceed with removal? [y/N]: ", "?".yellow()))? == false
        {
            self.ui.cancelled();
            return Ok(());
        }

        let mut removed_count = 0;
        for file in &files_to_remove
        {
            if let Some(lang_name) = lang
            {
                file_tracker.release_lang(file, lang_name);
            }
            if let Some(agent_name) = agent
            {
                file_tracker.release_agent(file, agent_name);
            }

            // Tracked files that physically live inside the agent's directory tree are
            // removed with that agent. Language skills (lang != LANG_NONE, agent == [])
            // are installed into the native skill dir of native-only agents like Claude;
            // the tracker records them as lang-owned, so is_unreferenced() stays false.
            // Untracked and modified files never reach this point (split_user_owned).
            let is_main_file = file.file_name().is_some_and(|name| name == "AGENTS.md");
            let should_remove =
                remove_all == true || Self::path_belongs_to_agent(file, &agent_dirs) == true || (is_main_file == false && file_tracker.is_unreferenced(file) == true);

            if should_remove == false
            {
                self.ui.info(&format!("Kept {} (still referenced)", file.display().to_string().yellow()));
            }
            else if delete_tracked_file(&self.ui, file, &mut file_tracker) == true
            {
                self.ui.ok(&format!("Removed {}", file.display()));
                removed_count += 1;
            }
        }

        for file in &changelog_kept
        {
            self.ui.info(&format!("Kept {} (log entries preserved)", file.display().to_string().yellow()));
        }

        // Main AGENTS.md stays on disk during normal remove operations, so release
        // ownership there explicitly even when it was not in the deletion candidate list.
        if let Some(lang_name) = lang
        {
            file_tracker.clear_lang_owner(lang_name);
        }
        if let Some(agent_name) = agent
        {
            file_tracker.clear_agent_owner(agent_name);
        }

        file_tracker.save()?;
        remove_empty_dirs(&self.ui, &dirs);

        self.ui.blank();
        self.ui.ok(&format!("Removed {} file(s) for {}", removed_count, description));
        if kept.is_empty() == false
        {
            self.ui.info(&format!("Kept {} file(s) that are not slopctl's to delete", kept.len()));
        }

        Ok(())
    }

    /// Collects the files of one agent and returns the agent's workspace directories
    ///
    /// Sources are the Bill of Materials, tracked files owned by this agent alone, the agent's
    /// workspace skill directory, and tracked skill files inside the agent's directories. The
    /// last cross-client agent also takes the cross-client skills that no language owns.
    fn collect_agent_files(&self, catalogs: &EffectiveCatalogs, tracker: &FileTracker, agent_name: &str, removal: &mut Removal) -> Vec<PathBuf>
    {
        let current_dir = &self.workspace;
        let agent_catalog = &catalogs.agents;
        let agent_dirs = self.agent_workspace_dirs(agent_catalog, agent_name);

        let bom = BillOfMaterials::from_template_config(&catalogs.templates);
        removal.files.extend(existing_canonical(bom.get_agent_files(agent_name)));

        // Tracked files owned by this agent alone. Ownership is authoritative and catalog-free, so
        // this also covers agents removed from templates.yml after installation. Shared entries
        // (other owners remain) are not deletion candidates; their ownership is released
        // tracker-wide after the removal loop.
        let owned: Vec<PathBuf> = tracker
            .get_entries()
            .into_iter()
            .filter(|(_, meta)| meta.agent == [agent_name] && meta.lang.is_empty() == true && meta.category != "main")
            .map(|(rel_path, _)| current_dir.join(rel_path))
            .filter(|path| path.exists() == true)
            .collect();
        if bom.has_agent(agent_name) == false && owned.is_empty() == false
        {
            self.ui.info(&format!("Agent '{}' not in templates.yml, using installation records", agent_name.yellow()));
        }
        removal.files.extend(owned);

        // Skill directories catch untracked, manually placed skills. A `$userprofile` skill dir is
        // user-global and may hold agent-internal files or other workspaces' skills, so it is skipped.
        if let Some(raw_skill_dir) =
            agent_defaults::get_skill_dir_from_catalog(agent_catalog, agent_name).filter(|raw| raw.starts_with(agent_defaults::PLACEHOLDER_WORKSPACE) == true)
        {
            scan_skill_dirs(&resolve_placeholder_path(raw_skill_dir, current_dir, &self.home), &mut removal.dirs, &mut removal.files);
        }

        // Tracked skill files of this agent outside the standard skill directory tree
        for path in tracked_existing(tracker, "skill", current_dir).into_iter().filter(|path| Self::path_belongs_to_agent(path, &agent_dirs) == true)
        {
            removal.dirs.extend(Self::skill_root_from_path(&path));
            removal.files.push(path);
        }

        // The last cross-client agent takes the orphaned skills in .agents/skills/; while another
        // one is installed, the directory stays.
        if agent_defaults::reads_cross_client_skills_from_catalog(agent_catalog, agent_name) == true
        {
            let other_cross_client: Vec<String> = agent_defaults::detect_all_installed_agents_from_catalog(agent_catalog, current_dir)
                .into_iter()
                .filter(|other| *other != agent_name)
                .filter(|other| agent_defaults::reads_cross_client_skills_from_catalog(agent_catalog, other) == true)
                .collect();
            if other_cross_client.is_empty() == true
            {
                let cross_client_dir = resolve_placeholder_path(agent_defaults::CROSS_CLIENT_SKILL_DIR, current_dir, &self.home);
                let mut skill_files = Vec::new();
                scan_skill_dirs(&cross_client_dir, &mut removal.dirs, &mut skill_files);
                // Language skills survive agent removal. Untracked files are collected too; the
                // user-file gate keeps them.
                removal.files.extend(skill_files.into_iter().filter(|file| tracker.get_metadata(file).is_none_or(|meta| meta.lang.is_empty()) == true));
            }
            else
            {
                self.ui.info(&format!("Keeping {} (still in use by: {})", agent_defaults::CROSS_CLIENT_SKILL_DIR, other_cross_client.join(", ").yellow()));
            }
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
        let bom = BillOfMaterials::from_template_config(&catalogs.templates);
        for name in bom.get_agent_names()
        {
            removal.files.extend(existing_canonical(bom.get_agent_files(&name)));
        }
        removal.files.extend(tracked_existing(tracker, "agent", current_dir));

        // Workspace skill directories catch untracked skills; `$userprofile` ones are left alone.
        for dir in agent_defaults::get_workspace_skill_search_dirs_from_catalog(agent_catalog, current_dir, &self.home)
        {
            scan_skill_dirs(&dir, &mut removal.dirs, &mut removal.files);
        }
        for path in tracked_existing(tracker, "skill", current_dir)
        {
            removal.dirs.extend(Self::skill_root_from_path(&path));
            removal.files.push(path);
        }

        removal.description.push("all agents and skills".to_string());
        for name in agent_defaults::list_agent_names_from_catalog(agent_catalog)
        {
            removal.dirs.extend(agent_defaults::get_workspace_marker_dirs_from_catalog(agent_catalog, name, current_dir));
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
            let skill_search_dirs = agent_defaults::get_workspace_skill_search_dirs_from_catalog(&catalogs.agents, current_dir, &self.home);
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

        for (rel_path, meta) in tracker.get_entries()
        {
            let abs_path = current_dir.join(&rel_path);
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
    /// * `force` - Skip the confirmation prompt
    /// * `dry_run` - Preview what would be removed without making changes
    /// * `prompt` - Asks for confirmation unless `force` is set
    ///
    /// # Errors
    ///
    /// Returns an error if the tracker cannot be read or written
    pub fn remove_source(&self, source: &str, force: bool, dry_run: bool, prompt: &mut dyn Prompt) -> Result<()>
    {
        let current_dir = &self.workspace;
        let mut file_tracker = FileTracker::open(current_dir, &self.ui, self.now)?;
        let tracked: Vec<PathBuf> = file_tracker
            .get_entries()
            .into_iter()
            .filter(|(_, metadata)| metadata.origin.as_deref() == Some(source))
            .map(|(rel_path, _)| current_dir.join(rel_path))
            .collect();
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
        for file in &files_to_remove
        {
            self.ui.item(Mark::Delete, &file.display().to_string());
        }
        for file in &changelog_kept
        {
            self.ui.item(Mark::Skip, &format!("{} (kept - log entries preserved)", file.display()));
        }
        report_kept(&self.ui, &kept);
        if missing.is_empty() == false
        {
            self.ui.item(Mark::Skip, &format!("{} tracker {} for files already deleted", missing.len(), plural(missing.len(), "entry", "entries")));
        }

        if dry_run == true
        {
            self.ui.dry_run_complete();
            return Ok(());
        }
        if force == false && prompt.confirm(&format!("\n{} Proceed with removal? [y/N]: ", "?".yellow()))? == false
        {
            self.ui.cancelled();
            return Ok(());
        }

        let removed_count = files_to_remove.iter().filter(|file| delete_tracked_file(&self.ui, file, &mut file_tracker) == true).count();
        for file in &missing
        {
            file_tracker.remove_entry(file);
        }
        file_tracker.save()?;

        self.ui.blank();
        self.ui.ok(&format!("Removed {} file(s) from template system '{}'", removed_count, source.yellow()));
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
    /// * `force` - Skip confirmation prompt; also deletes a customized AGENTS.md
    /// * `dry_run` - Preview what would be removed without making changes
    /// * `prompt` - Asks for confirmation unless `force` is set
    ///
    /// # Errors
    ///
    /// Returns an error if file deletion fails or the current directory cannot be determined
    pub fn remove_purge(&self, force: bool, dry_run: bool, prompt: &mut dyn Prompt) -> Result<()>
    {
        let current_dir = &self.workspace;
        let _ = self.try_migrate_tracker(current_dir, dry_run == false);

        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), current_dir)?;
        self.ui.warnings(&catalogs.warnings);

        let mut file_tracker = FileTracker::open(current_dir, &self.ui, self.now)?;
        let PurgeTargets { files: files_to_purge, agents_md_skipped, agents_md_path, changelog_skipped, kept } =
            self.collect_purge_targets(&catalogs, &file_tracker, force)?;

        if files_to_purge.is_empty() == true && agents_md_skipped == false && changelog_skipped.is_empty() == true && kept.is_empty() == true
        {
            self.ui.info("No slopctl files found to purge");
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

        if force == false && prompt.confirm(&format!("{} Are you sure you want to purge all slopctl files? (y/N): ", "?".yellow()))? == false
        {
            self.ui.cancelled();
            return Ok(());
        }

        let purged_count = files_to_purge
            .iter()
            .inspect(|file| self.ui.info(&format!("Removing {}", file.display().to_string().yellow())))
            .filter(|file| delete_tracked_file(&self.ui, file, &mut file_tracker) == true)
            .count();
        file_tracker.save()?;

        let marker_dirs: Vec<PathBuf> = agent_defaults::list_agent_names_from_catalog(&catalogs.agents)
            .into_iter()
            .flat_map(|name| agent_defaults::get_workspace_marker_dirs_from_catalog(&catalogs.agents, name, current_dir))
            .collect();
        remove_empty_dirs(&self.ui, &marker_dirs);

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
            self.ui.ok(&format!("Purged {} file(s) successfully", purged_count));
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
        let bom = BillOfMaterials::from_template_config(&catalogs.templates);
        let mut files_to_purge: Vec<PathBuf> = bom.get_agent_names().iter().flat_map(|agent| existing_canonical(bom.get_agent_files(agent))).collect();

        // Every tracked file of the workspace (catches top-level skills and files from older slopctl versions)
        files_to_purge.extend(file_tracker.get_entries().into_iter().map(|(rel_path, _)| current_dir.join(rel_path)).filter(|path| path.exists() == true));

        // Workspace skill directories catch untracked, manually placed skills; `$userprofile` ones are left alone.
        let mut skill_dirs = Vec::new();
        for dir in agent_defaults::get_workspace_skill_search_dirs_from_catalog(&catalogs.agents, current_dir, &self.home)
        {
            scan_skill_dirs(&dir, &mut skill_dirs, &mut files_to_purge);
        }

        files_to_purge.sort();
        files_to_purge.dedup();

        // A customized AGENTS.md stays unless forced; an uncustomized one is purged even when untracked.
        let agents_md_path = current_dir.join("AGENTS.md");
        let mut agents_md_skipped = false;
        if agents_md_path.exists() == true
        {
            let agents_md_canonical = fs::canonicalize(&agents_md_path).unwrap_or(agents_md_path.clone());
            files_to_purge.retain(|file| fs::canonicalize(file).unwrap_or(file.clone()) != agents_md_canonical);
            agents_md_skipped = template_engine::is_file_customized(&agents_md_path)? == true && force == false;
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
                .filter(|raw| raw.starts_with(agent_defaults::PLACEHOLDER_WORKSPACE) == true)
                .map(|raw| resolve_placeholder_path(raw, &self.workspace, &self.home))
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
        let canonical_path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        agent_dirs.iter().any(|dir| {
            let canonical_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
            path.starts_with(dir) == true || canonical_path.starts_with(&canonical_dir) == true
        })
    }
}

#[cfg(test)] mod tests;
