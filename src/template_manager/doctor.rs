//! Doctor command - checks for stale or broken managed files in the workspace, and the AI-assisted `--smart` analysis of AGENTS.md

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{TemplateManager, scope::candidates_of};
use crate::{
    Result, agent_defaults,
    agent_overlay::EffectiveCatalogs,
    config::EffectiveConfig,
    file_tracker::{FileMetadata, FileStatus, FileTracker, Owner, Provenance},
    llm::ChatMessage,
    parts::{self, PartProblem},
    template_engine::{self, AGENTS_MD},
    template_layer::{self, SourceManifest},
    ui::Mark,
    utils::{display_path, normalize_path, plural}
};

/// Classification of a detected workspace issue
#[derive(Debug)]
enum IssueKind
{
    /// File is tracked by FileTracker but no longer exists on disk
    MissingFile,
    /// File exists but still contains the template marker (merge never ran)
    UnmergedTemplate,
    /// File exists but was modified by the user since installation (informational)
    ModifiedFile,
    /// File is tracked and present, but the current catalog no longer provides it (informational);
    /// carries the recorded template system when that system is not configured here
    OrphanedFile(Option<String>),
    /// An orphaned file that no language or agent owns, so no `remove` reaches it (informational)
    UnownedFile,
    /// Tracked at an absolute path outside the workspace by an older slopctl (informational)
    OutsideWorkspace,
    /// A file slopctl did not install sits at a target the catalog provides (informational)
    UntrackedFile,
    /// The catalog provides the file for owners its tracker entry does not record, so `remove
    /// --lang`/`--agent` would skip it; carries only the missing owners
    MissingOwners(Provenance),
    /// A fragment fence in AGENTS.md that does not form a complete fragment (informational; fixed by hand)
    BrokenFence(PartProblem)
}

impl IssueKind
{
    /// True for problems doctor can fix (missing files, leftover markers, missing owners); the others are informational
    fn is_error(&self) -> bool
    {
        matches!(self, Self::MissingFile | Self::UnmergedTemplate | Self::MissingOwners(_))
    }

    /// Report label, e.g. `Missing:`
    fn label(&self) -> &'static str
    {
        match self
        {
            | Self::MissingFile => "Missing:",
            | Self::UnmergedTemplate => "Unmerged:",
            | Self::ModifiedFile => "Modified:",
            | Self::OrphanedFile(_) => "Orphaned:",
            | Self::UnownedFile => "Unowned:",
            | Self::OutsideWorkspace => "Outside:",
            | Self::UntrackedFile => "Untracked:",
            | Self::MissingOwners(_) => "Owners:",
            | Self::BrokenFence(_) => "Fence:"
        }
    }

    /// Explanation after the path, e.g. `(tracked but deleted)`
    fn note(&self) -> String
    {
        match self
        {
            | Self::MissingFile => "(tracked but deleted)".to_string(),
            | Self::UnmergedTemplate => "(template marker still present)".to_string(),
            | Self::ModifiedFile => "(changed since install)".to_string(),
            | Self::OrphanedFile(Some(origin)) => format!("(from template system '{}', which is not configured here)", origin),
            | Self::OrphanedFile(None) => "(no longer provided by the templates)".to_string(),
            | Self::UnownedFile => "(no longer provided, and no language or agent owns it; delete it manually)".to_string(),
            | Self::OutsideWorkspace => "(tracked outside the workspace by an older slopctl; it is refreshed but never deleted)".to_string(),
            | Self::UntrackedFile => "(not installed by slopctl; 'slopctl diff' shows how it differs, 'slopctl update --force' replaces it)".to_string(),
            | Self::MissingOwners(missing) =>
            {
                let names: Vec<String> =
                    missing.lang.iter().map(|name| format!("language '{}'", name)).chain(missing.agent.iter().map(|name| format!("agent '{}'", name))).collect();
                format!("(its tracker entry does not record {} as {}, so 'slopctl remove' would skip it)", names.join(", "), plural(names.len(), "an owner", "owners"))
            }
            | Self::BrokenFence(problem) => format!("({})", problem.describe())
        }
    }
}

