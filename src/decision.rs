//! Install and refresh decisions as pure functions over pre-computed facts about a target
//!
//! [`inspect_target`] does the I/O once per target (tracker status and hashing); [`plan_install`]
//! and [`classify_refresh`] only look at the resulting [`TargetState`], so every combination is
//! unit-tested as a table without a filesystem.

use std::path::Path;

use crate::{
    Result,
    file_tracker::{FileStatus, FileTracker, Provenance},
    template_engine::is_changelog_protected
};

/// What a target path looks like on disk and in the tracker
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetState
{
    /// Nothing exists at the target
    Missing,
    /// The target is a symbolic link; the user chose to link it, so it is never written (SPEC-49)
    Symlink,
    /// A directory exists where a file belongs
    Directory,
    /// The target carries the changelog marker; only `merge` may refresh it
    ChangelogProtected,
    /// A file exists at the target
    File(FileFacts)
}

/// Facts about an existing target file
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileFacts
{
    /// Tracker status of the file
    pub status:          FileStatus,
    /// The tracker records the file as installed from the current template
    pub current:         bool,
    /// The file's content is byte-identical to the template
    pub identical:       bool,
    /// Recording the file for the new provenance would add an owner it does not have yet
    pub adds_new_owners: bool
}

/// Gathers the facts about `target` for a template whose content hashes to `source_sha`
///
/// # Errors
///
/// Returns an error if the tracker status of an existing file cannot be determined or the file cannot be hashed
pub(crate) fn inspect_target(tracker: &FileTracker, target: &Path, source_sha: &str, provenance: &Provenance) -> Result<TargetState>
{
    require!(crate::utils::is_symlink(target) == false, Ok(TargetState::Symlink));
    require!(target.is_dir() == false, Ok(TargetState::Directory));
    require!(target.exists() == true, Ok(TargetState::Missing));
    require!(is_changelog_protected(target) == false, Ok(TargetState::ChangelogProtected));

    // The target is an existing file that was just inspected; hashing it shares the status check's error path.
    let (status, target_sha) = tracker.check_modification(target).and_then(|status| FileTracker::calculate_sha256(target).map(|sha| (status, sha)))?;
    Ok(TargetState::File(FileFacts {
        status,
        current: tracker.is_current(target, source_sha),
        identical: target_sha == source_sha,
        adds_new_owners: tracker.get_metadata(target).is_none_or(|metadata| metadata.would_add_owners(provenance))
    }))
}

/// What `init` does with one resolved file
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlannedFileActionKind
{
    /// Write the template
    Copy,
    /// Keep the file and only record it (with the new owners) in the tracker
    RefreshTracker,
    /// Keep the locally modified file, recording any new owners; `slopctl diff` shows the template changes
    SkipModified,
    /// Keep the changelog-marker file; `update` refreshes the part above the marker
    SkipChangelog,
    /// Keep an untracked skill file that differs from the template; `--force` replaces it
    SkipUntracked,
    /// Leave a symbolic link alone, under any flag
    SkipSymlink
}

/// Why `init` cannot install a file; any conflict fails the whole preflight
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstallConflict
{
    /// A directory is in the way
    Directory,
    /// An untracked file that differs from the template
    Untracked,
    /// A pristine file owned by another language or agent with different template content; the
    /// catalog conflicts, which `update` rejects as a duplicate target too (SPEC-34)
    OwnedElsewhere
}

impl InstallConflict
{
    /// The preflight message for `target`, whose current owners are `owners` (e.g. `language 'Rust++'`)
    pub(crate) fn describe(self, target: &Path, owners: &[String]) -> String
    {
        match self
        {
            | Self::Directory => format!("target '{}' exists as a directory", target.display()),
            | Self::Untracked => format!(
                "target '{}' already exists, was not installed by slopctl, and differs from the template; 'slopctl diff' shows how, move it aside, or replace it with --force",
                target.display()
            ),
            | Self::OwnedElsewhere => format!(
                "target '{}' is already installed for {} from a different template; both cannot own this file: fix the catalog, or remove {} first",
                target.display(),
                owners.join(", "),
                crate::utils::plural(owners.len(), "it", "them")
            )
        }
    }
}

