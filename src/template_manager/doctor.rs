//! Doctor command - checks for stale or broken managed files in the workspace

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{TemplateManager, smart::SmartIssueKind};
use crate::{
    Result,
    agent_overlay::load_effective_catalogs,
    file_tracker::{FileStatus, FileTracker},
    template_engine::{self, normalize_path}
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
    OrphanedFile(Option<String>)
}

/// A single detected issue in the workspace
#[derive(Debug)]
struct DoctorIssue
{
    kind: IssueKind,
    path: PathBuf
}

impl TemplateManager
{
    /// Check workspace for stale or broken managed files
    ///
    /// Scans all FileTracker entries for the current workspace and reports three
    /// categories of issue: missing files (stale tracker entries), files with an
    /// unmerged template marker, and files modified since install (informational).
    /// When `smart` is true, also runs AI-assisted linting of AGENTS.md.
    ///
    /// # Arguments
    ///
    /// * `fix` - If true, automatically repair issues where safe to do so
    /// * `dry_run` - If true, show what would be done without applying any changes
    /// * `verbose` - If true, print every checked file and its check result
    /// * `smart` - If true, run AI-assisted linting of AGENTS.md after the standard checks
    ///
    /// # Errors
    ///
    /// Returns an error if the current directory or FileTracker cannot be read
    pub fn doctor(&self, fix: bool, dry_run: bool, verbose: bool, smart: bool) -> Result<()>
    {
        let workspace = &self.workspace;
        let _ = self.try_migrate_tracker(workspace, fix == true && dry_run == false);
        let mut tracker = FileTracker::new(workspace)?;

        let mut issues = Self::collect_issues(&tracker, workspace, verbose)?;
        issues.extend(self.collect_orphans(&tracker, workspace).into_iter().map(|(path, origin)| DoctorIssue { kind: IssueKind::OrphanedFile(origin), path }));

        if issues.is_empty() == true
        {
            println!("{} No issues found", "✓".green());
        }
        else
        {
            Self::report_issues(&issues, workspace);
            if fix == true
            {
                Self::fix_issues(&mut tracker, &issues, workspace, dry_run)?;
            }
            else
            {
                println!();
                println!("{} Run 'slopctl doctor --fix' to automatically fix issues", "→".blue());
            }
        }

        if smart == true
        {
            self.display_smart_analysis();
        }

        Ok(())
    }

    /// Prints every issue and a summary line per issue kind
    fn report_issues(issues: &[DoctorIssue], workspace: &Path)
    {
        println!("{}", "Issues found:".bold());
        println!();

        for issue in issues
        {
            let rel = issue.path.strip_prefix(workspace).unwrap_or(&issue.path);
            match &issue.kind
            {
                | IssueKind::MissingFile =>
                {
                    println!("  {} {} {} {}", "✗".red(), "Missing:".red(), rel.display().to_string().red(), "(tracked but deleted)".dimmed());
                }
                | IssueKind::UnmergedTemplate =>
                {
                    println!("  {} {} {} {}", "✗".red(), "Unmerged:".red(), rel.display().to_string().red(), "(template marker still present)".dimmed());
                }
                | IssueKind::ModifiedFile =>
                {
                    println!("  {} {} {} {}", "!".yellow(), "Modified:".yellow(), rel.display().to_string().yellow(), "(changed since install)".dimmed());
                }
                | IssueKind::OrphanedFile(origin) =>
                {
                    let note = match origin
                    {
                        | Some(origin) => format!("(from template system '{}', which is not configured here)", origin),
                        | None => "(no longer provided by the templates)".to_string()
                    };
                    println!("  {} {} {} {}", "!".yellow(), "Orphaned:".yellow(), rel.display().to_string().yellow(), note.dimmed());
                }
            }
        }

        let count = |kind: fn(&IssueKind) -> bool| issues.iter().filter(|issue| kind(&issue.kind) == true).count();
        let missing = count(|kind| matches!(kind, IssueKind::MissingFile));
        let unmerged = count(|kind| matches!(kind, IssueKind::UnmergedTemplate));
        let modified = count(|kind| matches!(kind, IssueKind::ModifiedFile));
        let orphaned = count(|kind| matches!(kind, IssueKind::OrphanedFile(_)));
        let summaries = [
            (missing, "✗".red().to_string(), format!("stale tracker entr{}", plural(missing, "y", "ies"))),
            (unmerged, "✗".red().to_string(), format!("file{} with unmerged template marker", plural(unmerged, "", "s"))),
            (modified, "!".yellow().to_string(), format!("modified file{} (no automatic fix available)", plural(modified, "", "s"))),
            (
                orphaned,
                "!".yellow().to_string(),
                format!("orphaned file{} (remove with 'slopctl remove --source <id>', '--lang' or '--agent', or delete manually)", plural(orphaned, "", "s"))
            )
        ];

        println!();
        for (count, icon, text) in summaries.iter().filter(|(count, ..)| *count > 0)
        {
            println!("  {} {} {}", icon, count, text);
        }
    }