/// A single detected issue in the workspace
#[derive(Debug)]
struct DoctorIssue
{
    kind: IssueKind,
    path: PathBuf
}

/// What the current catalog provides for this workspace, resolved once per doctor run
pub(super) struct CatalogView
{
    catalogs: EffectiveCatalogs,
    /// Every provided target with its cached source and provenance
    provided: BTreeMap<PathBuf, (PathBuf, Provenance)>
}

/// How `doctor --fix` handles a missing file
enum MissingFix<'a>
{
    /// Copy it back from the template cache
    Restore(&'a (PathBuf, Provenance)),
    /// The catalog no longer provides it: drop the tracker entry
    Prune,
    /// AGENTS.md: `merge` recreates it
    Merge,
    /// A dangling symbolic link: never written through (SPEC-49)
    Linked,
    /// The catalog could not be resolved: keep the entry
    Keep
}

impl TemplateManager
{
    /// Check workspace for stale or broken managed files
    ///
    /// Scans all FileTracker entries for the current workspace and reports missing files, files
    /// with an unmerged template marker, and files modified since install (informational). With
    /// a template cache, it also reports orphaned files, untracked files at catalog targets,
    /// installed languages or agents the catalog lost, agents detected but not installed, and
    /// provided files whose tracker entry lacks an owner the catalog provides them for;
    /// configured layers that are not fetched and a backed-up tracker are reported too.
    /// When `smart` is true, also runs AI-assisted linting of AGENTS.md.
    ///
    /// # Arguments
    ///
    /// * `fix` - If true, restore missing files, strip leftover markers and record missing owners
    /// * `dry_run` - If true, show what `fix` would do without applying any changes
    /// * `verbose` - If true, print every checked file and its check result
    /// * `smart` - If true, run AI-assisted linting of AGENTS.md after the standard checks
    ///
    /// # Errors
    ///
    /// Returns an error if the current directory or FileTracker cannot be read
    pub fn doctor(&self, fix: bool, dry_run: bool, verbose: bool, smart: bool) -> Result<()>
    {
        let workspace = &self.workspace;
        let mut tracker = self.open_tracker(fix == true && dry_run == false)?;
        let view = self.catalog_view(&tracker);

        let mut issues = self.collect_issues(&tracker, workspace, verbose)?;
        issues.extend(view.iter().flat_map(|view| collect_catalog_issues(&tracker, view)));
        let notices = self.collect_notices(&tracker, view.as_ref());

        if issues.is_empty() == true && notices.is_empty() == true
        {
            self.ui.ok("No issues found");
        }
        else
        {
            self.report_issues(&issues, &notices, workspace);
            if fix == true
            {
                self.fix_issues(&mut tracker, &issues, view.as_ref(), dry_run)?;
            }
            else if issues.iter().any(|issue| issue.kind.is_error() == true) == true
            {
                self.ui.blank();
                self.ui.info("Run 'slopctl doctor --fix' to automatically fix issues");
            }
        }

        if smart == true
        {
            self.display_smart_analysis();
        }

        Ok(())
    }

