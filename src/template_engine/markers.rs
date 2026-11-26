//! Template and changelog markers, and assembly of a fresh AGENTS.md

use std::{collections::HashMap, fs, path::Path};

use super::{TemplateContext, TemplateEngine, UpdateOptions};
use crate::Result;

/// Template marker comment used to detect unmerged template files
pub const TEMPLATE_MARKER: &str = "<!-- SLOPCTL-TEMPLATE: This marker indicates an unmerged template. Do not remove manually. -->";

/// Changelog marker comment separating template-managed content from the user-owned log tail
pub const CHANGELOG_MARKER: &str = "<!-- {changelog} -->";

/// Checks if a local file has been customized by checking for the template marker
///
/// If the template marker is missing from the local file, it means the file
/// has been merged or customized and should not be overwritten without confirmation.
///
/// # Arguments
///
/// * `local_path` - Path to local file to check
///
/// # Returns
///
/// Returns `true` if file exists and marker is missing (file is customized)
pub fn is_file_customized(local_path: &Path) -> Result<bool>
{
    require!(local_path.exists() == true, Ok(false));

    let content = fs::read_to_string(local_path)?;
    Ok(content.contains(TEMPLATE_MARKER) == false)
}

/// Checks whether a file contains the changelog marker comment as its own line
///
/// Files carrying the marker keep a user-owned, append-only log below it, so
/// install and cleanup paths must preserve their local modifications. Matching
/// requires a standalone (trimmed) line rather than a raw substring, so
/// documentation that merely mentions the marker as example text (e.g. the
/// `recent-updates` skill explaining the syntax) is not mistaken for a real
/// changelog-marker file. Returns `false` when the file is missing or unreadable.
pub fn file_contains_changelog_marker(path: &Path) -> bool
{
    fs::read_to_string(path).map(|content| content.lines().any(|line| line.trim() == CHANGELOG_MARKER)).unwrap_or(false)
}

/// Returns true when an existing target carries a user-owned changelog log.
///
/// Such files are never written by install or refresh paths; `merge` is the
/// only command that may update the template half above the marker.
pub fn is_changelog_protected(target: &Path) -> bool
{
    target.exists() == true && file_contains_changelog_marker(target) == true
}

/// Splits content at the changelog marker into (template half, changelog half)
///
/// Only a standalone (trimmed) marker line counts, the same rule as
/// [`file_contains_changelog_marker`], so a document that mentions the marker in
/// running text is not cut there. `None` when no line is the marker.
pub(crate) fn split_at_changelog(content: &str) -> Option<(&str, &str)>
{
    let mut offset = 0;
    for line in content.split_inclusive('\n')
    {
        if line.trim() == CHANGELOG_MARKER
        {
            // The trimmed line is the marker, so it starts right after the line's leading whitespace.
            let start = offset + line.len() - line.trim_start().len();
            return Some((&content[..start], &content[start + CHANGELOG_MARKER.len()..]));
        }
        offset += line.len();
    }
    None
}

/// Joins a template half and the user's changelog half back into one document
pub(crate) fn join_at_changelog(template_half: &str, changelog: Option<&str>) -> String
{
    match changelog
    {
        | Some(changelog) => format!("{}{}{}", template_half, CHANGELOG_MARKER, changelog),
        | None => template_half.to_string()
    }
}

impl TemplateEngine
{
    /// Generates a fresh AGENTS.md by merging the base template with all fragment sections
    ///
    /// Reproduces what `init` would produce without actually installing anything.
    /// When a mission override is set in options, it replaces any template-defined mission fragments.
    pub(crate) fn generate_fresh_main(ctx: &TemplateContext, options: &UpdateOptions) -> Result<String>
    {
        let mut content = fs::read_to_string(&ctx.source)?;

        let marker_line = format!("{}\n", TEMPLATE_MARKER);
        content = content.replace(&marker_line, "");

        let mut fragments_by_category: HashMap<String, Vec<String>> = HashMap::new();

        if options.lang.is_none() == true
        {
            fragments_by_category.entry("languages".to_string()).or_default();
        }

        if let Some(mission_content) = options.mission
        {
            let formatted_mission = format!("## Mission Statement\n\n{}", mission_content.trim());
            fragments_by_category.entry("mission".to_string()).or_default().push(formatted_mission);
        }

        // Resolution leaves out the catalog's mission fragments when a mission is given; a fragment
        // that is not readable text is left out.
        for (fragment_path, category) in &ctx.fragments
        {
            if let Ok(frag) = fs::read_to_string(fragment_path)
            {
                fragments_by_category.entry(category.clone()).or_default().push(frag);
            }
        }

        for (category, contents) in &fragments_by_category
        {
            let insertion_point = format!("<!-- {{{}}} -->", category);
            let combined = contents.iter().map(|c| c.trim()).collect::<Vec<_>>().join("\n\n");
            let replacement = format!("<!-- {{{}}} -->\n\n{}", category, combined);
            content = content.replace(&insertion_point, &replacement);
        }

        Ok(content)
    }
}

#[cfg(test)] mod tests;
