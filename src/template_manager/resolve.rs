//! `slopctl resolve`: marks the template changes `slopctl diff` shows for edited files as reviewed (SPEC-53)
//!
//! A reviewed change is recorded, not applied: the file or AGENTS.md section keeps the user's text,
//! and the tracker records the template's SHA as the one the edit is based on, so `diff` and
//! `update` stay quiet about it until the template changes again. A section the catalog dropped
//! loses its fence lines instead, so its text is the user's from then on.

use std::{collections::BTreeMap, fs, path::Path};

use owo_colors::OwoColorize;

use super::{
    TemplateManager,
    agents_md::recorded_parts,
    diff::{Change, Resolution}
};
use crate::{
    Result,
    file_tracker::FileTracker,
    parts::{Document, Edits},
    ui::Mark,
    utils::{plural, write_file_with_mkdir}
};

impl TemplateManager
{
    /// Records the template changes `slopctl diff` shows for edited files and sections as reviewed
    ///
    /// Changes `update` applies itself, files slopctl did not install and section copies without
    /// fence lines are listed with the reason and left alone.
    ///
    /// # Arguments
    ///
    /// * `paths` - Workspace paths to limit the review to; empty for the whole workspace
    /// * `dry_run` - List what would be resolved without recording it
    ///
    /// # Errors
    ///
    /// Returns an error if the template cache is missing, a path is not provided by the templates,
    /// a file cannot be read or written, or the tracker cannot be saved
    pub fn resolve(&self, paths: &[String], dry_run: bool) -> Result<()>
    {
        let (mut tracker, changes) = self.changes(paths, false, dry_run == false)?;
        if changes.is_empty() == true
        {
            self.ui.ok("Nothing to resolve: no template changes wait for review");
            return Ok(());
        }

        let verb = if dry_run == true
        {
            "would be resolved"
        }
        else
        {
            "resolved"
        };
        for change in &changes
        {
            match change.resolution
            {
                | Resolution::Skip(reason) => self.ui.item(Mark::Skip, &format!("{} (skipped - {})", change.label.yellow(), reason)),
                | _ => self.ui.item(Mark::Ok, &format!("{} ({})", change.label.yellow(), verb))
            }
        }
        let resolved = changes.iter().filter(|change| matches!(change.resolution, Resolution::Skip(_)) == false).count();
        if dry_run == true
        {
            self.ui.dry_run_complete();
        }
        else if resolved > 0
        {
            // Write, then record; the tracker is saved even when a write fails (SPEC-14).
            let applied = apply_resolutions(&mut tracker, &changes);
            tracker.save().and(applied)?;
            self.ui.ok(&format!("Resolved {} change{}; 'slopctl diff' shows {} again when the template changes", resolved, plural(resolved, "", "s"), plural(resolved, "it", "them")));
        }
        Ok(())
    }
}

/// Records every resolution of `changes`; dropped sections lose their fence lines first
///
/// # Errors
///
/// Returns an error if a file whose fence lines go cannot be read or written
fn apply_resolutions(tracker: &mut FileTracker, changes: &[Change]) -> Result<()>
{
    let mut unfence: BTreeMap<&Path, Vec<&str>> = BTreeMap::new();
    for change in changes
    {
        match &change.resolution
        {
            | Resolution::File(sha) => tracker.set_installed_sha(&change.target, sha.clone()),
            | Resolution::Part(key, sha) =>
            {
                let mut parts = recorded_parts(tracker, &change.target);
                parts.insert(key.clone(), sha.clone());
                tracker.set_parts(&change.target, parts);
            }
            | Resolution::Unfence(key) => unfence.entry(&change.target).or_default().push(key),
            | Resolution::Skip(_) =>
            {}
        }
    }
    unfence.into_iter().try_for_each(|(target, keys)| unfence_parts(tracker, target, &keys))
}

/// Drops the fence lines of the parts `keys` in `target`, keeping their text, then their records
///
/// # Errors
///
/// Returns an error if the file cannot be read or written
fn unfence_parts(tracker: &mut FileTracker, target: &Path, keys: &[&str]) -> Result<()>
{
    fs::read_to_string(target)
        .and_then(|content| {
            let document = Document::new(&content);
            let mut edits = Edits::default();
            document.parts.parts.iter().filter(|part| keys.contains(&part.key.as_str()) == true).for_each(|part| edits.unfence(part));
            write_file_with_mkdir(target, document.render(&edits))
        })
        .map(|()| {
            let mut parts = recorded_parts(tracker, target);
            parts.retain(|key, _| keys.contains(&key.as_str()) == false);
            tracker.set_parts(target, parts);
        })
        .map_err(anyhow::Error::from)
}