    /// Prints every issue and notice and a summary line per issue kind
    fn report_issues(&self, issues: &[DoctorIssue], notices: &[String], workspace: &Path)
    {
        self.ui.heading("Issues found:");
        self.ui.blank();

        for issue in issues
        {
            let kind = &issue.kind;
            let (mark, label, rel) = if kind.is_error() == true
            {
                (Mark::Fail, kind.label().red().to_string(), display_path(&issue.path, workspace).red().to_string())
            }
            else
            {
                (Mark::Warn, kind.label().yellow().to_string(), display_path(&issue.path, workspace).yellow().to_string())
            };
            self.ui.item(mark, &format!("{} {} {}", label, rel, kind.note().dimmed()));
        }
        for notice in notices
        {
            self.ui.item(Mark::Warn, notice);
        }

        let count = |kind: fn(&IssueKind) -> bool| issues.iter().filter(|issue| kind(&issue.kind) == true).count();
        let missing = count(|kind| matches!(kind, IssueKind::MissingFile));
        let unmerged = count(|kind| matches!(kind, IssueKind::UnmergedTemplate));
        let modified = count(|kind| matches!(kind, IssueKind::ModifiedFile));
        let orphaned = count(|kind| matches!(kind, IssueKind::OrphanedFile(_)));
        let unrecorded = count(|kind| matches!(kind, IssueKind::MissingOwners(_)));
        let fences = count(|kind| matches!(kind, IssueKind::BrokenFence(_)));
        let summaries = [
            (missing, Mark::Fail, format!("missing file{}", plural(missing, "", "s"))),
            (unmerged, Mark::Fail, format!("file{} with unmerged template marker", plural(unmerged, "", "s"))),
            (unrecorded, Mark::Fail, format!("file{} with unrecorded owners", plural(unrecorded, "", "s"))),
            (modified, Mark::Warn, format!("modified file{} (no automatic fix available)", plural(modified, "", "s"))),
            (
                orphaned,
                Mark::Warn,
                format!("orphaned file{} (remove with 'slopctl remove --source <id>', '--lang' or '--agent', or delete manually)", plural(orphaned, "", "s"))
            ),
            (fences, Mark::Warn, format!("broken fragment fence{} (no automatic fix available; repair the fence lines by hand)", plural(fences, "", "s")))
        ];

        self.ui.blank();
        for (count, mark, text) in summaries.iter().filter(|(count, ..)| *count > 0)
        {
            self.ui.item(*mark, &format!("{} {}", count, text));
        }
    }

