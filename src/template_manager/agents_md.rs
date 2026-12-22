//! Keeps the parts of AGENTS.md in sync with the catalog without writing the user's text (SPEC-52)
//!
//! An unedited AGENTS.md is regenerated whole. In an edited one only the fenced parts slopctl wrote
//! change: [`plan_sync`] decides per part with [`decision::plan_part`] and edits the lines of those
//! parts; every other byte of the file stays as it is.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{
    Result,
    decision::{self, PartAction, PartFacts, RefreshBucket},
    file_tracker::{AGENT_ALL, FileStatus, FileTracker, LANG_NONE, Provenance},
    parts::{self, Document, Edits},
    template_engine::{MainFragment, ResolvedFiles, TemplateContext, TemplateEngine, UpdateOptions, main_fragments},
    ui::{Mark, Ui},
    utils::{display_path, write_file_with_mkdir}
};

/// What a sync does with the parts of one AGENTS.md
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PartSync
{
    /// The new file content; `None` when no line changes
    pub(super) content:    Option<String>,
    /// The part SHAs to record after the sync
    pub(super) parts:      BTreeMap<String, String>,
    /// Every part with something to do or report, in catalog order, then the parts the catalog dropped;
    /// parts whose template has nothing new for them are not listed
    pub(super) actions:    Vec<(String, PartAction)>,
    /// Parts to insert whose section marker the file lacks, with that section
    pub(super) no_section: Vec<(String, String)>,
    /// The file has broken fences, so nothing was planned (`doctor` names them)
    pub(super) broken:     bool
}

impl PartSync
{
    /// True when the sync writes the file or changes the recorded parts
    pub(super) fn changes(&self, recorded: &BTreeMap<String, String>) -> bool
    {
        self.content.is_some() == true || self.parts != *recorded
    }
}

/// Plans the sync of an edited AGENTS.md
///
/// Every key the catalog provides, the file fences or the tracker records gets one
/// [`decision::plan_part`] decision. With `removals_only` (`remove`), parts the catalog still
/// provides are left alone, so only the parts of released owners go.
pub(super) fn plan_sync(content: &str, recorded: &BTreeMap<String, String>, fragments: &[MainFragment], force: bool, removals_only: bool) -> PartSync
{
    let document = Document::new(content);
    if document.parts.problems.is_empty() == false
    {
        return PartSync { parts: recorded.clone(), broken: true, ..PartSync::default() };
    }

    let provided = |key: &str| fragments.iter().any(|fragment| fragment.key == key);
    let catalog = fragments.iter().filter(|_| removals_only == false).map(|fragment| (fragment.key.as_str(), Some(fragment)));
    let fenced = document.parts.parts.iter().map(|part| part.key.as_str()).filter(|key| provided(key) == false).map(|key| (key, None));
    let only_recorded = recorded.keys().map(String::as_str).filter(|key| provided(key) == false && document.parts.get(key).is_none() == true).map(|key| (key, None));

    let planned: Vec<(&str, Option<&MainFragment>, PartAction)> = catalog
        .chain(fenced)
        .chain(only_recorded)
        .map(|(key, fragment)| {
            let part = document.parts.get(key);
            let template_sha = fragment.map(|fragment| parts::body_sha(&fragment.text));
            let facts = PartFacts {
                provided: fragment.is_some(),
                fenced:   part.is_some(),
                recorded: recorded.contains_key(key),
                edited:   part.is_some_and(|part| recorded.get(key) != Some(&part.sha)),
                current:  match (part, fragment)
                {
                    | (Some(part), _) => template_sha.as_ref() == Some(&part.sha),
                    | (None, Some(fragment)) => document.find_unfenced(&fragment.text).is_some(),
                    | (None, None) => false
                },
                heading:  part.is_none() == true && fragment.is_some_and(|fragment| document.has_unfenced_heading(&fragment.text)) == true,
                reviewed: template_sha.is_some() == true && recorded.get(key) == template_sha.as_ref()
            };
            (key, fragment, decision::plan_part(&facts, force))
        })
        .collect();

    let removed = |part: &parts::Part| planned.iter().any(|(key, _, action)| *key == part.key && *action == PartAction::Remove);
    let mut sync = PartSync { parts: recorded.clone(), ..PartSync::default() };
    let mut edits = Edits::default();
    for &(key, fragment, action) in &planned
    {
        let part = document.parts.get(key);
        match (action, fragment, part)
        {
            | (PartAction::Refresh, Some(fragment), Some(part)) =>
            {
                edits.refresh(part, &fragment.text);
                sync.parts.insert(key.to_string(), parts::body_sha(&fragment.text));
            }
            | (PartAction::Register, Some(fragment), _) =>
            {
                edits.register(key, document.find_unfenced(&fragment.text).unwrap_or_default(), &fragment.text);
                sync.parts.insert(key.to_string(), parts::body_sha(&fragment.text));
            }
            | (PartAction::Insert, Some(fragment), _) => match document.anchor(&fragment.category, &removed)
            {
                | Some(line) =>
                {
                    edits.insert(line, key, &fragment.text);
                    sync.parts.insert(key.to_string(), parts::body_sha(&fragment.text));
                }
                | None => sync.no_section.push((key.to_string(), fragment.category.clone()))
            },
            | (PartAction::Resync, _, Some(part)) =>
            {
                sync.parts.insert(key.to_string(), part.sha.clone());
            }
            | (PartAction::Remove, _, Some(part)) =>
            {
                edits.remove(part, &document);
                sync.parts.remove(key);
            }
            | (PartAction::Forget, ..) =>
            {
                sync.parts.remove(key);
            }
            | _ =>
            {}
        }
        // Parts whose template has nothing new are left out: no report, no diff (KeepCustomized, StayDeleted).
        if matches!(action, PartAction::Unchanged | PartAction::Resync | PartAction::Forget | PartAction::KeepCustomized | PartAction::StayDeleted) == false
        {
            sync.actions.push((key.to_string(), action));
        }
    }
    sync.content = (edits.is_empty() == false).then(|| document.render(&edits));
    sync
}

