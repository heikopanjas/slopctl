//! `slopctl diff`: the template changes waiting for review, as plain unified diffs (SPEC-52)
//!
//! The output is meant to be handed over: to the user, or to the coding agent they already run,
//! which can apply what it wants and keep what it should. It is plain text without colors, so it
//! can be piped to a file or a prompt. Nothing is written and nothing is fetched.
//!
//! A file or AGENTS.md section the user edited is shown only while its template changed since the
//! SHA slopctl recorded for it: when slopctl wrote it, or when the user last ran `slopctl resolve`
//! (SPEC-53). With `all`, every difference `update --force` would write is shown.

use std::{
    fs,
    path::{Path, PathBuf}
};

use similar::TextDiff;

use super::{
    TemplateManager,
    agents_md::MainPlan,
    changelog::{self, HEAD_KEY},
    scope::candidates_of
};
use crate::{
    Result,
    decision::{self, PartAction, RefreshBucket},
    file_tracker::FileTracker,
    parts::{self, Document},
    template_engine::{self, MainFragment, ResolvedFile, ResolvedFiles, main_fragments, split_at_changelog},
    utils::{display_path, normalize_path}
};

/// Why `resolve` leaves a change alone: `update` takes the template itself
const UPDATE_TAKES_IT: &str = "unedited; 'slopctl update' takes the template";

/// Why `resolve` leaves a change alone: the file is the user's
const NOT_INSTALLED: &str = "not installed by slopctl; 'slopctl update --force' replaces it";

/// What `slopctl resolve` does with a change; set for the review view (`all` false), which `resolve` uses
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Resolution
{
    /// Nothing to record, for the reason given
    Skip(&'static str),
    /// Record the template's SHA as the one the edited file is based on
    File(String),
    /// Record the template's SHA for the edited or deleted part `.0` (an AGENTS.md section or a changelog header)
    Part(String, String),
    /// The catalog dropped the edited part `.0`: drop its fence lines and its record, so its text is the user's
    Unfence(String)
}

/// One target, or one part of AGENTS.md, whose workspace content differs from the template
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Change
{
    pub(super) target:     PathBuf,
    /// What the diff is about, e.g. `AGENTS.md (section 'rust-skills-hint.md')`
    pub(super) label:      String,
    /// The workspace content; empty when the target or part does not exist
    current:               String,
    /// The template content; empty when the template drops the part
    template:              String,
    pub(super) resolution: Resolution
}

/// Reads a file as text; invalid UTF-8 is replaced, so any file can be compared
fn read_text(path: &Path) -> Result<String>
{
    fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).replace("\r\n", "\n")).map_err(anyhow::Error::from)
}

/// Reads a target that may not exist yet; a missing one reads as empty
fn read_existing(path: &Path) -> Result<String>
{
    if path.exists() == true
    {
        read_text(path)
    }
    else
    {
        Ok(String::new())
    }
}

/// The change of one resolved file: the whole file, or only the header of a changelog file
///
/// The target is classified as `update` (or with `all`, `update --force`) would: only what it writes
/// or reports is shown.
fn file_change(tracker: &FileTracker, target: &Path, entry: &ResolvedFile, workspace: &Path, all: bool) -> Result<Vec<Change>>
{
    let label = display_path(target, workspace);
    let planned = if template_engine::is_changelog_protected(target) == true
    {
        changelog::plan_head(tracker, target, &entry.source, all).map(|head| match head.action
        {
            | PartAction::Refresh => Some((Resolution::Skip(UPDATE_TAKES_IT), true)),
            | PartAction::KeepEdited if tracker.get_metadata(target).is_some() == true => Some((Resolution::Part(HEAD_KEY.to_string(), head.template_sha), true)),
            | PartAction::KeepEdited => Some((Resolution::Skip(NOT_INSTALLED), true)),
            | _ => None
        })
    }
    else
    {
        FileTracker::calculate_sha256(&entry.source).and_then(|sha| {
            decision::inspect_target(tracker, target, &sha, &entry.provenance)
                .and_then(|state| decision::classify_refresh(&state, all).map_err(|conflict| anyhow::anyhow!(conflict.describe(target, &[]))))
                .map(|bucket| match bucket
                {
                    | RefreshBucket::Refresh => Some((Resolution::Skip(UPDATE_TAKES_IT), false)),
                    | RefreshBucket::SkipModified => Some((Resolution::File(sha), false)),
                    | RefreshBucket::SkipUntracked => Some((Resolution::Skip(NOT_INSTALLED), false)),
                    // Links are never shown and changelog files are planned above.
                    | RefreshBucket::UpToDate | RefreshBucket::Customized | RefreshBucket::SkipSymlink | RefreshBucket::SkipChangelog => None
                })
        })
    }?;
    let Some((resolution, head_only)) = planned
    else
    {
        return Ok(Vec::new());
    };
    read_text(&entry.source).and_then(|template| read_existing(target).map(|current| (current, template))).map(|(current, template)| {
        let change = if head_only == true
        {
            let head = |text: &str| split_at_changelog(text).map_or(text.to_string(), |(head, _)| head.to_string());
            Change {
                target: target.to_path_buf(),
                label: format!("{} (above the changelog marker)", label),
                current: head(&current),
                template: head(&template),
                resolution
            }
        }
        else
        {
            Change { target: target.to_path_buf(), label, current, template, resolution }
        };
        (change.current != change.template).then_some(change).into_iter().collect()
    })
}