    /// Restores missing files, prunes the entries the catalog no longer provides, records missing owners and strips leftover template markers
    ///
    /// A dry run only lists what would happen. Files are restored from the template cache and the
    /// stripped files' new SHA is recorded, so the tracker matches the disk; it is saved even when
    /// a step fails (SPEC-14).
    ///
    /// # Errors
    ///
    /// Returns an error if a file cannot be restored or rewritten, or the tracker cannot be saved
    fn fix_issues(&self, tracker: &mut FileTracker, issues: &[DoctorIssue], view: Option<&CatalogView>, dry_run: bool) -> Result<()>
    {
        let workspace = &self.workspace;
        let rel = |path: &Path| display_path(path, workspace).yellow().to_string();
        let missing: Vec<(&Path, MissingFix)> = issues
            .iter()
            .filter(|issue| matches!(issue.kind, IssueKind::MissingFile))
            .map(|issue| (issue.path.as_path(), plan_missing(tracker, &issue.path, view)))
            .collect();
        let unmerged: Vec<&Path> = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::UnmergedTemplate)).map(|issue| issue.path.as_path()).collect();
        let owners: Vec<(&Path, &Provenance)> = issues
            .iter()
            .filter_map(|issue| match &issue.kind
            {
                | IssueKind::MissingOwners(missing) => Some((issue.path.as_path(), missing)),
                | _ => None
            })
            .collect();
        let modified = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::ModifiedFile)).count();

        self.ui.blank();
        if dry_run == true
        {
            self.ui.heading("Dry run - no changes applied:");
            self.ui.blank();
            for (path, fix) in &missing
            {
                let action = match fix
                {
                    | MissingFix::Restore(_) => "Would restore from the template cache",
                    | MissingFix::Prune => "Would prune tracker entry (no longer provided)",
                    | MissingFix::Merge => "Would leave for 'slopctl update'",
                    | MissingFix::Linked => "Would leave the symbolic link alone",
                    | MissingFix::Keep => "Would keep tracker entry (catalog unavailable)"
                };
                self.ui.item(Mark::Info, &format!("{}: {}", action, rel(path)));
            }
            for (path, _) in &owners
            {
                self.ui.item(Mark::Info, &format!("Would record the missing owners of: {}", rel(path)));
            }
            for path in &unmerged
            {
                self.ui.item(Mark::Info, &format!("Would strip template marker from: {}", rel(path)));
            }
        }
        else
        {
            self.ui.heading("Applying fixes:");
            self.ui.blank();
            let version = view.map_or(0, |view| view.catalogs.templates.version);
            let applied = self.apply_fixes(tracker, &missing, &owners, &unmerged, version);
            let saved = tracker.save();
            applied.and(saved)?;
        }

        if modified > 0
        {
            self.ui.item(Mark::Warn, &format!("Skipped {} modified file{} - run 'slopctl update --force' to overwrite", modified, plural(modified, "", "s")));
        }
        if unmerged.is_empty() == false || missing.iter().any(|(_, fix)| matches!(fix, MissingFix::Merge)) == true
        {
            self.ui.blank();
            self.ui.info("Run 'slopctl update' to assemble AGENTS.md from the installed templates");
        }
        Ok(())
    }

    /// Applies the planned fixes to the disk and the tracker; stops at the first failure
    fn apply_fixes(&self, tracker: &mut FileTracker, missing: &[(&Path, MissingFix)], owners: &[(&Path, &Provenance)], unmerged: &[&Path], version: u32)
    -> Result<()>
    {
        let rel = |path: &Path| display_path(path, &self.workspace).yellow().to_string();
        for (path, fix) in missing
        {
            match fix
            {
                | MissingFix::Restore((source, provenance)) =>
                {
                    let sha = crate::utils::copy_file_with_mkdir(source, path).and_then(|()| FileTracker::calculate_sha256(path))?;
                    tracker.record(path, sha, None, version, provenance);
                    self.ui.item(Mark::Ok, &format!("Restored: {}", rel(path)));
                }
                | MissingFix::Prune =>
                {
                    tracker.remove_entry(path);
                    self.ui.item(Mark::Ok, &format!("Pruned tracker entry (no longer provided): {}", rel(path)));
                }
                | MissingFix::Merge | MissingFix::Linked | MissingFix::Keep => self.ui.item(Mark::Warn, &format!("Kept tracker entry: {}", rel(path)))
            }
        }
        for (path, missing) in owners
        {
            tracker.add_owners(path, missing);
            self.ui.item(Mark::Ok, &format!("Recorded the missing owners of: {}", rel(path)));
        }
        for path in unmerged
        {
            tracker.set_installed_sha(path, Self::fix_unmerged_template(path)?);
            self.ui.item(Mark::Ok, &format!("Stripped template marker from: {}", rel(path)));
        }
        Ok(())
    }

    /// Runs smart analysis and prints results in a dedicated section
    fn display_smart_analysis(&self)
    {
        self.ui.blank();
        self.ui.heading("Smart Analysis:");
        self.ui.blank();

        match self.smart_doctor()
        {
            | Ok(smart_issues) =>
            {
                if smart_issues.is_empty() == true
                {
                    self.ui.ok("No issues detected by AI analysis");
                }
                else
                {
                    for issue in &smart_issues
                    {
                        self.ui.line(&issue.kind.report_line(&issue.description));
                    }
                }
            }
            | Err(e) =>
            {
                self.ui.warn(&format!("Smart analysis failed: {}", e));
            }
        }
    }

    /// Resolves what the current catalog provides for this workspace
    ///
    /// `None` when no template cache exists or the catalog cannot be resolved; the catalog checks
    /// are then skipped and missing files are kept.
    pub(super) fn catalog_view(&self, tracker: &FileTracker) -> Option<CatalogView>
    {
        require!(self.has_global_templates() == true, None);

        // Loading, resolving and a duplicate target all skip the check; they share one error path.
        let resolved = self.catalogs().and_then(|catalogs| {
            self.resolve_workspace_sets(&catalogs, tracker, None, None, None)
                .and_then(|sets| {
                    candidates_of(&sets)
                        .map(|candidates| candidates.into_iter().map(|(target, entry)| (target, (entry.source.clone(), entry.provenance.clone()))).collect())
                })
                .map(|provided| CatalogView { catalogs, provided })
        });
        resolved.inspect_err(|e| self.ui.warn(&format!("Skipping template catalog check: {}", e))).ok()
    }

    /// Workspace-level findings that are not about one tracked file
    ///
    /// A backed-up unreadable tracker, configured layers that are not fetched or were fetched from
    /// another source, and, with a catalog, installed languages or agents it no longer has and
    /// agents whose marker directory exists but that are not installed.
    fn collect_notices(&self, tracker: &FileTracker, view: Option<&CatalogView>) -> Vec<String>
    {
        let workspace = &self.workspace;
        let mut notices: Vec<String> = Vec::new();

        let backup = FileTracker::backup_path(workspace);
        if backup.exists() == true
        {
            notices.push(format!("Backup: {} (an unreadable tracker was set aside; review it and delete it)", display_path(&backup, workspace).yellow()));
        }

        match EffectiveConfig::configured_layers(self.global_dir.as_deref(), workspace)
        {
            | Ok(layers) =>
            {
                for (spec, _) in layers
                {
                    let manifest = SourceManifest::read(&template_layer::layer_cache_dir(&self.config_dir, &spec.id)).ok().flatten();
                    let state = match manifest
                    {
                        | None => Some("is not fetched"),
                        | Some(manifest) if manifest.matches(&spec) == false => Some("was fetched from another source"),
                        | Some(_) => None
                    };
                    notices.extend(state.map(|state| format!("Template layer '{}' {}; run 'slopctl templates --update'", spec.id.yellow(), state)));
                }
            }
            | Err(e) => notices.push(format!("Template layers cannot be checked: {}", e))
        }

        if let Some(view) = view
        {
            let config = &view.catalogs.templates;
            let installed_agents = tracker.get_installed_agents();
            for lang in tracker.get_installed_languages().into_iter().filter(|lang| config.languages.contains_key(lang) == false)
            {
                notices.push(format!(
                    "Language '{}' is installed, but the catalog no longer has it; 'slopctl remove --lang {}' removes its files",
                    lang.yellow(),
                    lang
                ));
            }
            for agent in installed_agents.iter().filter(|agent| config.agents.contains_key(*agent) == false)
            {
                notices.push(format!(
                    "Agent '{}' is installed, but the catalog no longer has it; 'slopctl remove --agent {}' removes its files",
                    agent.yellow(),
                    agent
                ));
            }
            for agent in
                agent_defaults::detect_agents_by_markers(&view.catalogs.agents, workspace).into_iter().filter(|agent| installed_agents.contains(agent) == false)
            {
                notices.push(format!("Agent '{}' is detected but not installed; 'slopctl init --agent {}' installs it", agent.yellow(), agent));
            }
        }
        notices
    }

    /// Collect all issues from the FileTracker for the current workspace
    ///
    /// When `verbose` is true, prints each checked file and its check result
    /// as the scan progresses.
    fn collect_issues(&self, tracker: &FileTracker, workspace: &Path, verbose: bool) -> Result<Vec<DoctorIssue>>
    {
        let mut issues: Vec<DoctorIssue> = Vec::new();
        let entries = tracker.get_entries();
        let verbose = verbose == true && entries.is_empty() == false;

        if verbose == true
        {
            self.ui.heading("Checking workspace files:");
            self.ui.blank();
        }

        for (rel_path, metadata) in entries
        {
            let path = workspace.join(&rel_path);
            let status = tracker.check_modification(&path)?;
            // Only main files carry the template marker and fragment fences; they are read once for both.
            let main_content = (metadata.category == "main" && matches!(status, FileStatus::Deleted) == false).then(|| fs::read_to_string(&path)).transpose()?;
            // A template marker still present means merge never ran.
            let unmerged = matches!(status, FileStatus::Unmodified) == true && main_content.as_deref().is_some_and(template_engine::has_template_marker) == true;
            let (icon, label, kind) = match status
            {
                | FileStatus::Deleted => ("✗".red().to_string(), "Missing: ", Some(IssueKind::MissingFile)),
                // Main files and changelog-marker files are expected to diverge from their template (user-owned content).
                | FileStatus::Modified if metadata.category == "main" || template_engine::file_contains_changelog_marker(&path) == true =>
                    ("✓".green().to_string(), "OK:      ", None),
                | FileStatus::Modified => ("!".yellow().to_string(), "Modified:", Some(IssueKind::ModifiedFile)),
                | FileStatus::Unmodified if unmerged == true => ("✗".red().to_string(), "Unmerged:", Some(IssueKind::UnmergedTemplate)),
                // Merged content is expected to differ from its template.
                | FileStatus::Merged => ("✓".green().to_string(), "Merged:  ", None),
                // `get_entries` lists tracked files only, so `NotTracked` cannot occur here.
                | FileStatus::Unmodified | FileStatus::NotTracked => ("✓".green().to_string(), "OK:      ", None)
            };
            if verbose == true
            {
                self.ui.line(&format!("  {} {} {}", icon, label, rel_path.display()));
            }
            // A key that is an absolute path was installed outside the workspace (SPEC-25).
            let outside = rel_path.is_absolute() == true && matches!(status, FileStatus::Deleted) == false;
            issues.extend(outside.then(|| DoctorIssue { kind: IssueKind::OutsideWorkspace, path: path.clone() }));
            issues.extend(
                main_content
                    .iter()
                    .flat_map(|content| parts::parse(content).problems)
                    .map(|problem| DoctorIssue { kind: IssueKind::BrokenFence(problem), path: path.clone() })
            );
            issues.extend(kind.map(|kind| DoctorIssue { kind, path }));
        }

        if verbose == true
        {
            self.ui.blank();
        }

        Ok(issues)
    }

    /// Strip the template marker comment from a file without altering other content
    ///
    /// Line endings are kept. Returns the SHA-256 of the rewritten file, which the caller records
    /// so the tracker still sees the file as installed by slopctl; `merge` then assembles it.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or written
    fn fix_unmerged_template(path: &Path) -> Result<String>
    {
        // The file was read moments ago to detect the marker; reading and writing share one error path.
        let fixed = fs::read_to_string(path).and_then(|content| {
            let fixed: String = content.split_inclusive('\n').filter(|line| line.trim() != template_engine::TEMPLATE_MARKER).collect();
            fs::write(path, &fixed).map(|()| fixed)
        })?;
        Ok(FileTracker::calculate_sha256_bytes(fixed.as_bytes()))
    }
}

