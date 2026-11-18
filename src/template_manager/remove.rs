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
    agent_overlay::load_effective_catalogs_lenient,
    bom,
    bom::BillOfMaterials,
    file_tracker::{FileStatus, FileTracker},
    template_engine,
    utils::{Prompt, collect_files_recursive, remove_file_and_cleanup_parents}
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
fn report_kept(kept: &[(PathBuf, KeepReason)])
{
    for (file, reason) in kept
    {
        println!("  {} {} (kept - {})", "○".yellow(), file.display(), reason.describe());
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
        let current_dir = std::env::current_dir()?;
        let _ = self.try_migrate_tracker(&current_dir, dry_run == false);
        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), &current_dir)?;
        // A catalog mismatch must not block removal: tracker records still identify the agent's files.
        if let Some(agent_name) = agent &&
            let Err(mismatch) = catalogs.require_agent_consistent(agent_name)
        {
            eprintln!("{} {}", "!".yellow(), mismatch);
        }
        let has_agent_target = agent.is_some();
        let has_lang_target = lang.is_some();
        let remove_all = agent.is_none() && lang.is_none();

        let mut files_to_remove: Vec<PathBuf> = Vec::new();
        let mut description_parts: Vec<String> = Vec::new();
        let mut dirs_to_cleanup: Vec<PathBuf> = Vec::new();
        let mut agent_dirs: Vec<PathBuf> = Vec::new();

        // Collect agent files when agent or --all is requested.
        // Tries BoM first (templates.yml); falls back to FileTracker when the
        // agent/template entry was removed after installation.
        if has_agent_target == true || remove_all == true
        {
            let file_tracker = FileTracker::new(&current_dir)?;
            let agent_catalog = &catalogs.agents;
            let bom = Some(BillOfMaterials::from_template_config(&catalogs.templates));

            if let Some(agent_name) = agent
            {
                agent_dirs = Self::agent_workspace_dirs(agent_catalog, agent_name, &current_dir);

                let found_in_bom = if let Some(ref bom) = bom &&
                    bom.has_agent(agent_name) == true
                {
                    if let Some(agent_files) = bom.get_agent_files(agent_name)
                    {
                        files_to_remove.extend(agent_files.iter().filter(|f| f.exists()).filter_map(|f| fs::canonicalize(f).ok()));
                    }
                    true
                }
                else
                {
                    false
                };

                // Supplement with tracked files owned solely by this agent. Ownership is
                // authoritative and catalog-free, so this also covers agents removed from
                // templates.yml after installation. Shared entries (other owners remain)
                // are not deletion candidates; their ownership is released tracker-wide
                // after the removal loop.
                let mut owner_matches = 0usize;
                for (rel_path, meta) in file_tracker.get_entries()
                {
                    let abs_path = current_dir.join(&rel_path);
                    if meta.has_agent(agent_name) == true &&
                        meta.agent.len() == 1 &&
                        meta.lang.is_empty() == true &&
                        meta.category != "main" &&
                        abs_path.exists() == true &&
                        files_to_remove.contains(&abs_path) == false
                    {
                        files_to_remove.push(abs_path);
                        owner_matches += 1;
                    }
                }
                if found_in_bom == false && owner_matches > 0
                {
                    println!("{} Agent '{}' not in templates.yml, using installation records", "→".blue(), agent_name.yellow());
                }

                // Collect skill files under this agent's skill dir via filesystem scan
                // (catches untracked/manually placed skills that FileTracker misses).
                // Skip userprofile-based dirs because those are user-global and may
                // contain agent-internal files or other workspaces' skills.
                let userprofile = dirs::home_dir().unwrap_or_default();
                if let Some(raw_skill_dir) = agent_defaults::get_skill_dir_from_catalog(agent_catalog, agent_name) &&
                    raw_skill_dir.starts_with(agent_defaults::PLACEHOLDER_WORKSPACE) == true
                {
                    let skill_dir = resolve_placeholder_path(raw_skill_dir, &current_dir, &userprofile);
                    if skill_dir.exists() == true &&
                        let Ok(entries) = fs::read_dir(&skill_dir)
                    {
                        for entry in entries.flatten()
                        {
                            if entry.path().is_dir() == true
                            {
                                dirs_to_cleanup.push(entry.path());
                                let mut skill_files = Vec::new();
                                let _ = collect_files_recursive(&entry.path(), &mut skill_files);
                                for f in skill_files
                                {
                                    if files_to_remove.contains(&f) == false
                                    {
                                        files_to_remove.push(f);
                                    }
                                }
                            }
                        }
                    }
                }

                // Supplement with tracked skill files that belong to this agent
                // (covers paths outside the standard skill directory tree)
                let skill_entries = file_tracker.get_entries_by_category("skill");
                for (rel_path, _) in skill_entries
                {
                    let abs_path = current_dir.join(&rel_path);
                    if abs_path.exists() == true && Self::path_belongs_to_agent(&abs_path, &agent_dirs) == true && files_to_remove.contains(&abs_path) == false
                    {
                        if let Some(skill_root) = Self::skill_root_from_path(&abs_path)
                        {
                            dirs_to_cleanup.push(skill_root);
                        }
                        files_to_remove.push(abs_path);
                    }
                }

                // For cross-client agents, decide what happens to .agents/skills/.
                // If this is the last cross-client agent in the workspace, collect its
                // contents for deletion so orphaned skills don't accumulate.
                // If another cross-client agent is still installed, preserve the directory
                // and print an informational note so the user knows why it was skipped.
                if agent_defaults::reads_cross_client_skills_from_catalog(agent_catalog, agent_name) == true
                {
                    let other_cross_client: Vec<String> = agent_defaults::detect_all_installed_agents_from_catalog(agent_catalog, &current_dir)
                        .into_iter()
                        .filter(|other| *other != agent_name && agent_defaults::reads_cross_client_skills_from_catalog(agent_catalog, other) == true)
                        .collect();

                    let cross_client_dir = resolve_placeholder_path(agent_defaults::CROSS_CLIENT_SKILL_DIR, &current_dir, &userprofile);

                    if other_cross_client.is_empty() == true
                    {
                        if cross_client_dir.exists() == true &&
                            let Ok(entries) = fs::read_dir(&cross_client_dir)
                        {
                            for entry in entries.flatten()
                            {
                                if entry.path().is_dir() == true
                                {
                                    dirs_to_cleanup.push(entry.path());
                                    let mut skill_files = Vec::new();
                                    let _ = collect_files_recursive(&entry.path(), &mut skill_files);
                                    for f in skill_files
                                    {
                                        // Skip skills that belong to a language installation — those
                                        // must survive agent removal. Only agent-specific and
                                        // top-level skills (no language owners) are orphaned when
                                        // the last cross-client agent leaves. Untracked files are
                                        // collected too; the user-file gate keeps them.
                                        let is_lang_skill = file_tracker.get_metadata(&f).map(|meta| meta.lang.is_empty() == false).unwrap_or(false);

                                        if is_lang_skill == false && files_to_remove.contains(&f) == false
                                        {
                                            files_to_remove.push(f);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    else
                    {
                        let agents_list = other_cross_client.join(", ");
                        println!("{} Keeping {} (still in use by: {})", "→".blue(), agent_defaults::CROSS_CLIENT_SKILL_DIR, agents_list.yellow());
                    }
                }

                description_parts.push(format!("agent '{}'", agent_name.yellow()));
                dirs_to_cleanup.extend(agent_defaults::get_workspace_marker_dirs_from_catalog(agent_catalog, agent_name, &current_dir));
            }
            else
            {
                // --all: collect agent files from BoM if available, canonicalized
                // to absolute paths so they dedup correctly against FileTracker entries.
                if let Some(ref bom) = bom
                {
                    let agent_names = bom.get_agent_names();
                    for name in &agent_names
                    {
                        if let Some(agent_files) = bom.get_agent_files(name)
                        {
                            files_to_remove.extend(agent_files.iter().filter(|f| f.exists()).filter_map(|f| fs::canonicalize(f).ok()));
                        }
                    }
                }

                // Supplement with tracked agent files not already collected from BoM
                let agent_entries = file_tracker.get_entries_by_category("agent");
                for (rel_path, _) in agent_entries
                {
                    let abs_path = current_dir.join(&rel_path);
                    if abs_path.exists() == true && files_to_remove.contains(&abs_path) == false
                    {
                        files_to_remove.push(abs_path);
                    }
                }

                // Scan workspace-scoped agent skill directories on filesystem to catch
                // untracked/manually placed skills. Userprofile-based dirs are excluded;
                // those are covered by the FileTracker sweep below.
                let userprofile = dirs::home_dir().unwrap_or_default();
                let skill_search_dirs = agent_defaults::get_workspace_skill_search_dirs_from_catalog(agent_catalog, &current_dir, &userprofile);
                for dir in &skill_search_dirs
                {
                    if dir.exists() == true &&
                        let Ok(entries) = fs::read_dir(dir)
                    {
                        for entry in entries.flatten()
                        {
                            if entry.path().is_dir() == true
                            {
                                dirs_to_cleanup.push(entry.path());
                                let mut skill_files = Vec::new();
                                let _ = collect_files_recursive(&entry.path(), &mut skill_files);
                                for f in skill_files
                                {
                                    if files_to_remove.contains(&f) == false
                                    {
                                        files_to_remove.push(f);
                                    }
                                }
                            }
                        }
                    }
                }

                // Supplement with tracked skill files not already collected from filesystem
                let skill_entries = file_tracker.get_entries_by_category("skill");
                for (rel_path, _) in skill_entries
                {
                    let abs_path = current_dir.join(&rel_path);
                    if abs_path.exists() == true && files_to_remove.contains(&abs_path) == false
                    {
                        if let Some(skill_root) = Self::skill_root_from_path(&abs_path)
                        {
                            dirs_to_cleanup.push(skill_root);
                        }
                        files_to_remove.push(abs_path);
                    }
                }

                description_parts.push("all agents and skills".to_string());
                for name in agent_defaults::list_agent_names_from_catalog(agent_catalog)
                {
                    dirs_to_cleanup.extend(agent_defaults::get_workspace_marker_dirs_from_catalog(agent_catalog, name, &current_dir));
                }
            }
        }

        // Collect language disk files when --lang is requested.
        // The current catalog discovers untracked files, while installation
        // records remain authoritative for every tracked language-owned file.
        if has_lang_target == true
        {
            let lang_name = lang.unwrap();

            let config = &catalogs.templates;
            let found_in_config = if config.languages.contains_key(lang_name) == true
            {
                if let Ok(file_mappings) = bom::resolve_language_files(lang_name, config)
                {
                    for mapping in file_mappings
                    {
                        if let Some(path) = BillOfMaterials::resolve_workspace_path(&mapping.target)
                        {
                            let abs_path = current_dir.join(path);
                            if abs_path.exists() == true && files_to_remove.contains(&abs_path) == false
                            {
                                files_to_remove.push(abs_path);
                            }
                        }
                    }
                }
                if let Ok(lang_skills) = bom::resolve_language_skills(lang_name, config)
                {
                    let userprofile = dirs::home_dir().unwrap_or_default();
                    let skill_search_dirs = agent_defaults::get_workspace_skill_search_dirs_from_catalog(&catalogs.agents, &current_dir, &userprofile);
                    for skill in lang_skills
                    {
                        for search_dir in &skill_search_dirs
                        {
                            let candidate = search_dir.join(skill.derive_name());
                            if candidate.is_dir() == true
                            {
                                dirs_to_cleanup.push(candidate.clone());
                                let mut skill_files = Vec::new();
                                collect_files_recursive(&candidate, &mut skill_files)?;
                                for f in skill_files
                                {
                                    if files_to_remove.contains(&f) == false
                                    {
                                        files_to_remove.push(f);
                                    }
                                }
                            }
                        }
                    }
                }
                true
            }
            else
            {
                false
            };

            if found_in_config == false
            {
                println!("{} Language '{}' not in templates.yml, using installation records", "→".blue(), lang_name.yellow());
            }

            let file_tracker = FileTracker::new(&current_dir)?;
            let all_entries = file_tracker.get_entries();
            for (rel_path, meta) in all_entries
            {
                let abs_path = current_dir.join(&rel_path);
                if meta.has_lang(lang_name) == true && meta.category != "main" && abs_path.exists() == true && files_to_remove.contains(&abs_path) == false
                {
                    if meta.category == "skill" &&
                        let Some(skill_root) = Self::skill_root_from_path(&abs_path)
                    {
                        dirs_to_cleanup.push(skill_root);
                    }
                    files_to_remove.push(abs_path);
                }
            }

            description_parts.push(format!("language '{}'", lang_name.yellow()));
        }

        files_to_remove.sort();
        files_to_remove.dedup();

        // Preserve user-owned changelog files regardless of how they were collected:
        // their log history is not stale template state.
        let (changelog_kept, deletable) = split_changelog_preserved(files_to_remove);
        let mut file_tracker = FileTracker::new(&current_dir)?;
        let (deletable, kept) = split_user_owned(deletable, &file_tracker, force)?;
        files_to_remove = deletable;

        dirs_to_cleanup.sort_by(|left, right| right.components().count().cmp(&left.components().count()).then_with(|| left.cmp(right)));
        dirs_to_cleanup.dedup();
        dirs_to_cleanup.retain(|dir| dir.exists() == true);

        let description = description_parts.join(", ");

        if files_to_remove.is_empty() == true && dirs_to_cleanup.is_empty() == true && changelog_kept.is_empty() == true && kept.is_empty() == true
        {
            println!("{} No files found for {} in current directory", "→".blue(), description);
            return Ok(());
        }

        if dry_run == true
        {
            println!("\n{} Files that would be deleted for {}:", "→".blue(), description);

            for file in &files_to_remove
            {
                println!("  {} {}", "●".red(), file.display());
            }

            for file in &changelog_kept
            {
                println!("  {} {} (kept - log entries preserved)", "○".yellow(), file.display());
            }
            report_kept(&kept);

            for dir in &dirs_to_cleanup
            {
                if dir.exists() == true
                {
                    println!("  {} {} (removed if empty)", "○".yellow(), dir.display());
                }
            }

            println!("\n{} Dry run complete. No files were modified.", "✓".green());
            return Ok(());
        }

        println!("\n{} Files to be removed for {}:", "→".blue(), description);
        for file in &files_to_remove
        {
            println!("  • {}", file.display().to_string().yellow());
        }
        report_kept(&kept);
        println!();

        if force == false && prompt.confirm(&format!("{} Proceed with removal? [y/N]: ", "?".yellow()))? == false
        {
            println!("{} Operation cancelled", "✗".red());
            return Ok(());
        }

        let mut removed_count = 0;
        for file in &files_to_remove
        {
            if has_lang_target == true &&
                let Some(lang_name) = lang
            {
                file_tracker.release_lang(file, lang_name);
            }
            if has_agent_target == true &&
                let Some(agent_name) = agent
            {
                file_tracker.release_agent(file, agent_name);
            }

            let is_main_file = file.file_name().is_some_and(|name| name == "AGENTS.md");
            // Tracked files that physically live inside the agent's directory tree are
            // removed with that agent. Language skills (lang != LANG_NONE, agent == [])
            // are installed into the native skill dir of native-only agents like Claude;
            // the tracker records them as lang-owned, so is_unreferenced() stays false.
            // Untracked and modified files never reach this point (split_user_owned).
            let in_agent_dir = has_agent_target == true && Self::path_belongs_to_agent(file, &agent_dirs) == true;
            let should_remove = remove_all == true || in_agent_dir == true || (is_main_file == false && file_tracker.is_unreferenced(file) == true);

            if should_remove == true
            {
                match remove_file_and_cleanup_parents(file)
                {
                    | Ok(_) =>
                    {
                        file_tracker.remove_entry(file);
                        println!("{} Removed {}", "✓".green(), file.display());
                        removed_count += 1;
                    }
                    | Err(e) =>
                    {
                        eprintln!("{} Failed to remove {}: {}", "✗".red(), file.display(), e);
                    }
                }
            }
            else
            {
                println!("{} Kept {} (still referenced)", "→".blue(), file.display().to_string().yellow());
            }
        }

        for file in &changelog_kept
        {
            println!("{} Kept {} (log entries preserved)", "→".blue(), file.display().to_string().yellow());
        }

        // Main AGENTS.md stays on disk during normal remove operations, so release
        // ownership there explicitly even when it was not in the deletion candidate list.
        if has_lang_target == true
        {
            let lang_name = lang.unwrap();
            file_tracker.clear_lang_owner(lang_name);
        }
        if has_agent_target == true
        {
            let agent_name = agent.unwrap();
            file_tracker.clear_agent_owner(agent_name);
        }

        file_tracker.save()?;

        for dir in &dirs_to_cleanup
        {
            if dir.exists() == true && fs::remove_dir(dir).is_ok() == true
            {
                println!("{} Removed empty directory {}", "✓".green(), dir.display());
            }
        }

        println!("\n{} Removed {} file(s) for {}", "✓".green(), removed_count, description);
        if kept.is_empty() == false
        {
            println!("{} Kept {} file(s) that are not slopctl's to delete", "→".blue(), kept.len());
        }

        Ok(())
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
        let current_dir = std::env::current_dir()?;
        let mut file_tracker = FileTracker::new(&current_dir)?;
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
            println!("{} No files from template system '{}' are tracked in this workspace", "→".blue(), source.yellow());
            return Ok(());
        }

        let heading = if dry_run == true
        {
            "Files that would be deleted"
        }
        else
        {
            "Files to be removed"
        };
        println!("\n{} {} for template system '{}':", "→".blue(), heading, source.yellow());
        for file in &files_to_remove
        {
            println!("  {} {}", "●".red(), file.display());
        }
        for file in &changelog_kept
        {
            println!("  {} {} (kept - log entries preserved)", "○".yellow(), file.display());
        }
        report_kept(&kept);
        if missing.is_empty() == false
        {
            println!(
                "  {} {} tracker entr{} for files already deleted",
                "○".yellow(),
                missing.len(),
                if missing.len() == 1
                {
                    "y"
                }
                else
                {
                    "ies"
                }
            );
        }

        if dry_run == true
        {
            println!("\n{} Dry run complete. No files were modified.", "✓".green());
            return Ok(());
        }
        if force == false && prompt.confirm(&format!("\n{} Proceed with removal? [y/N]: ", "?".yellow()))? == false
        {
            println!("{} Operation cancelled", "✗".red());
            return Ok(());
        }

        let mut removed_count = 0;
        for file in &files_to_remove
        {
            match remove_file_and_cleanup_parents(file)
            {
                | Ok(_) =>
                {
                    file_tracker.remove_entry(file);
                    removed_count += 1;
                }
                | Err(e) => eprintln!("{} Failed to remove {}: {}", "✗".red(), file.display(), e)
            }
        }
        for file in &missing
        {
            file_tracker.remove_entry(file);
        }
        file_tracker.save()?;

        println!("\n{} Removed {} file(s) from template system '{}'", "✓".green(), removed_count, source.yellow());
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
        let current_dir = std::env::current_dir()?;
        let _ = self.try_migrate_tracker(&current_dir, dry_run == false);

        let PurgeTargets { files: files_to_purge, agents_md_skipped, agents_md_path, changelog_skipped, kept } = self.collect_purge_targets(&current_dir, force)?;

        if files_to_purge.is_empty() == true && agents_md_skipped == false && changelog_skipped.is_empty() == true && kept.is_empty() == true
        {
            println!("{} No slopctl files found to purge", "→".blue());
            return Ok(());
        }

        if dry_run == true
        {
            println!("\n{} Files that would be deleted:", "→".blue());

            for file in &files_to_purge
            {
                println!("  {} {}", "●".red(), file.display());
            }

            if agents_md_skipped == true
            {
                println!("  {} {} (skipped - customized, use --force)", "○".yellow(), agents_md_path.display());
            }

            for file in &changelog_skipped
            {
                println!("  {} {} (skipped - log entries preserved, use --force)", "○".yellow(), file.display());
            }
            report_kept(&kept);

            println!("\n{} Dry run complete. No files were modified.", "✓".green());
            return Ok(());
        }

        if force == false && prompt.confirm(&format!("{} Are you sure you want to purge all slopctl files? (y/N): ", "?".yellow()))? == false
        {
            println!("{} Operation cancelled", "→".blue());
            return Ok(());
        }

        let mut file_tracker = FileTracker::new(&current_dir)?;

        let mut purged_count = 0;
        for file in &files_to_purge
        {
            println!("{} Removing {}", "→".blue(), file.display().to_string().yellow());
            if let Err(e) = remove_file_and_cleanup_parents(file)
            {
                eprintln!("{} Failed to remove {}: {}", "✗".red(), file.display(), e);
            }
            else
            {
                purged_count += 1;
                file_tracker.remove_entry(file);
            }
        }

        file_tracker.save()?;

        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), &current_dir)?;
        for name in agent_defaults::list_agent_names_from_catalog(&catalogs.agents)
        {
            for dir in agent_defaults::get_workspace_marker_dirs_from_catalog(&catalogs.agents, name, &current_dir)
            {
                if dir.exists() == true && fs::remove_dir(&dir).is_ok() == true
                {
                    println!("{} Removed empty directory {}", "✓".green(), dir.display());
                }
            }
        }

        if agents_md_skipped == true
        {
            println!("{} AGENTS.md has been customized and was not deleted", "→".yellow());
            println!("{} Use --force to delete it anyway", "→".yellow());
        }

        for file in &changelog_skipped
        {
            println!("{} {} contains user log entries and was not deleted; use --force to delete it anyway", "→".yellow(), file.display());
        }
        report_kept(&kept);

        if purged_count == 0
        {
            println!("{} No slopctl files found to purge", "→".blue());
        }
        else
        {
            println!("{} Purged {} file(s) successfully", "✓".green(), purged_count);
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
    fn collect_purge_targets(&self, current_dir: &Path, force: bool) -> Result<PurgeTargets>
    {
        let mut files_to_purge: Vec<PathBuf> = Vec::new();

        // Collect agent files from BoM (template-defined), canonicalized to
        // absolute paths so they dedup correctly against FileTracker entries.
        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), current_dir)?;
        {
            let bom = BillOfMaterials::from_template_config(&catalogs.templates);
            for agent in &bom.get_agent_names()
            {
                if let Some(files) = bom.get_agent_files(agent)
                {
                    for file in files
                    {
                        if file.exists() == true &&
                            let Ok(canonical) = fs::canonicalize(file)
                        {
                            files_to_purge.push(canonical);
                        }
                    }
                }
            }
        }

        // Merge all FileTracker entries for the workspace (catches top-level skills
        // and files from older slopctl versions).
        let file_tracker = FileTracker::new(current_dir)?;
        for (rel_path, _) in file_tracker.get_entries()
        {
            let abs_path = current_dir.join(&rel_path);
            if abs_path.exists() == true
            {
                files_to_purge.push(abs_path);
            }
        }

        // Scan workspace-scoped agent skill directories on disk to catch untracked/manually
        // placed skills. Userprofile-based dirs are excluded.
        let userprofile = dirs::home_dir().unwrap_or_default();
        let skill_search_dirs = agent_defaults::get_workspace_skill_search_dirs_from_catalog(&catalogs.agents, current_dir, &userprofile);
        for dir in &skill_search_dirs
        {
            if dir.exists() == true &&
                let Ok(entries) = fs::read_dir(dir)
            {
                for entry in entries.flatten()
                {
                    if entry.path().is_dir() == true
                    {
                        let mut skill_files = Vec::new();
                        let _ = collect_files_recursive(&entry.path(), &mut skill_files);
                        files_to_purge.extend(skill_files);
                    }
                }
            }
        }

        files_to_purge.sort();
        files_to_purge.dedup();

        // Resolve AGENTS.md handling
        let agents_md_path = current_dir.join("AGENTS.md");
        let mut agents_md_skipped = false;
        if agents_md_path.exists() == true
        {
            let agents_md_customized = template_engine::is_file_customized(&agents_md_path)?;
            let agents_md_canonical = fs::canonicalize(&agents_md_path).unwrap_or_else(|_| agents_md_path.clone());

            if agents_md_customized == true && force == false
            {
                agents_md_skipped = true;
                files_to_purge.retain(|f| {
                    let canonical = fs::canonicalize(f).unwrap_or_else(|_| f.clone());
                    canonical != agents_md_canonical
                });
            }
            else if files_to_purge.iter().any(|f| {
                let canonical = fs::canonicalize(f).unwrap_or_else(|_| f.clone());
                canonical == agents_md_canonical
            }) == false
            {
                files_to_purge.push(agents_md_path.clone());
            }
        }

        // Preserve user-owned changelog files (marker present); --force overrides.
        let mut changelog_skipped: Vec<PathBuf> = Vec::new();
        if force == false
        {
            let (skipped, kept) = split_changelog_preserved(files_to_purge);
            files_to_purge = kept;
            changelog_skipped = skipped;
        }

        let (files_to_purge, kept) = split_user_owned(files_to_purge, &file_tracker, force)?;

        Ok(PurgeTargets { files: files_to_purge, agents_md_skipped, agents_md_path, changelog_skipped, kept })
    }

    /// Collects the workspace directories that belong to an agent
    ///
    /// Returns the agent's marker directories plus its workspace-scoped skill and
    /// prompt directories from the catalog. Agents absent from the catalog yield an
    /// empty list; their files are removed via owner-based selection instead.
    fn agent_workspace_dirs(catalog: &agent_defaults::AgentCatalog, agent_name: &str, workspace: &Path) -> Vec<PathBuf>
    {
        let userprofile = dirs::home_dir().unwrap_or_default();
        let mut dirs_list = agent_defaults::get_workspace_marker_dirs_from_catalog(catalog, agent_name, workspace);
        for raw in
            [agent_defaults::get_skill_dir_from_catalog(catalog, agent_name), agent_defaults::get_prompt_dir_from_catalog(catalog, agent_name)].into_iter().flatten()
        {
            if raw.starts_with(agent_defaults::PLACEHOLDER_WORKSPACE) == true
            {
                let resolved = resolve_placeholder_path(raw, workspace, &userprofile);
                if dirs_list.contains(&resolved) == false
                {
                    dirs_list.push(resolved);
                }
            }
        }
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