/// What `resolve` does with a part of AGENTS.md a sync plans `action` for
fn part_resolution(action: PartAction, key: &str, fragment: Option<&MainFragment>, no_section: bool) -> Resolution
{
    match (action, fragment)
    {
        | (PartAction::KeepEdited | PartAction::LeaveDeleted, Some(fragment)) => Resolution::Part(key.to_string(), parts::body_sha(&fragment.text)),
        | (PartAction::KeepEdited, None) => Resolution::Unfence(key.to_string()),
        | (PartAction::KeepUnfenced, _) => Resolution::Skip("a copy without fence lines is in the file; delete it or put the fence lines around it"),
        | _ if no_section == true => Resolution::Skip("the file has no marker for its section"),
        | _ => Resolution::Skip(UPDATE_TAKES_IT)
    }
}

/// The changes to AGENTS.md: the whole file, or the parts of an edited one
///
/// A part whose fence is missing, or whose section marker is missing, is shown as all added, so the
/// reader sees the template text next to the copy they keep.
fn main_changes(plan: &MainPlan, target: &Path, fragments: &[MainFragment], workspace: &Path) -> Result<Vec<Change>>
{
    let label = display_path(target, workspace);
    match plan
    {
        | MainPlan::Write(fresh) => read_existing(target)
            .map(|current| vec![Change { target: target.to_path_buf(), label, current, template: fresh.replace("\r\n", "\n"), resolution: Resolution::Skip(UPDATE_TAKES_IT) }]),
        | MainPlan::Sync(sync) => read_text(target).map(|content| {
            let document = Document::new(&content);
            let fragment = |key: &str| fragments.iter().find(|fragment| fragment.key == key);
            let template = |key: &str| fragment(key).map(|fragment| format!("{}\n", fragment.text.trim())).unwrap_or_default();
            let current = |key: &str| document.parts.get(key).map(|part| part.body.clone()).unwrap_or_default();
            sync.actions
                .iter()
                .filter(|(_, action)| {
                    matches!(action, PartAction::Refresh | PartAction::Insert | PartAction::Remove | PartAction::KeepUnfenced | PartAction::KeepEdited | PartAction::LeaveDeleted) == true
                })
                .map(|(key, action)| {
                    let no_section = *action == PartAction::Insert && sync.no_section.iter().any(|(missing, _)| missing == key) == true;
                    let note = match action
                    {
                        | PartAction::KeepUnfenced => ", a copy without fence lines is in the file",
                        | _ if no_section == true => ", the file has no marker for its section",
                        | _ => ""
                    };
                    Change {
                        target:     target.to_path_buf(),
                        label:      format!("{} (section '{}'{})", label, key, note),
                        current:    current(key),
                        template:   template(key),
                        resolution: part_resolution(*action, key, fragment(key), no_section)
                    }
                })
                .collect()
        }),
        | MainPlan::UpToDate | MainPlan::Skip(_) => Ok(Vec::new())
    }
}