/// How `doctor --fix` handles one missing file
///
/// AGENTS.md is left to `merge`. Other files are restored when the catalog provides them and
/// pruned when it does not; without a resolved catalog the entry is kept (SPEC-44).
fn plan_missing<'a>(tracker: &FileTracker, path: &Path, view: Option<&'a CatalogView>) -> MissingFix<'a>
{
    let main = tracker.get_metadata(path).is_some_and(|metadata| metadata.category == "main");
    match view
    {
        | _ if main == true => MissingFix::Merge,
        | _ if crate::utils::is_symlink(path) == true => MissingFix::Linked,
        | None => MissingFix::Keep,
        | Some(view) => view.provided.get(&normalize_path(path)).map_or(MissingFix::Prune, MissingFix::Restore)
    }
}

/// Issues that need the catalog: orphaned and unowned files, missing owners, and untracked files at provided targets
///
/// A file becomes orphaned when its skill, language entry or template system leaves the catalog:
/// `update` deliberately leaves such files alone and `remove` owns their cleanup, so doctor is
/// where they surface. Main files are excluded (AGENTS.md is always provided). An orphan carries
/// its recorded template system id when that system is not part of the effective catalog, e.g. a
/// teammate's private layer; one without owners is unowned, since no `remove` reaches it.
/// A provided file whose entry lacks an owner the catalog provides it for is reported too, since
/// `update` never records owners for a file that is up to date. Skill copies are left out:
/// `update` replaces their owners with the placement's (SPEC 10.2).
fn collect_catalog_issues(tracker: &FileTracker, view: &CatalogView) -> Vec<DoctorIssue>
{
    let mut issues: Vec<DoctorIssue> = tracker
        .absolute_entries()
        .filter(|(_, metadata)| metadata.category != "main")
        .map(|(path, metadata)| (normalize_path(&path), metadata))
        .filter(|(path, _)| path.exists() == true)
        .filter_map(|(path, metadata)| {
            let kind = match view.provided.get(&path)
            {
                | None if metadata.is_unreferenced() == true => Some(IssueKind::UnownedFile),
                | None => Some(IssueKind::OrphanedFile(metadata.origin.clone().filter(|id| view.catalogs.systems.contains(id) == false))),
                | Some((_, provenance)) if metadata.category != "skill" => missing_owners(metadata, provenance).map(IssueKind::MissingOwners),
                | Some(_) => None
            };
            kind.map(|kind| DoctorIssue { kind, path })
        })
        .collect();
    issues.sort_by(|a, b| a.path.cmp(&b.path));
    issues.extend(
        view.provided
            .keys()
            .filter(|target| target.is_file() == true && tracker.get_metadata(target).is_none() == true)
            .map(|target| DoctorIssue { kind: IssueKind::UntrackedFile, path: target.clone() })
    );
    issues
}

