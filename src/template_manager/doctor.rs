//! Doctor command - checks for stale or broken managed files in the workspace, and the AI-assisted `--smart` analysis of AGENTS.md

use std::{
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{
    Result,
    file_tracker::{FileStatus, FileTracker},
    llm::ChatMessage,
    template_engine::{self, AGENTS_MD},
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
    OrphanedFile(Option<String>)
}

impl IssueKind
{
    /// True for problems doctor can fix (missing files, leftover markers); the others are informational
    fn is_error(&self) -> bool
    {
        matches!(self, Self::MissingFile | Self::UnmergedTemplate)
    }

    /// Report label, e.g. `Missing:`
    fn label(&self) -> &'static str
    {
        match self
        {
            | Self::MissingFile => "Missing:",
            | Self::UnmergedTemplate => "Unmerged:",
            | Self::ModifiedFile => "Modified:",
            | Self::OrphanedFile(_) => "Orphaned:"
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
            | Self::OrphanedFile(None) => "(no longer provided by the templates)".to_string()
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
        let mut tracker = self.open_tracker(fix == true && dry_run == false)?;

        let mut issues = self.collect_issues(&tracker, workspace, verbose)?;
        issues.extend(self.collect_orphans(&tracker).into_iter().map(|(path, origin)| DoctorIssue { kind: IssueKind::OrphanedFile(origin), path }));

        if issues.is_empty() == true
        {
            self.ui.ok("No issues found");
        }
        else
        {
            self.report_issues(&issues, workspace);
            if fix == true
            {
                self.fix_issues(&mut tracker, &issues, workspace, dry_run)?;
            }
            else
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

    /// Prints every issue and a summary line per issue kind
    fn report_issues(&self, issues: &[DoctorIssue], workspace: &Path)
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

        let count = |kind: fn(&IssueKind) -> bool| issues.iter().filter(|issue| kind(&issue.kind) == true).count();
        let missing = count(|kind| matches!(kind, IssueKind::MissingFile));
        let unmerged = count(|kind| matches!(kind, IssueKind::UnmergedTemplate));
        let modified = count(|kind| matches!(kind, IssueKind::ModifiedFile));
        let orphaned = count(|kind| matches!(kind, IssueKind::OrphanedFile(_)));
        let summaries = [
            (missing, Mark::Fail, format!("stale tracker entr{}", plural(missing, "y", "ies"))),
            (unmerged, Mark::Fail, format!("file{} with unmerged template marker", plural(unmerged, "", "s"))),
            (modified, Mark::Warn, format!("modified file{} (no automatic fix available)", plural(modified, "", "s"))),
            (
                orphaned,
                Mark::Warn,
                format!("orphaned file{} (remove with 'slopctl remove --source <id>', '--lang' or '--agent', or delete manually)", plural(orphaned, "", "s"))
            )
        ];

        self.ui.blank();
        for (count, mark, text) in summaries.iter().filter(|(count, ..)| *count > 0)
        {
            self.ui.item(*mark, &format!("{} {}", count, text));
        }
    }

    /// Prunes stale tracker entries and strips leftover template markers; a dry run only lists them
    ///
    /// # Errors
    ///
    /// Returns an error if the tracker cannot be saved or a file cannot be rewritten
    fn fix_issues(&self, tracker: &mut FileTracker, issues: &[DoctorIssue], workspace: &Path, dry_run: bool) -> Result<()>
    {
        let rel = |issue: &DoctorIssue| display_path(&issue.path, workspace).yellow().to_string();
        let missing: Vec<&DoctorIssue> = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::MissingFile)).collect();
        let unmerged: Vec<&DoctorIssue> = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::UnmergedTemplate)).collect();
        let modified = issues.iter().filter(|issue| matches!(issue.kind, IssueKind::ModifiedFile)).count();

        self.ui.blank();
        if dry_run == true
        {
            self.ui.heading("Dry run - no changes applied:");
            self.ui.blank();
            for issue in &missing
            {
                self.ui.item(Mark::Info, &format!("Would prune stale tracker entry: {}", rel(issue)));
            }
            for issue in &unmerged
            {
                self.ui.item(Mark::Info, &format!("Would strip template marker from: {}", rel(issue)));
            }
        }
        else
        {
            self.ui.heading("Applying fixes:");
            self.ui.blank();
            for issue in &missing
            {
                tracker.remove_entry(&issue.path);
                self.ui.item(Mark::Ok, &format!("Pruned stale tracker entry: {}", rel(issue)));
            }
            // Saving the tracker and rewriting a file both fail only in a read-only workspace; they share one error path.
            tracker.save().and_then(|()| {
                unmerged.iter().try_for_each(|issue| {
                    Self::fix_unmerged_template(&issue.path).map(|()| self.ui.item(Mark::Ok, &format!("Stripped template marker from: {}", rel(issue))))
                })
            })?;
        }

        if modified > 0
        {
            self.ui.item(Mark::Warn, &format!("Skipped {} modified file{} - run 'slopctl init --force' to overwrite", modified, plural(modified, "", "s")));
        }
        if dry_run == false && unmerged.is_empty() == false
        {
            self.ui.blank();
            self.ui.info("Run 'slopctl init' to re-merge language sections into AGENTS.md");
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

    /// Collects tracked files that the current catalog no longer provides for this workspace
    ///
    /// A file becomes orphaned when its skill, language entry or template system leaves the
    /// catalog: `update` deliberately leaves such files alone and `remove` owns their cleanup, so
    /// doctor is where they surface. Main files are excluded (AGENTS.md is always provided). The
    /// check is skipped when no template cache exists or the catalog cannot be resolved.
    ///
    /// Each orphan carries its recorded template system id when that system is not part of the
    /// effective catalog, e.g. a teammate's private layer.
    pub(super) fn collect_orphans(&self, tracker: &FileTracker) -> Vec<(PathBuf, Option<String>)>
    {
        require!(self.has_global_templates() == true, Vec::new());

        let resolved = self.catalogs().and_then(|catalogs| self.resolve_workspace_sets(&catalogs, tracker, None, None, None).map(|sets| (catalogs, sets)));
        let (catalogs, sets) = match resolved
        {
            | Ok(resolved) => resolved,
            | Err(e) =>
            {
                self.ui.warn(&format!("Skipping template catalog check: {}", e));
                return Vec::new();
            }
        };
        let provided = super::scope::target_set(&sets);

        let mut orphans: Vec<(PathBuf, Option<String>)> = tracker
            .absolute_entries()
            .filter(|(_, metadata)| metadata.category != "main")
            .map(|(path, metadata)| (normalize_path(&path), metadata.origin.clone()))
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
                self.ui.line(&format!("  {} {} {}", icon, label, rel_path.display()));
            }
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

/// Parses the LLM JSON response into a list of SmartIssues
///
/// Extracts the JSON array from the response (tolerates surrounding prose),
/// deserializes each entry, and maps kind strings to `SmartIssueKind` variants.
/// Entries with unrecognized kinds or empty descriptions are silently skipped.
fn parse_smart_issues(response: &str) -> Result<Vec<SmartIssue>>
{
    let start = response.find('[').unwrap_or(0);
    let end = response.rfind(']').map(|i| i + 1).unwrap_or(response.len());
    let json_slice = &response[start..end];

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
        let client = self.llm_client()?;

        let workspace = &self.workspace;
        let tracker = self.open_tracker(false)?;

        // Find the installed AGENTS.md (category "main") or fall back to workspace root
        let agents_md_path = tracker.absolute_entries_by_category("main").next().map(|(path, _)| path).unwrap_or_else(|| workspace.join(AGENTS_MD));

        require!(agents_md_path.exists() == true, Err(anyhow::anyhow!("No AGENTS.md found in workspace. Run 'slopctl init' first.")));

        let content = fs::read_to_string(&agents_md_path)?;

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
        parse_smart_issues(&response.content)
    }
}

#[cfg(test)] mod tests;