    /// Prunes stale tracker entries and strips leftover template markers; a dry run only lists them
    ///
    /// # Errors
    ///
    /// Returns an error if the tracker cannot be saved or a file cannot be rewritten
    fn fix_issues(tracker: &mut FileTracker, issues: &[DoctorIssue], workspace: &Path, dry_run: bool) -> Result<()>
    {
        let rel = |issue: &DoctorIssue| issue.path.strip_prefix(workspace).unwrap_or(&issue.path).display().to_string().yellow().to_string();
        let missing: Vec<&DoctorIssue> = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::MissingFile)).collect();
        let unmerged: Vec<&DoctorIssue> = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::UnmergedTemplate)).collect();
        let modified = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::ModifiedFile)).count();

        println!();
        if dry_run == true
        {
            println!("{}", "Dry run - no changes applied:".bold());
            println!();
            for issue in &missing
            {
                println!("  {} Would prune stale tracker entry: {}", "→".blue(), rel(issue));
            }
            for issue in &unmerged
            {
                println!("  {} Would strip template marker from: {}", "→".blue(), rel(issue));
            }
        }
        else
        {
            println!("{}", "Applying fixes:".bold());
            println!();
            for issue in &missing
            {
                tracker.remove_entry(&issue.path);
                println!("  {} Pruned stale tracker entry: {}", "✓".green(), rel(issue));
            }
            // Saving the tracker and rewriting a file both fail only in a read-only workspace; they share one error path.
            tracker.save().and_then(|()| {
                unmerged.iter().try_for_each(|issue| {
                    Self::fix_unmerged_template(&issue.path).map(|()| println!("  {} Stripped template marker from: {}", "✓".green(), rel(issue)))
                })
            })?;
        }

        if modified > 0
        {
            println!("  {} Skipped {} modified file{} - run 'slopctl init --force' to overwrite", "!".yellow(), modified, plural(modified, "", "s"));
        }
        if dry_run == false && unmerged.is_empty() == false
        {
            println!();
            println!("{} Run 'slopctl init' to re-merge language sections into AGENTS.md", "→".blue());
        }
        Ok(())
    }

    /// Runs smart analysis and prints results in a dedicated section
    fn display_smart_analysis(&self)
    {
        println!();
        println!("{}", "Smart Analysis:".bold());
        println!();

        match self.smart_doctor()
        {
            | Ok(smart_issues) =>
            {
                if smart_issues.is_empty() == true
                {
                    println!("{} No issues detected by AI analysis", "✓".green());
                }
                else
                {
                    for issue in &smart_issues
                    {
                        match &issue.kind
                        {
                            | SmartIssueKind::Contradiction =>
                            {
                                println!("  {} {} {}", "!".red(), "Contradiction:    ".red(), issue.description.red());
                            }
                            | SmartIssueKind::StaleReference =>
                            {
                                println!("  {} {} {}", "!".yellow(), "Stale reference:  ".yellow(), issue.description.yellow());
                            }
                            | SmartIssueKind::UnclearInstruction =>
                            {
                                println!("  {} {} {}", "→".blue(), "Unclear:          ".blue(), issue.description.blue());
                            }
                        }
                    }
                }
            }
            | Err(e) =>
            {
                println!("{} Smart analysis failed: {}", "!".yellow(), e);
            }
        }
    }

    /// Collects tracked files that the current catalog no longer provides for this workspace
    ///
    /// A file becomes orphaned when its skill, language entry or template system leaves the
    /// catalog: `update` deliberately leaves such files alone and `remove` owns their cleanup, so
    /// doctor is where they surface. Main files are excluded (AGENTS.md is always provided). The
    /// check is skipped when no template cache exists or the catalog cannot be resolved.
    ///
    /// Each orphan carries its recorded template system id when that system is not part of the
    /// effective catalog, e.g. a teammate's private layer.
    pub(super) fn collect_orphans(&self, tracker: &FileTracker, workspace: &Path) -> Vec<(PathBuf, Option<String>)>
    {
        require!(self.has_global_templates() == true, Vec::new());

        let resolved = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), workspace)
            .and_then(|catalogs| self.resolve_workspace_sets(&catalogs, tracker, workspace, None, None, false, true).map(|sets| (catalogs, sets)));
        let (catalogs, sets) = match resolved
        {
            | Ok(resolved) => resolved,
            | Err(e) =>
            {
                println!("{} Skipping template catalog check: {}", "!".yellow(), e);
                return Vec::new();
            }
        };
        let provided: HashSet<PathBuf> = sets.iter().flat_map(|set| set.files.iter().map(|entry| normalize_path(&entry.target))).collect();

        let mut orphans: Vec<(PathBuf, Option<String>)> = tracker
            .get_entries()
            .into_iter()
            .filter(|(_, metadata)| metadata.category != "main")
            .map(|(rel_path, metadata)| (normalize_path(&workspace.join(rel_path)), metadata.origin.clone()))
            .filter(|(path, _)| path.exists() == true && provided.contains(path) == false)
            .map(|(path, origin)| (path, origin.filter(|id| catalogs.systems.contains(id) == false)))
            .collect();
        orphans.sort();
        orphans
    }

    /// Collect all issues from the FileTracker for the current workspace
    ///
    /// When `verbose` is true, prints each checked file and its check result
    /// as the scan progresses.
    fn collect_issues(tracker: &FileTracker, workspace: &Path, verbose: bool) -> Result<Vec<DoctorIssue>>
    {
        let mut issues: Vec<DoctorIssue> = Vec::new();
        let entries = tracker.get_entries();
        let verbose = verbose == true && entries.is_empty() == false;

        if verbose == true
        {
            println!("{}", "Checking workspace files:".bold());
            println!();
        }

        for (rel_path, metadata) in entries
        {
            let path = workspace.join(&rel_path);
            let status = tracker.check_modification(&path)?;
            // Only main files carry the template marker; one still present means merge never ran.
            let unmerged = matches!(status, FileStatus::Unmodified) == true && metadata.category == "main" && template_engine::is_file_customized(&path)? == false;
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
                println!("  {} {} {}", icon, label, rel_path.display());
            }
            issues.extend(kind.map(|kind| DoctorIssue { kind, path }));
        }

        if verbose == true
        {
            println!();
        }

        Ok(issues)
    }

    /// Strip the template marker comment from a file without altering other content
    ///
    /// After stripping, the file is considered "customized" by `is_file_customized`,
    /// so future `install` runs will prompt before overwriting it.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or written
    fn fix_unmerged_template(path: &Path) -> Result<()>
    {
        // The file was read moments ago to detect the marker; reading and writing share one error path.
        fs::read_to_string(path).and_then(|content| {
            let fixed = content.lines().filter(|line| *line != template_engine::TEMPLATE_MARKER).collect::<Vec<_>>().join("\n");
            fs::write(path, fixed + "\n")
        })?;
        Ok(())
    }
}

/// Picks the singular or plural ending for `count` items
fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str
{
    if count == 1
    {
        one
    }
    else
    {
        many
    }
}

#[cfg(test)] mod tests;