/// The owners `provenance` names that `metadata` does not record; `None` when it records them all
fn missing_owners(metadata: &FileMetadata, provenance: &Provenance) -> Option<Provenance>
{
    let missing_of = |kind: Owner| -> Vec<String> { provenance.owners(kind).iter().filter(|owner| metadata.has_owner(kind, owner) == false).cloned().collect() };
    let missing = Provenance { lang: missing_of(Owner::Lang), agent: missing_of(Owner::Agent), ..Provenance::default() };
    (missing != Provenance::default()).then_some(missing)
}

/// Kind of issue detected by the smart doctor analysis
#[derive(Debug)]
pub enum SmartIssueKind
{
    /// Two or more instructions that directly conflict with each other
    Contradiction,
    /// A reference to a tool, version, or URL that may be outdated
    StaleReference,
    /// An instruction that is ambiguous or difficult to follow correctly
    UnclearInstruction
}

impl SmartIssueKind
{
    /// The indented report line for an issue of this kind with `description`
    pub fn report_line(&self, description: &str) -> String
    {
        match self
        {
            | Self::Contradiction => format!("  {} {} {}", "!".red(), "Contradiction:    ".red(), description.red()),
            | Self::StaleReference => format!("  {} {} {}", Mark::Warn.render(), "Stale reference:  ".yellow(), description.yellow()),
            | Self::UnclearInstruction => format!("  {} {} {}", Mark::Info.render(), "Unclear:          ".blue(), description.blue())
        }
    }
}