/// Formats one change as a unified diff from the workspace to the template
fn unified(change: &Change) -> String
{
    TextDiff::from_lines(&change.current, &change.template).unified_diff().context_radius(3).header(&format!("a/{}", change.label), &format!("b/{}", change.label)).to_string()
}

impl TemplateManager
{
    /// Shows the template changes waiting for review: what `update` writes, and the template changes
    /// to files and AGENTS.md sections the user edited since slopctl recorded them (SPEC-53)
    ///
    /// # Arguments
    ///
    /// * `paths` - Workspace paths to limit the output to; empty for the whole workspace
    /// * `name_only` - Print only what differs, one label per line
    /// * `all` - Show every difference `update --force` would write, edits whose template did not change included
    ///
    /// # Errors
    ///
    /// Returns an error if the template cache is missing, a path is not provided by the templates,
    /// or a file cannot be read
    pub fn diff(&self, paths: &[String], name_only: bool, all: bool) -> Result<()>
    {
        let (_, changes) = self.changes(paths, all, false)?;

        if changes.is_empty() == true
        {
            let message = if all == true
            {
                "No differences: the workspace matches the templates"
            }
            else
            {
                "No template changes to review; 'slopctl diff --all' also shows your own edits"
            };
            self.ui.ok(message);
        }
        for change in &changes
        {
            let text = if name_only == true
            {
                format!("{}\n", change.label)
            }
            else
            {
                unified(change)
            };
            self.ui.write(&text);
        }
        Ok(())
    }

    /// The tracker, opened after the catalogs, and every change of the workspace or of the selected `paths`
    ///
    /// # Errors
    ///
    /// Returns an error if the template cache is missing, a path is not provided by the templates,
    /// or a file cannot be read
    pub(super) fn changes(&self, paths: &[String], all: bool, apply_migration: bool) -> Result<(FileTracker, Vec<Change>)>
    {
        self.require_global_templates()
            .and_then(|()| self.catalogs())
            .and_then(|catalogs| self.open_tracker(apply_migration).map(|tracker| (catalogs, tracker)))
            .and_then(|(catalogs, tracker)| self.resolve_workspace_sets(&catalogs, &tracker, None, None, None).map(|sets| (sets, tracker)))
            .and_then(|(sets, tracker)| self.mission(None, true).map(|mission| (sets, tracker, mission)))
            .and_then(|(sets, tracker, mission)| self.collect_changes(&sets, &tracker, mission.as_deref(), paths, all).map(|changes| (tracker, changes)))
    }

    /// Every change of the workspace, or of the selected `paths`; symbolic links are never written, so never shown
    fn collect_changes(&self, sets: &[ResolvedFiles], tracker: &FileTracker, mission: Option<&str>, paths: &[String], all: bool) -> Result<Vec<Change>>
    {
        let workspace = &self.workspace;
        // The scope always has one pass at least, so the first set exists.
        let ctx = &sets[0].context;
        let candidates = candidates_of(sets)?;
        let selected: Vec<PathBuf> = paths.iter().map(|path| normalize_path(&workspace.join(path))).collect();
        let main_target = normalize_path(&ctx.target);
        let unknown: Vec<String> =
            paths.iter().zip(&selected).filter(|(_, path)| **path != main_target && candidates.contains_key(*path) == false).map(|(path, _)| format!("'{}'", path)).collect();
        require!(unknown.is_empty() == true, Err(anyhow::anyhow!("No template provides {}; 'slopctl status --verbose' lists the files slopctl manages", unknown.join(", "))));

        let wanted = |target: &Path| (selected.is_empty() == true || selected.iter().any(|path| path == target) == true) && crate::utils::is_symlink(target) == false;
        let main = wanted(&main_target).then(|| self.plan_main(ctx, tracker, mission, all).and_then(|plan| main_changes(&plan, &ctx.target, &main_fragments(ctx, mission), workspace)));
        let files = candidates.iter().filter(|(target, _)| wanted(target) == true).map(|(target, entry)| file_change(tracker, target, entry, workspace, all));
        Ok(main.into_iter().chain(files).collect::<Result<Vec<Vec<Change>>>>()?.into_iter().flatten().collect())
    }
}

#[cfg(test)] mod tests;