/// Decides what `init` does with a target
///
/// An unmodified file is current while its template is unchanged; only its owners need recording.
/// An untracked file is the user's: only content identical to the template is recorded as an
/// install, because then "slopctl installed this" is true; a differing one stops the install
/// unless `force` replaces it, as `update --force` does (SPEC-41). A modified file never blocks an
/// install: it is kept, with its new owners recorded, unless `force` is set (decision with user,
/// v27.0.0; before, gaining an owner was a conflict that pointed to `merge`).
///
/// A `skill` copy is placed by reconciliation (SPEC 10.2): its owners only record who needs it, so
/// gaining owners never conflicts, and an untracked copy that differs is kept with a report
/// instead of failing the install, or replaced with `force`.
///
/// # Errors
///
/// Returns the conflict that makes the target uninstallable
pub(crate) fn plan_install(state: &TargetState, force: bool, skill: bool) -> std::result::Result<PlannedFileActionKind, InstallConflict>
{
    let facts = match state
    {
        | TargetState::Directory => return Err(InstallConflict::Directory),
        | TargetState::Missing => return Ok(PlannedFileActionKind::Copy),
        | TargetState::Symlink => return Ok(PlannedFileActionKind::SkipSymlink),
        | TargetState::ChangelogProtected => return Ok(PlannedFileActionKind::SkipChangelog),
        | TargetState::File(facts) => facts
    };
    let adds_new_owners = facts.adds_new_owners == true && skill == false;
    match facts.status
    {
        | FileStatus::Unmodified if facts.current == true => Ok(PlannedFileActionKind::RefreshTracker),
        | FileStatus::NotTracked if facts.identical == true => Ok(PlannedFileActionKind::RefreshTracker),
        | FileStatus::NotTracked if force == true => Ok(PlannedFileActionKind::Copy),
        | FileStatus::NotTracked if skill == false => Err(InstallConflict::Untracked),
        | FileStatus::NotTracked => Ok(PlannedFileActionKind::SkipUntracked),
        | FileStatus::Unmodified if adds_new_owners == true => Err(InstallConflict::OwnedElsewhere),
        | FileStatus::Unmodified | FileStatus::Deleted => Ok(PlannedFileActionKind::Copy),
        | FileStatus::Modified if force == true => Ok(PlannedFileActionKind::Copy),
        | FileStatus::Modified => Ok(PlannedFileActionKind::SkipModified)
    }
}

/// What a full `update` does with a target
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefreshBucket
{
    /// Write the template
    Refresh,
    /// Installed from the current template already
    UpToDate,
    /// Locally modified, and the template changed since slopctl wrote the file or the user resolved it; `--force` overwrites
    SkipModified,
    /// Locally modified, and the template has not changed since slopctl wrote the file or the user resolved it:
    /// there is nothing new to take, so it is left alone without a report; `--force` overwrites
    Customized,
    /// Changelog-marker file; `merge` only, `--force` does not override
    SkipChangelog,
    /// A file slopctl did not install at a catalog target; `--force` replaces it, `merge` combines it
    SkipUntracked,
    /// A symbolic link at the target; left alone under any flag
    SkipSymlink
}

/// Decides what a full `update` does with a target
///
/// A missing target is always created: `update` resolves only installed agents and languages,
/// so every candidate belongs to something `init` installed (SPEC-19).
///
/// # Errors
///
/// Returns [`InstallConflict::Directory`] when a directory is in the way
pub(crate) fn classify_refresh(state: &TargetState, force: bool) -> std::result::Result<RefreshBucket, InstallConflict>
{
    let facts = match state
    {
        | TargetState::Directory => return Err(InstallConflict::Directory),
        | TargetState::Missing => return Ok(RefreshBucket::Refresh),
        | TargetState::Symlink => return Ok(RefreshBucket::SkipSymlink),
        | TargetState::ChangelogProtected => return Ok(RefreshBucket::SkipChangelog),
        | TargetState::File(facts) => facts
    };
    Ok(match facts.status
    {
        | FileStatus::Unmodified if facts.current == true => RefreshBucket::UpToDate,
        | FileStatus::Unmodified | FileStatus::Deleted => RefreshBucket::Refresh,
        | FileStatus::Modified | FileStatus::NotTracked if force == true => RefreshBucket::Refresh,
        | FileStatus::Modified if facts.current == true => RefreshBucket::Customized,
        | FileStatus::Modified => RefreshBucket::SkipModified,
        | FileStatus::NotTracked => RefreshBucket::SkipUntracked
    })
}