/// An issue detected by AI-assisted linting of instruction files
#[derive(Debug)]
pub struct SmartIssue
{
    pub kind:        SmartIssueKind,
    pub description: String
}

/// The JSON array of issues in an LLM reply
///
/// A fenced ```json block wins; otherwise the first complete top-level array whose elements are all
/// objects, so a bracket in leading prose (e.g. `[1]`) no longer breaks the reply (SPEC-45).
fn extract_issue_array(response: &str) -> Option<&str>
{
    if let Some((_, fenced)) = response.split_once("```json") &&
        let Some((body, _)) = fenced.split_once("```")
    {
        return Some(body.trim());
    }
    response.match_indices('[').find_map(|(start, _)| {
        let mut stream = serde_json::Deserializer::from_str(&response[start..]).into_iter::<serde_json::Value>();
        match stream.next()
        {
            | Some(Ok(serde_json::Value::Array(items))) if items.iter().all(serde_json::Value::is_object) == true =>
                Some(&response[start..start + stream.byte_offset()]),
            | _ => None
        }
    })
}

/// Parses the LLM JSON response into a list of SmartIssues
///
/// Takes the issue array out of the reply (see [`extract_issue_array`]), deserializes each entry,
/// and maps kind strings to `SmartIssueKind` variants. Entries with unrecognized kinds or empty
/// descriptions are skipped.
fn parse_smart_issues(response: &str) -> Result<Vec<SmartIssue>>
{
    let json_slice = extract_issue_array(response).ok_or_else(|| anyhow::anyhow!("The AI reply contains no JSON array of issues"))?;
    let raw: Vec<serde_json::Value> = serde_json::from_str(json_slice).map_err(|e| anyhow::anyhow!("Failed to parse smart issues JSON: {}", e))?;

    let mut issues: Vec<SmartIssue> = Vec::new();
    for item in raw
    {
        let kind_str = item["kind"].as_str().unwrap_or("").to_lowercase();
        let description = item["description"].as_str().unwrap_or("").to_string();

        let kind = match kind_str.as_str()
        {
            | "contradiction" => SmartIssueKind::Contradiction,
            | "stale_reference" => SmartIssueKind::StaleReference,
            | "unclear_instruction" => SmartIssueKind::UnclearInstruction,
            | _ => continue
        };

        if description.is_empty() == false
        {
            issues.push(SmartIssue { kind, description });
        }
    }

    Ok(issues)
}