/// What `update` does with AGENTS.md
#[derive(Debug)]
pub(super) enum MainPlan
{
    /// Installed from the current assembly already
    UpToDate,
    /// Missing, deleted or unedited: write the fresh assembly
    Write(String),
    /// Edited: sync slopctl's parts
    Sync(PartSync),
    /// Left alone as a whole
    Skip(MainSkip)
}

/// Why `update` leaves AGENTS.md alone as a whole
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MainSkip
{
    /// slopctl did not install it (no tracker entry), so it is the user's file
    Untracked,
    /// A symbolic link, never written through (SPEC-49)
    Symlink,
    /// It holds a changelog marker on a line of its own
    Changelog
}

impl MainSkip
{
    /// The skip line for AGENTS.md at `target`; it promises only what `diff` and `--force` do for AGENTS.md
    pub(super) fn line(self, target: &Path, workspace: &Path) -> String
    {
        let reason = match self
        {
            | Self::Untracked => "not installed by slopctl, so slopctl leaves it alone; 'slopctl init --force' replaces it with a fresh assembly",
            | Self::Symlink => "a symbolic link; slopctl never writes through it",
            | Self::Changelog => "it holds a changelog marker, so slopctl leaves it alone"
        };
        format!("{} (skipped - {})", display_path(target, workspace).yellow(), reason)
    }
}

impl MainPlan
{
    /// True when the plan writes the file or changes its record
    pub(super) fn changes(&self, recorded: &BTreeMap<String, String>) -> bool
    {
        match self
        {
            | Self::UpToDate | Self::Skip(_) => false,
            | Self::Write(_) => true,
            | Self::Sync(sync) => sync.changes(recorded)
        }
    }
}

/// The parts the tracker records for `target`
pub(super) fn recorded_parts(tracker: &FileTracker, target: &Path) -> BTreeMap<String, String>
{
    tracker.get_metadata(target).map(|metadata| metadata.parts.clone()).unwrap_or_default()
}

/// Provenance of AGENTS.md written by `update`, which installs nothing new and so adds no owners
fn main_provenance() -> Provenance
{
    Provenance::new(LANG_NONE, AGENT_ALL, "main")
}

