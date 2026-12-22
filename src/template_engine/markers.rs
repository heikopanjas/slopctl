//! Template and changelog markers, and assembly of a fresh AGENTS.md

use std::{collections::HashMap, fs, path::Path};

use super::{TemplateContext, TemplateEngine, UpdateOptions};
use crate::{Result, parts};

/// Template marker comment used to detect unmerged template files
pub const TEMPLATE_MARKER: &str = "<!-- SLOPCTL-TEMPLATE: This marker indicates an unmerged template. Do not remove manually. -->";

/// Fragment key of a mission given with `--mission` or stored in the workspace configuration
pub(crate) const MISSION_KEY: &str = "mission";

/// Changelog marker comment separating template-managed content from the user-owned log tail
pub const CHANGELOG_MARKER: &str = "<!-- {changelog} -->";

/// True when content still carries the template marker on a line of its own
///
/// The marker has one job (SPEC-15): showing that a raw template was installed without being
/// assembled, which `doctor` reports. Whether a file is customized comes from the tracker, never
/// from the marker. A line is compared trimmed, so CRLF files are recognized.
pub fn has_template_marker(content: &str) -> bool
{
    content.lines().any(|line| line.trim() == TEMPLATE_MARKER)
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

/// One fragment of AGENTS.md with its text, in assembly order
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MainFragment
{
    /// Section the fragment fills
    pub category: String,
    /// Key of its fence
    pub key:      String,
    /// The fragment text
    pub text:     String
}

/// The fragments of AGENTS.md with their text: a given mission first, then the catalog's fragments
///
/// A mission replaces the catalog's mission fragments. `init` resolves without them when it has a
/// mission; `update` resolves the stored mission separately, so they are filtered here too. A
/// fragment that is not readable text is left out.
pub(crate) fn main_fragments(ctx: &TemplateContext, mission: Option<&str>) -> Vec<MainFragment>
{
    let given = mission.map(|text| MainFragment {
        category: "mission".to_string(),
        key:      MISSION_KEY.to_string(),
        text:     format!("## Mission Statement\n\n{}", text.trim())
    });
    let catalog = ctx.fragments.iter().filter(|fragment| mission.is_none() == true || fragment.category != "mission").filter_map(|fragment| {
        fs::read_to_string(&fragment.source).ok().map(|text| MainFragment { category: fragment.category.clone(), key: fragment.key.clone(), text })
    });
    given.into_iter().chain(catalog).collect()
}

impl TemplateEngine
{
    /// Generates a fresh AGENTS.md by merging the base template with all fragment sections
    ///
    /// Reproduces what `init` would produce without actually installing anything.
    /// When a mission override is set in options, it replaces any template-defined mission fragments.
    pub(crate) fn generate_fresh_main(ctx: &TemplateContext, options: &UpdateOptions) -> Result<String>
    {
        // The marker line goes, whatever its line ending (SPEC-15).
        let mut content: String = fs::read_to_string(&ctx.source)?.split_inclusive('\n').filter(|line| line.trim() != TEMPLATE_MARKER).collect();

        let mut fragments_by_category: HashMap<String, Vec<String>> = HashMap::new();

        // The languages section is always filled, possibly empty, so no placeholder is left over.
        fragments_by_category.entry("languages".to_string()).or_default();

        // Each fragment is fenced, so `update` can find it again.
        for fragment in main_fragments(ctx, options.mission)
        {
            fragments_by_category.entry(fragment.category).or_default().push(parts::fence(&fragment.key, &fragment.text));
        }

        for (category, contents) in &fragments_by_category
        {
            let insertion_point = format!("<!-- {{{}}} -->", category);
            let combined = contents.join("\n\n");
            let replacement = format!("<!-- {{{}}} -->\n\n{}", category, combined);
            content = content.replace(&insertion_point, &replacement);
        }

        Ok(content)
    }
}

#[cfg(test)] mod tests;