impl TemplateManager
{
    /// Runs AI-assisted linting on the installed AGENTS.md
    ///
    /// Finds the installed AGENTS.md for the current workspace, reads its content,
    /// and asks the LLM to identify contradictions, stale references, and unclear
    /// instructions. Returns a list of detected issues.
    ///
    /// Provider and model are resolved from config (`merge.provider`/`merge.model`)
    /// or auto-detected from environment API keys.
    ///
    /// # Errors
    ///
    /// Returns an error if provider resolution, file reading, or the LLM call fails
    pub fn smart_doctor(&self) -> Result<Vec<SmartIssue>>
    {
        let workspace = &self.workspace;
        let tracker = self.open_tracker(false)?;

        // The installed AGENTS.md (category "main", first in the sorted tracker) or the workspace's.
        // It is checked before the provider is set up, so a missing file is the error (SPEC-45).
        let agents_md_path = tracker.absolute_entries_by_category("main").next().map(|(path, _)| path).unwrap_or_else(|| workspace.join(AGENTS_MD));
        if agents_md_path.exists() == false
        {
            return Err(anyhow::anyhow!("No AGENTS.md found in workspace. Run 'slopctl init' first."));
        }
        let content = fs::read_to_string(&agents_md_path)?;
        let client = self.llm_client()?;

        self.ui.info("Analyzing AGENTS.md with AI...");

        let messages = vec![
            ChatMessage::system(
                "You are a technical editor reviewing an AI coding assistant instruction file (AGENTS.md). Identify issues in exactly three categories: \
                 \"contradiction\" (two or more instructions that directly conflict), \"stale_reference\" (a tool name, version number, or URL that appears \
                 outdated), \"unclear_instruction\" (an instruction that is ambiguous or interpretable in multiple ways). Respond with a JSON array only — no other \
                 text. Each element must have exactly two string fields: \"kind\" (one of: contradiction, stale_reference, unclear_instruction) and \"description\" \
                 (a short explanation under 120 characters). If no issues are found, respond with an empty array: []"
            ),
            ChatMessage::user(format!("Review this AGENTS.md for issues:\n\n{}", content)),
        ];

        let response = client.chat(&messages)?;
        if response.is_truncated() == true
        {
            return Err(anyhow::anyhow!("The AI analysis was cut off at the token limit; its result is incomplete"));
        }
        parse_smart_issues(&response.content)
    }
}

#[cfg(test)] pub(super) mod tests;