impl TemplateManager
{
    /// Decides what `update` does with AGENTS.md, assembled for the installed set and `mission`
    ///
    /// The file goes through the same refresh rule as every other target (`classify_refresh`,
    /// never forced: `--force` works per part). An edited file is synced part by part.
    ///
    /// # Errors
    ///
    /// Returns an error if the template or the file cannot be read, or a directory is in the way
    pub(super) fn plan_main(&self, ctx: &TemplateContext, tracker: &FileTracker, mission: Option<&str>, force: bool) -> Result<MainPlan>
    {
        // Reading the template, inspecting the target and reading an edited file share one error path.
        TemplateEngine::generate_fresh_main(ctx, &UpdateOptions { mission, ..Default::default() }).and_then(|fresh| {
            decision::inspect_target(tracker, &ctx.target, &FileTracker::calculate_sha256_bytes(fresh.as_bytes()), &main_provenance())
                .and_then(|state| decision::classify_refresh(&state, false).map_err(|conflict| anyhow::anyhow!(conflict.describe(&ctx.target, &[]))))
                .and_then(|bucket| match bucket
                {
                    | RefreshBucket::Refresh => Ok(MainPlan::Write(fresh)),
                    | RefreshBucket::UpToDate => Ok(MainPlan::UpToDate),
                    // The assembly can equal the recorded file SHA while parts differ, so an edited file always syncs.
                    | RefreshBucket::SkipModified | RefreshBucket::Customized => fs::read_to_string(&ctx.target)
                        .map(|content| MainPlan::Sync(plan_sync(&content, &recorded_parts(tracker, &ctx.target), &main_fragments(ctx, mission), force, false)))
                        .map_err(anyhow::Error::from),
                    | RefreshBucket::SkipUntracked => Ok(MainPlan::Skip(MainSkip::Untracked)),
                    | RefreshBucket::SkipSymlink => Ok(MainPlan::Skip(MainSkip::Symlink)),
                    | RefreshBucket::SkipChangelog => Ok(MainPlan::Skip(MainSkip::Changelog))
                })
        })
    }
}

/// The AGENTS.md parts a `remove` drops, planned for the installed set left after the removal
#[derive(Debug)]
pub(super) struct RemovalSync
{
    pub(super) target:        PathBuf,
    pub(super) sync:          PartSync,
    /// The SHA to record for the file when it is the unedited assembly, so it stays unedited after the removal
    pub(super) installed_sha: Option<String>
}

impl TemplateManager
{
    /// Plans which AGENTS.md parts the released owners take with them
    ///
    /// `None` without a resolved catalog, or when AGENTS.md is not slopctl's (untracked or a
    /// symbolic link) or cannot be read.
    pub(super) fn plan_removal_sync(&self, resolved: Option<&ResolvedFiles>, tracker: &FileTracker, mission: Option<&str>, force: bool) -> Option<RemovalSync>
    {
        let ctx = &resolved?.context;
        let recorded = tracker.get_metadata(&ctx.target).filter(|_| crate::utils::is_symlink(&ctx.target) == false).map(|metadata| metadata.parts.clone())?;
        let content = fs::read_to_string(&ctx.target).ok()?;
        let sync = plan_sync(&content, &recorded, &main_fragments(ctx, mission), force, true);
        // An unedited file has unedited parts, so a removal always rewrites it.
        let installed_sha = tracker
            .check_modification(&ctx.target)
            .is_ok_and(|status| status == FileStatus::Unmodified)
            .then(|| sync.content.as_deref().map(|content| FileTracker::calculate_sha256_bytes(content.as_bytes())))
            .flatten();
        Some(RemovalSync { target: ctx.target.clone(), sync, installed_sha })
    }
}