/// Facts about one AGENTS.md part, keyed by fragment, gathered from the file, the tracker and the catalog
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PartFacts
{
    /// The catalog provides the fragment for the installed set
    pub provided: bool,
    /// The file holds a complete part with this key
    pub fenced:   bool,
    /// The tracker records a SHA for the key
    pub recorded: bool,
    /// The part's text differs from the recorded SHA; always true for a fenced part without a record
    pub edited:   bool,
    /// The fenced part, or else a run of unfenced lines, equals the catalog's text
    pub current:  bool,
    /// Without a fence: the first heading of the catalog's text is on a line outside every part
    pub heading:  bool,
    /// The recorded SHA is the catalog text's: the template has not changed since slopctl wrote the part or the user resolved it
    pub reviewed: bool
}

/// What a sync does with one AGENTS.md part
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartAction
{
    /// Nothing to do
    Unchanged,
    /// Add the fragment to its section
    Insert,
    /// Fence the unfenced copy of the fragment that equals the catalog text, and record it
    Register,
    /// Replace the part with the catalog text
    Refresh,
    /// Record the SHA of a part that equals the catalog text again
    Resync,
    /// Delete the part, which the catalog no longer provides
    Remove,
    /// Drop the record of a part that is gone from the file and the catalog
    Forget,
    /// The user deleted the part and the template changed since; it stays deleted unless forced, with a report
    LeaveDeleted,
    /// The user deleted the part and the template has not changed since; it stays deleted unless forced, without a report
    StayDeleted,
    /// The user edited the part and the template changed since (or dropped it); it is kept unless forced, with a report
    KeepEdited,
    /// The user edited the part and the template has not changed since; it is kept unless forced, without a report
    KeepCustomized,
    /// An unfenced copy of the fragment that differs from the catalog text; kept under any flag,
    /// because its extent is unknown
    KeepUnfenced
}

impl PartAction
{
    /// True when the part keeps the user's edit; its record stays the template's, never the user's text
    pub(crate) fn keeps_edit(self) -> bool
    {
        matches!(self, Self::KeepEdited | Self::KeepCustomized)
    }
}

/// Decides what a sync does with one AGENTS.md part
///
/// The user's text is never written: an edited part, an unfenced copy and a part the user deleted
/// are kept. `force` replaces an edited part, removes an edited part the catalog dropped and
/// restores a deleted one; an unfenced copy is kept even then, because slopctl cannot tell where
/// it ends. A kept edit or deletion is reported only while the template has changed since the
/// recorded SHA (`reviewed` is false); otherwise the template has nothing new for it.
pub(crate) fn plan_part(facts: &PartFacts, force: bool) -> PartAction
{
    match (facts.provided, facts.fenced)
    {
        | (true, true) if facts.edited == false && facts.current == true => PartAction::Unchanged,
        | (true, true) if facts.current == true => PartAction::Resync,
        | (true, true) if facts.edited == false || force == true => PartAction::Refresh,
        | (true, true) if facts.reviewed == true => PartAction::KeepCustomized,
        | (true, true) => PartAction::KeepEdited,
        | (true, false) if facts.recorded == true && force == false && facts.reviewed == true => PartAction::StayDeleted,
        | (true, false) if facts.recorded == true && force == false => PartAction::LeaveDeleted,
        | (true, false) if facts.recorded == false && facts.current == true => PartAction::Register,
        | (true, false) if facts.recorded == false && facts.heading == true => PartAction::KeepUnfenced,
        | (true, false) => PartAction::Insert,
        | (false, true) if facts.edited == true && force == false => PartAction::KeepEdited,
        | (false, true) => PartAction::Remove,
        | (false, false) => PartAction::Forget
    }
}

#[cfg(test)] mod tests;
