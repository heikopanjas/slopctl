//! The `init` command: install a language or agent into the workspace

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{
    TemplateManager,
    agents_md::{self, PartSync},
    scope::{assign_skill_owners, catalog_skill_names, stale_skill_copies, target_set},
    update::{RefreshPlan, apply_refresh, plan_refresh}
};
use crate::{
    Result,
    agent_overlay::EffectiveCatalogs,
    decision::{self, PlannedFileActionKind},
    file_tracker::{FileMetadata, FileStatus, FileTracker},
    parts,
    template_engine::{self, ResolvedFile, ResolvedFiles, TemplateContext, TemplateEngine, UpdateOptions},
    ui::Mark,
    utils::{copy_file_with_mkdir, write_file_with_mkdir}
};

/// What `init` does with every resolved file, decided before anything is written
struct PreflightPlan
{
    files: Vec<PlannedFileAction>
}

/// The planned action for one resolved file, by its index in the resolved list
struct PlannedFileAction
{
    index:      usize,
    source_sha: String,
    kind:       PlannedFileActionKind
}

impl TemplateManager
{
    /// Installs a language and/or agent into the workspace (`slopctl init`)
    ///
    /// Loads the catalogs (which checks their version), then resolves and installs the requested files.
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
    pub fn init(&self, options: &template_engine::UpdateOptions) -> Result<()>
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
                    "Workspace is already initialized with {}.\nUse 'slopctl update' to refresh templates, 'slopctl diff' to see template changes in customized \
                     files, or --force to reinstall.",
                    requested.join(" and ")
                ));
            }
        }

        // A given mission is stored for later runs; without one the stored mission applies (SPEC-16).
        let mission = self.mission(options.mission, options.dry_run)?;
        let options = &UpdateOptions { mission: mission.as_deref(), ..*options };
        // The strict loader checks the catalog version of every system (SPEC-29).
        let catalogs = self.catalogs()?;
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

        let engine = TemplateEngine::new(self);
        self.install(&engine, options, &catalogs)
    }

    fn push_parent_conflict(conflicts: &mut Vec<String>, path: &Path)
    {
        if let Some(parent) = path.parent().filter(|parent| parent.is_file() == true)
        {
            conflicts.push(format!("parent path '{}' is not a directory", parent.display()));
        }
    }

    fn preflight_installation(
        &self, ctx: &TemplateContext, skip_agents_md: bool, options: &UpdateOptions, files_to_copy: &[ResolvedFile], directories: &[PathBuf],
        file_tracker: &FileTracker
    ) -> Result<PreflightPlan>
    {
        let mut conflicts = Vec::new();
        let mut planned_files = Vec::new();
        let mut seen_targets: HashMap<PathBuf, &Path> = HashMap::new();

        if skip_agents_md == false
        {
            if ctx.target.exists() == true && ctx.target.is_dir() == true
            {
                conflicts.push(format!("target '{}' is a directory", ctx.target.display()));
            }
            Self::push_parent_conflict(&mut conflicts, &ctx.target);
        }

        for dir in directories
        {
            if dir.exists() == true && dir.is_dir() == false
            {
                conflicts.push(format!("directory target '{}' exists as a file", dir.display()));
            }
            Self::push_parent_conflict(&mut conflicts, dir);
        }

        for (index, entry) in files_to_copy.iter().enumerate()
        {
            if let Some(previous_source) = seen_targets.insert(entry.target.clone(), entry.source.as_path())
            {
                conflicts.push(format!(
                    "duplicate target '{}': '{}' and '{}' both write to the same file",
                    entry.target.display(),
                    previous_source.display(),
                    entry.source.display()
                ));
                continue;
            }

            let source_sha = FileTracker::calculate_sha256(&entry.source)?;
            Self::push_parent_conflict(&mut conflicts, &entry.target);

            let state = decision::inspect_target(file_tracker, &entry.target, &source_sha, &entry.provenance)?;
            let kind = decision::plan_install(&state, options.force, entry.provenance.category == "skill")
                .map_err(|conflict| {
                    let owners = file_tracker.get_metadata(&entry.target).map(FileMetadata::owner_labels).unwrap_or_default();
                    conflicts.push(conflict.describe(&entry.target, &owners));
                })
                .ok();
            planned_files.extend(kind.map(|kind| PlannedFileAction { index, source_sha, kind }));
        }

        if conflicts.is_empty() == false
        {
            let details = conflicts.iter().map(|conflict| format!("- {}", conflict)).collect::<Vec<_>>().join("\n");
            return Err(anyhow::anyhow!("Installation preflight failed:\n{}", details));
        }

        Ok(PreflightPlan { files: planned_files })
    }

    /// Updates local templates from global storage
    ///
    /// This method:
    /// 1. Resolves all files from templates.yml
    /// 2. Detects local modifications to AGENTS.md
    /// 3. Copies templates to current directory
    /// 4. Installs skills from templates.yml and CLI args
    ///
    /// Single AGENTS.md works for all agents. Agent-specific instruction files
    /// and prompts are copied if agent is specified.
    ///
    /// # Arguments
    ///
    /// * `options` - Aggregated CLI parameters for the update operation
    /// * `catalogs` - Effective catalogs (baseline, layers, overlays)
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - Global templates don't exist
    /// - Local modifications detected and force is false
    /// - Copy operations fail
    pub(super) fn install(&self, engine: &TemplateEngine, options: &UpdateOptions, catalogs: &EffectiveCatalogs) -> Result<()>
    {
        // A tracker error is reported after resolution errors, as resolution runs without it.
        let tracker = FileTracker::open(&self.workspace, &self.ui, self.now);
        let installed_languages = tracker.as_ref().map(FileTracker::get_installed_languages).unwrap_or_default();
        let installed_agents = tracker.as_ref().map(FileTracker::get_installed_agents).unwrap_or_default();
        let resolved =
            engine.resolve_all_files_with(&UpdateOptions { installed_languages: &installed_languages, installed_agents: &installed_agents, ..*options }, catalogs)?;
        let ctx = &resolved.context;
        let mut file_tracker = tracker?;

        // AGENTS.md is regenerated from the full installed state while it is the unedited assembly
        // slopctl wrote (SPEC-15, SPEC-16). In an edited one slopctl updates only its own parts
        // (SPEC-52); a file slopctl never wrote, or one that cannot be read, is kept. Anything but a
        // file in the way is reported by preflight.
        let skip_agents_md = ctx.target.is_file() == true && file_tracker.check_modification(&ctx.target).unwrap_or(FileStatus::Modified) != FileStatus::Unmodified;
        let main_sync = (skip_agents_md == true && options.force == false && file_tracker.get_metadata(&ctx.target).is_some() == true)
            .then(|| fs::read_to_string(&ctx.target).ok())
            .flatten()
            .map(|content| {
                let recorded = agents_md::recorded_parts(&file_tracker, &ctx.target);
                agents_md::plan_sync(&content, &recorded, &template_engine::main_fragments(ctx, options.mission), false, false)
            });
        // The resolved skills are the complete placement of the installed set after this run;
        // copies it no longer contains go (SPEC 10.2), which replaces hydration and sweeps.
        let stale = stale_skill_copies(&file_tracker, &catalog_skill_names(&catalogs.templates), &target_set(std::slice::from_ref(&resolved)));
        let no_candidates = BTreeMap::new();
        // Classifying the stale copies hashes them like preflight hashes the targets; one error path.
        let (preflight, reconcile) = self
            .preflight_installation(ctx, skip_agents_md, options, &resolved.files, &resolved.directories, &file_tracker)
            .and_then(|preflight| plan_refresh(&file_tracker, &self.workspace, &no_candidates, &stale, options.force).map(|reconcile| (preflight, reconcile)))?;

        if skip_agents_md && options.force == false
        {
            match main_sync
            {
                | Some(_) => self.ui.info("AGENTS.md has local changes; only the sections slopctl wrote are updated"),
                | None => self.ui.warn("AGENTS.md was not installed by slopctl, or cannot be read, and is kept")
            }
            self.ui.info("Use --force to overwrite AGENTS.md");
        }

        if options.dry_run == true
        {
            self.show_dry_run_files(&resolved, skip_agents_md, options, &preflight, &reconcile, main_sync.as_ref());
            return Ok(());
        }

        // Preflight ruled out targets in the way, so the writes below fail only in a read-only
        // workspace; they share one error path. Each file is recorded right after it is written, and
        // a failed write still saves the tracker, so it matches the disk (SPEC-14).
        let written = self
            .handle_main_template(ctx, options, skip_agents_md, main_sync, &mut file_tracker)
            .and_then(|()| {
                resolved
                    .directories
                    .iter()
                    .try_for_each(|dir_path| {
                        fs::create_dir_all(dir_path).map(|()| self.ui.item(Mark::Ok, &format!("{} (directory)", dir_path.display().to_string().yellow())))
                    })
                    .map_err(anyhow::Error::from)
            })
            .and_then(|()| self.copy_files_with_tracking(&resolved.files, &preflight, &mut file_tracker, ctx.template_version));
        if let Err(error) = written
        {
            return file_tracker.save().and(Err(error));
        }
        assign_skill_owners(&mut file_tracker, &resolved.files.iter().collect::<Vec<_>>());
        apply_refresh(&self.ui, &mut file_tracker, &self.workspace, ctx.template_version, &[], &reconcile.stale)?;
        reconcile.skips.print(&self.ui);

        self.ui.ok("Templates updated successfully");
        if options.agent.is_some()
        {
            self.ui.info("Single AGENTS.md + agent-specific files");
        }
        else
        {
            self.ui.info("Single AGENTS.md works with all agents");
        }

        Ok(())
    }

    /// Shows dry-run preview of files and directories
    ///
    /// # Arguments
    ///
    /// * `resolved` - AGENTS.md context, files and directories of this run
    /// * `skip_agents_md` - Whether AGENTS.md is customized and should be skipped
    /// * `options` - Update options containing force and dry_run settings
    /// * `preflight` - The planned action for every resolved file
    /// * `reconcile` - Skill copies that are no longer placed
    fn show_dry_run_files(
        &self, resolved: &ResolvedFiles, skip_agents_md: bool, options: &UpdateOptions, preflight: &PreflightPlan, reconcile: &RefreshPlan,
        main_sync: Option<&PartSync>
    )
    {
        let (ctx, files_to_copy, directories) = (&resolved.context, &resolved.files, &resolved.directories);
        self.ui.blank();
        self.ui.info("Files that would be created/modified:");

        if let Some(sync) = main_sync
        {
            agents_md::report_sync(&self.ui, sync, &ctx.target, &self.workspace, true);
            self.report_kept_sections(sync, &ctx.target);
        }
        else if skip_agents_md && options.force == false
        {
            self.ui.item(Mark::Skip, &format!("{} (skipped - not installed by slopctl)", ctx.target.display()));
        }
        else if ctx.target.exists()
        {
            self.ui.item(Mark::Overwrite, &format!("{} (would be overwritten)", ctx.target.display()));
        }
        else
        {
            self.ui.item(Mark::Create, &format!("{} (would be created)", ctx.target.display()));
        }

        for planned in &preflight.files
        {
            let entry = &files_to_copy[planned.index];
            let (icon, note) = match planned.kind
            {
                | PlannedFileActionKind::SkipModified => ("○".yellow().to_string(), "skipped - local modifications preserved"),
                | PlannedFileActionKind::SkipChangelog => ("○".yellow().to_string(), "skipped - changelog log preserved"),
                | PlannedFileActionKind::SkipUntracked => ("○".yellow().to_string(), "skipped - not installed by slopctl; use --force to replace it"),
                | PlannedFileActionKind::SkipSymlink => ("○".yellow().to_string(), "skipped - a symbolic link; slopctl never writes through it"),
                | PlannedFileActionKind::RefreshTracker => ("○".yellow().to_string(), "already installed, tracker would be refreshed"),
                | PlannedFileActionKind::Copy if entry.target.exists() == true => ("●".yellow().to_string(), "would be overwritten"),
                | PlannedFileActionKind::Copy => ("●".green().to_string(), "would be created")
            };
            self.ui.line(&format!("  {} {} ({})", icon, entry.target.display(), note));
        }
        for target in &reconcile.stale
        {
            self.ui.item(Mark::Delete, &format!("{} (would be removed - no longer placed)", target.display()));
        }
        reconcile.skips.print(&self.ui);

        if directories.is_empty() == false
        {
            self.ui.blank();
            self.ui.info("Directories that would be created:");
            for dir_path in directories
            {
                if dir_path.exists() == true
                {
                    self.ui.item(Mark::Skip, &format!("{} (exists)", dir_path.display()));
                }
                else
                {
                    self.ui.item(Mark::Create, &format!("{} (would be created)", dir_path.display()));
                }
            }
        }

        self.ui.dry_run_complete();
    }

    /// Prints the AGENTS.md parts a sync leaves alone
    fn report_kept_sections(&self, sync: &PartSync, target: &Path)
    {
        for line in agents_md::sync_skips(sync, target, &self.workspace)
        {
            self.ui.item(Mark::Skip, &line);
        }
    }

    /// Handles the main AGENTS.md template (merge fragments or copy as-is)
    ///
    /// Processes the main AGENTS.md template by either merging fragments into it
    /// or copying it directly. Records the installation in the file tracker.
    ///
    /// # Arguments
    ///
    /// * `ctx` - Main template context containing source, target, fragments, and template version
    /// * `options` - Update options containing mission, lang, and force settings
    /// * `skip_agents_md` - Whether AGENTS.md is customized and should be skipped
    /// * `file_tracker` - File tracker for recording installations
    ///
    /// # Errors
    ///
    /// Returns an error if file operations fail
    fn handle_main_template(
        &self, ctx: &TemplateContext, options: &UpdateOptions, skip_agents_md: bool, main_sync: Option<PartSync>, file_tracker: &mut FileTracker
    ) -> Result<()>
    {
        if crate::utils::is_symlink(&ctx.target) == true
        {
            // The user linked AGENTS.md to another file; writing would change that file (SPEC-49).
            file_tracker.add_owners(&ctx.target, &options.main_provenance());
            self.ui.item(Mark::Skip, &format!("{} (skipped - a symbolic link; slopctl never writes through it)", ctx.target.display().to_string().yellow()));
            return Ok(());
        }
        if skip_agents_md && options.force == false
        {
            // The kept file still records what this run installs, so a language or agent without
            // files of its own counts as installed (SPEC 10.1).
            file_tracker.add_owners(&ctx.target, &options.main_provenance());
            match main_sync
            {
                | Some(sync) =>
                {
                    return agents_md::apply_sync(file_tracker, &ctx.target, &sync).map(|()| {
                        agents_md::report_sync(&self.ui, &sync, &ctx.target, &self.workspace, false);
                        self.report_kept_sections(&sync, &ctx.target);
                    });
                }
                | None => self.ui.info("Skipping AGENTS.md (not installed by slopctl)")
            }
            return Ok(());
        }

        // Without fragments or a mission the template is installed as is, marker included.
        let content = if ctx.fragments.is_empty() == false || options.mission.is_some() == true
        {
            self.ui.info("Merging fragments into AGENTS.md");
            if options.mission.is_some() == true
            {
                self.ui.info("Using custom mission statement");
            }
            TemplateEngine::generate_fresh_main(ctx, options)?
        }
        else
        {
            fs::read_to_string(&ctx.source)?
        };
        write_file_with_mkdir(&ctx.target, &content)?;
        self.ui.item(Mark::Ok, &ctx.target.display().to_string().yellow().to_string());

        let sha = FileTracker::calculate_sha256_bytes(content.as_bytes());
        file_tracker.record(&ctx.target, sha, ctx.template_version, &options.main_provenance());
        file_tracker.set_parts(&ctx.target, parts::parse(&content).shas());

        Ok(())
    }

    /// Copies preflighted template files to targets
    ///
    /// Preflight validates all targets before this method is called, so execution
    /// can copy files and refresh tracker metadata without interactive prompts.
    ///
    /// # Arguments
    ///
    /// * `files_to_copy` - Resolved file entries
    /// * `preflight` - Validated file actions to execute
    /// * `file_tracker` - File tracker for recording installations
    /// * `template_version` - Template version for file tracking (0 for standalone skill installs)
    /// # Errors
    ///
    /// Returns an error if file operations fail
    fn copy_files_with_tracking(&self, files_to_copy: &[ResolvedFile], preflight: &PreflightPlan, file_tracker: &mut FileTracker, template_version: u32)
    -> Result<()>
    {
        self.ui.info("Copying templates to target directories");

        for planned in &preflight.files
        {
            let entry = &files_to_copy[planned.index];
            let source = &entry.source;
            let target = &entry.target;

            if planned.kind == PlannedFileActionKind::SkipModified
            {
                // Keep the user's version and the original tracker SHA, and record the new owners, so the
                // file counts as installed for them (decision with user, v27.0.0); 'slopctl diff' shows what changed.
                file_tracker.add_owners(target, &entry.provenance);
                self.ui.item(
                    Mark::Skip,
                    &format!("{} (skipped - local modifications preserved; 'slopctl diff' shows the template changes)", target.display().to_string().yellow())
                );
            }
            else if planned.kind == PlannedFileActionKind::SkipUntracked
            {
                // A skill file the user put where the placement wants a copy stays theirs (SPEC 10.2).
                self.ui.item(Mark::Skip, &format!("{} (skipped - not installed by slopctl; use --force to replace it)", target.display().to_string().yellow()));
            }
            else if planned.kind == PlannedFileActionKind::SkipSymlink
            {
                // The user linked this file, e.g. CLAUDE.md to AGENTS.md; writing would change the link's target (SPEC-49).
                self.ui.item(Mark::Skip, &format!("{} (skipped - a symbolic link; slopctl never writes through it)", target.display().to_string().yellow()));
            }
            else if planned.kind == PlannedFileActionKind::SkipChangelog
            {
                // Never write a changelog-marker file here; 'slopctl update' refreshes the
                // part above the marker without touching the user-owned log below it.
                self.ui.item(
                    Mark::Skip,
                    &format!("{} (skipped - changelog log preserved; 'slopctl update' refreshes the part above the marker)", target.display().to_string().yellow())
                );
            }
            else
            {
                if planned.kind == PlannedFileActionKind::Copy
                {
                    copy_file_with_mkdir(source, target)?;
                    self.ui.item(Mark::Ok, &target.display().to_string().yellow().to_string());
                }
                else
                {
                    self.ui.line(&format!("  {} {} (already installed)", "○".green(), target.display().to_string().yellow()));
                }

                // A tracker refresh keeps the recorded SHA of the installed content.
                let installed_sha = if planned.kind == PlannedFileActionKind::RefreshTracker
                {
                    file_tracker.get_metadata(target).map_or_else(|| planned.source_sha.clone(), |metadata| metadata.original_sha.clone())
                }
                else
                {
                    planned.source_sha.clone()
                };
                file_tracker.record(target, installed_sha, template_version, &entry.provenance);
            }
        }

        Ok(())
    }
}

#[cfg(test)] mod tests;