/// Writes the planned AGENTS.md and records it
///
/// # Errors
///
/// Returns an error if the file cannot be written
pub(super) fn apply_main(tracker: &mut FileTracker, target: &Path, plan: &MainPlan, version: u32) -> Result<()>
{
    match plan
    {
        | MainPlan::Write(fresh) => write_file_with_mkdir(target, fresh)
            .map(|()| {
                tracker.record(target, FileTracker::calculate_sha256_bytes(fresh.as_bytes()), version, &main_provenance());
                tracker.set_parts(target, parts::parse(fresh).shas());
            })
            .map_err(anyhow::Error::from),
        | MainPlan::Sync(sync) => apply_sync(tracker, target, sync),
        | MainPlan::UpToDate | MainPlan::Skip(_) => Ok(())
    }
}

/// Writes the parts a sync changed and records them; the recorded file SHA stays, so the file stays edited
///
/// # Errors
///
/// Returns an error if the file cannot be written
pub(super) fn apply_sync(tracker: &mut FileTracker, target: &Path, sync: &PartSync) -> Result<()>
{
    sync.content.as_deref().map_or(Ok(()), |content| write_file_with_mkdir(target, content)).map(|()| tracker.set_parts(target, sync.parts.clone())).map_err(anyhow::Error::from)
}

/// Prints what happens to AGENTS.md, done or (`dry_run`) planned: the whole file written, or the parts of a sync
pub(super) fn report_main(ui: &Ui, main: &MainPlan, target: &Path, workspace: &Path, dry_run: bool)
{
    match main
    {
        | MainPlan::Write(_) if dry_run == true && target.exists() == true =>
        {
            ui.item(Mark::Overwrite, &format!("{} (would be regenerated)", display_path(target, workspace).yellow()));
        }
        | MainPlan::Write(_) if dry_run == true => ui.item(Mark::Create, &format!("{} (would be created)", display_path(target, workspace).green())),
        | MainPlan::Write(_) => ui.item(Mark::Ok, &display_path(target, workspace).yellow().to_string()),
        | MainPlan::Sync(sync) => report_sync(ui, sync, target, workspace, dry_run),
        | MainPlan::UpToDate | MainPlan::Skip(_) =>
        {}
    }
}

/// Prints the part changes of a sync, done or (`dry_run`) planned
pub(super) fn report_sync(ui: &Ui, sync: &PartSync, target: &Path, workspace: &Path, dry_run: bool)
{
    let file = display_path(target, workspace);
    let verb = |done: &'static str, planned: &'static str| {
        if dry_run == true
        {
            planned
        }
        else
        {
            done
        }
    };
    for (key, action) in &sync.actions
    {
        let line = |mark: Mark, what: &str| ui.item(mark, &format!("{}: section '{}' {}", file.yellow(), key, what));
        match action
        {
            | PartAction::Insert if sync.no_section.iter().any(|(missing, _)| missing == key) == false => line(Mark::Create, verb("added", "would be added")),
            | PartAction::Register => line(Mark::Ok, verb("now tracked", "would be tracked")),
            | PartAction::Refresh => line(Mark::Overwrite, verb("refreshed", "would be refreshed")),
            | PartAction::Remove => line(Mark::Delete, verb("removed", "would be removed")),
            | _ =>
            {}
        }
    }
}

/// One line per part a sync leaves alone, with the reason
pub(super) fn sync_skips(sync: &PartSync, target: &Path, workspace: &Path) -> Vec<String>
{
    let file = display_path(target, workspace);
    if sync.broken == true
    {
        return vec![format!("{} (skipped - broken fragment fences; 'slopctl doctor' names them)", file.yellow())];
    }
    let mut skips: Vec<String> = sync
        .actions
        .iter()
        .filter_map(|(key, action)| {
            let reason = match action
            {
                | PartAction::KeepEdited => "you edited it; 'slopctl diff' shows the template, --force replaces or removes it",
                | PartAction::KeepUnfenced => "a copy without fence lines is in the file; 'slopctl diff' shows the template, delete the copy or put the fence lines around it",
                | PartAction::LeaveDeleted => "you removed it; --force restores it",
                | _ => return None
            };
            Some(format!("{}: section '{}' (skipped - {})", file.yellow(), key, reason))
        })
        .collect();
    skips.extend(sync.no_section.iter().map(|(key, section)| format!("{}: section '{}' (skipped - the file has no <!-- {{{}}} --> marker for it)", file.yellow(), key, section)));
    skips
}

#[cfg(test)] mod tests;
