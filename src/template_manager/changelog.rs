//! Keeps the part of a changelog file above its marker in sync with the template (SPEC-52)
//!
//! The part below the marker is the user's log and is never written. The part above it, the
//! header, is a part keyed [`HEAD_KEY`] in the file's tracker entry and goes through the same
//! decision as an AGENTS.md part ([`decision::plan_part`]).

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use crate::{
    Result,
    decision::{self, PartAction, PartFacts},
    file_tracker::{FileStatus, FileTracker},
    template_engine::{join_at_changelog, split_at_changelog},
    ui::{Mark, Ui},
    utils::{display_path, write_file_with_mkdir}
};

/// Part key of the header of a changelog file
pub(crate) const HEAD_KEY: &str = "head";

/// What a refresh does with the header of one changelog file
#[derive(Debug, PartialEq, Eq)]
pub(super) struct HeadSync
{
    pub(super) target:       PathBuf,
    /// `Refresh` writes the template header, a kept edit leaves the file alone; the others only record
    pub(super) action:       PartAction,
    /// SHA of the template's header, which `resolve` records for a reviewed edit
    pub(super) template_sha: String,
    /// The new file content when the header is replaced
    content:                 Option<String>,
    /// The header SHA to record; unused for a kept edit, which is never applied
    record:                  String
}

impl HeadSync
{
    /// True when the file is written or its record changes; a kept header changes nothing
    pub(super) fn changes(&self, tracker: &FileTracker) -> bool
    {
        let recorded = tracker.get_metadata(&self.target).and_then(|metadata| metadata.parts.get(HEAD_KEY));
        self.action.keeps_edit() == false && (self.content.is_some() == true || recorded != Some(&self.record))
    }
}

/// SHA-256 of a header, with CRLF read as LF
fn head_sha(head: &str) -> String
{
    FileTracker::calculate_sha256_bytes(head.as_bytes())
}

/// Decides what happens to the header of the changelog file `target`, whose template is `source`
///
/// Without a recorded header SHA, a file that is still exactly what slopctl installed has an
/// unedited header; any other file has an edited one until its header matches the template again
/// and gets recorded. A template without a marker is all header.
///
/// # Errors
///
/// Returns an error if the template or the file cannot be read, or the file's tracker status cannot be determined
pub(super) fn plan_head(tracker: &FileTracker, target: &Path, source: &Path, force: bool) -> Result<HeadSync>
{
    let (template, current, status) = fs::read_to_string(source)
        .and_then(|template| fs::read_to_string(target).map(|current| (template, current)))
        .map_err(anyhow::Error::from)
        .and_then(|(template, current)| tracker.check_modification(target).map(|status| (template, current, status)))?;
    let crlf = current.contains("\r\n");
    let (template, current) = (template.replace("\r\n", "\n"), current.replace("\r\n", "\n"));
    let template_head = split_at_changelog(&template).map_or(template.as_str(), |(head, _)| head);
    // The target is changelog-protected, so it always has the marker.
    let (head, log) = split_at_changelog(&current).unwrap_or((current.as_str(), ""));

    let unedited_file = status == FileStatus::Unmodified;
    let recorded = tracker.get_metadata(target).and_then(|metadata| metadata.parts.get(HEAD_KEY));
    let (sha, template_sha) = (head_sha(head), head_sha(template_head));
    let facts = PartFacts {
        provided: true,
        fenced:   true,
        recorded: recorded.is_some() == true || unedited_file == true,
        edited:   recorded.map_or(unedited_file == false, |recorded| *recorded != sha),
        current:  sha == template_sha,
        heading:  false,
        reviewed: recorded == Some(&template_sha)
    };
    let action = decision::plan_part(&facts, force);
    let (content, record) = match action
    {
        | PartAction::Refresh =>
        {
            let joined = join_at_changelog(template_head, log);
            (
                Some(
                    if crlf == true
                    {
                        joined.replace('\n', "\r\n")
                    }
                    else
                    {
                        joined
                    }
                ),
                template_sha.clone()
            )
        }
        | _ => (None, sha)
    };
    Ok(HeadSync { target: target.to_path_buf(), action, template_sha, content, record })
}

/// Writes a replaced header and records the header SHA; callers never apply a kept header
///
/// # Errors
///
/// Returns an error if the file cannot be written
pub(super) fn apply_head(tracker: &mut FileTracker, sync: &HeadSync) -> Result<()>
{
    sync.content
        .as_deref()
        .map_or(Ok(()), |content| write_file_with_mkdir(&sync.target, content))
        .map(|()| tracker.set_parts(&sync.target, BTreeMap::from([(HEAD_KEY.to_string(), sync.record.clone())])))
        .map_err(anyhow::Error::from)
}

/// Prints a replaced header, done or (`dry_run`) planned
pub(super) fn report_head(ui: &Ui, sync: &HeadSync, workspace: &Path, dry_run: bool)
{
    if sync.content.is_some() == true
    {
        let what = if dry_run == true
        {
            "would be refreshed"
        }
        else
        {
            "refreshed"
        };
        ui.item(Mark::Overwrite, &format!("{}: part above the changelog marker {}", display_path(&sync.target, workspace).yellow(), what));
    }
}

#[cfg(test)] mod tests;
