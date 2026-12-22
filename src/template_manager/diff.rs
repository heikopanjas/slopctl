//! `slopctl diff`: what `update --force` would write, as plain unified diffs (SPEC-52)
//!
//! The output is meant to be handed over: to the user, or to the coding agent they already run,
//! which can apply what it wants and keep what it should. It is plain text without colors, so it
//! can be piped to a file or a prompt. Nothing is written and nothing is fetched.

use std::{
    fs,
    path::{Path, PathBuf}
};

use similar::TextDiff;

use super::{TemplateManager, agents_md::MainPlan, scope::candidates_of};
use crate::{
    Result,
    decision::PartAction,
    file_tracker::FileTracker,
    parts::Document,
    template_engine::{self, MainFragment, ResolvedFile, ResolvedFiles, main_fragments, split_at_changelog},
    utils::{display_path, normalize_path}
};

/// One target, or one part of AGENTS.md, whose workspace content differs from the template
#[derive(Debug, PartialEq, Eq)]
struct Change
{
    /// What the diff is about, e.g. `AGENTS.md (section 'rust-skills-hint.md')`
    label:    String,
    /// The workspace content; empty when the target or part does not exist
    current:  String,
    /// The template content; empty when the template drops the part
    template: String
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
fn file_change(target: &Path, entry: &ResolvedFile, workspace: &Path) -> Result<Vec<Change>>
{
    read_text(&entry.source).and_then(|template| read_existing(target).map(|current| (current, template))).map(|(current, template)| {
        let label = display_path(target, workspace);
        let change = if template_engine::is_changelog_protected(target) == true
        {
            let head = |text: &str| split_at_changelog(text).map_or(text.to_string(), |(head, _)| head.to_string());
            Change { label: format!("{} (above the changelog marker)", label), current: head(&current), template: head(&template) }
        }
        else
        {
            Change { label, current, template }
        };
        (change.current != change.template).then_some(change).into_iter().collect()
    })
}

/// The changes `update --force` would make to AGENTS.md: the whole file, or the parts of an edited one
///
/// A part whose fence is missing, or whose section marker is missing, is shown as all added, so the
/// reader sees the template text next to the copy they keep.
fn main_changes(plan: &MainPlan, target: &Path, fragments: &[MainFragment], workspace: &Path) -> Result<Vec<Change>>
{
    let label = display_path(target, workspace);
    match plan
    {
        | MainPlan::Write(fresh) => read_existing(target).map(|current| vec![Change { label, current, template: fresh.replace("\r\n", "\n") }]),
        | MainPlan::Sync(sync) => read_text(target).map(|content| {
            let document = Document::new(&content);
            let template = |key: &str| fragments.iter().find(|fragment| fragment.key == key).map(|fragment| format!("{}\n", fragment.text.trim())).unwrap_or_default();
            let current = |key: &str| document.parts.get(key).map(|part| part.body.clone()).unwrap_or_default();
            sync.actions
                .iter()
                .filter(|(_, action)| matches!(action, PartAction::Refresh | PartAction::Insert | PartAction::Remove | PartAction::KeepUnfenced) == true)
                .map(|(key, action)| {
                    let note = match action
                    {
                        | PartAction::KeepUnfenced => ", a copy without fence lines is in the file",
                        | PartAction::Insert if sync.no_section.iter().any(|(missing, _)| missing == key) == true => ", the file has no marker for its section",
                        | _ => ""
                    };
                    Change { label: format!("{} (section '{}'{})", label, key, note), current: current(key), template: template(key) }
                })
                .collect()
        }),
        | MainPlan::UpToDate | MainPlan::Skip(_) => Ok(Vec::new())
    }
}

/// Formats one change as a unified diff from the workspace to the template
fn unified(change: &Change) -> String
{
    TextDiff::from_lines(&change.current, &change.template)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{}", change.label), &format!("b/{}", change.label))
        .to_string()
}

impl TemplateManager
{
    /// Shows what `update --force` would write: every file that differs from its template, the parts
    /// of an edited AGENTS.md, and the header of a changelog file
    ///
    /// # Arguments
    ///
    /// * `paths` - Workspace paths to limit the output to; empty for the whole workspace
    /// * `name_only` - Print only what differs, one label per line
    ///
    /// # Errors
    ///
    /// Returns an error if the template cache is missing, a path is not provided by the templates,
    /// or a file cannot be read
    pub fn diff(&self, paths: &[String], name_only: bool) -> Result<()>
    {
        let (catalogs, tracker) =
            self.require_global_templates().and_then(|()| self.catalogs()).and_then(|catalogs| self.open_tracker(false).map(|tracker| (catalogs, tracker)))?;
        let changes = self
            .resolve_workspace_sets(&catalogs, &tracker, None, None, None)
            .and_then(|sets| self.mission(None, true).map(|mission| (sets, mission)))
            .and_then(|(sets, mission)| self.collect_changes(&sets, &tracker, mission.as_deref(), paths))?;

        if changes.is_empty() == true
        {
            self.ui.ok("No differences: the workspace matches the templates");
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

    /// Every change of the workspace, or of the selected `paths`; symbolic links are never written, so never shown
    fn collect_changes(&self, sets: &[ResolvedFiles], tracker: &FileTracker, mission: Option<&str>, paths: &[String]) -> Result<Vec<Change>>
    {
        let workspace = &self.workspace;
        // The scope always has one pass at least, so the first set exists.
        let ctx = &sets[0].context;
        let candidates = candidates_of(sets)?;
        let selected: Vec<PathBuf> = paths.iter().map(|path| normalize_path(&workspace.join(path))).collect();
        let main_target = normalize_path(&ctx.target);
        let unknown: Vec<String> = paths
            .iter()
            .zip(&selected)
            .filter(|(_, path)| **path != main_target && candidates.contains_key(*path) == false)
            .map(|(path, _)| format!("'{}'", path))
            .collect();
        require!(
            unknown.is_empty() == true,
            Err(anyhow::anyhow!("No template provides {}; 'slopctl status --verbose' lists the files slopctl manages", unknown.join(", ")))
        );

        let wanted = |target: &Path| (selected.is_empty() == true || selected.iter().any(|path| path == target) == true) && crate::utils::is_symlink(target) == false;
        let main = wanted(&main_target)
            .then(|| self.plan_main(ctx, tracker, mission, true).and_then(|plan| main_changes(&plan, &ctx.target, &main_fragments(ctx, mission), workspace)));
        let files = candidates.iter().filter(|(target, _)| wanted(target) == true).map(|(target, entry)| file_change(target, entry, workspace));
        Ok(main.into_iter().chain(files).collect::<Result<Vec<Vec<Change>>>>()?.into_iter().flatten().collect())
    }
}

#[cfg(test)] mod tests;
