//! Template engine for slopctl
//!
//! This module provides the `TemplateEngine` struct and supporting types for
//! template generation, fragment merging, and placeholder resolution.
//! Follows the agents.md standard: one AGENTS.md file that works across all agents.

use std::{
    collections::HashSet,
    path::{Path, PathBuf}
};

use crate::{file_tracker::Provenance, github, ui::Ui};

pub(crate) mod markers;
mod resolve;
mod skills;

pub use markers::{TEMPLATE_MARKER, file_contains_changelog_marker, is_changelog_protected, is_file_customized};
pub(crate) use markers::{join_at_changelog, split_at_changelog};
pub use resolve::{ResolvedContent, ResolvedFile, ResolvedFiles, TemplateContext};
use skills::Resolution;

/// File name of the main instructions file in the workspace root
pub const AGENTS_MD: &str = "AGENTS.md";

/// Selectors for partial workspace refresh (`slopctl update --file` / `--skill`)
pub struct PartialSelectors<'a>
{
    /// Workspace-relative or absolute file paths to refresh
    pub files:  &'a HashSet<String>,
    /// Skill directory names to refresh
    pub skills: &'a HashSet<String>
}

/// Options for the template update operation
///
/// Aggregates CLI parameters that are passed through the update call chain.
#[derive(Clone, Copy, Default)]
pub struct UpdateOptions<'a>
{
    /// Programming language or framework identifier (None = no language setup)
    pub lang:                Option<&'a str>,
    /// AI coding agent identifier (None = no agent-specific files)
    pub agent:               Option<&'a str>,
    /// Custom mission statement to override template default
    pub mission:             Option<&'a str>,
    /// Force overwrite of local modifications without warning
    pub force:               bool,
    /// Preview changes without applying them
    pub dry_run:             bool,
    /// When set, resolve only matching files and/or skills (partial update command)
    pub partial:             Option<&'a PartialSelectors<'a>>,
    /// When true, read only from the global template cache (no remote fetches)
    pub local_cache_only:    bool,
    /// Languages the workspace tracker records, for hydrating a native-only agent's skills
    pub installed_languages: &'a [String]
}

impl UpdateOptions<'_>
{
    /// Provenance of AGENTS.md: owned by the requested language and agent, category `main`, no origin
    pub fn main_provenance(&self) -> Provenance
    {
        Provenance {
            lang:     self.lang.into_iter().map(str::to_string).collect(),
            agent:    self.agent.into_iter().map(str::to_string).collect(),
            category: "main".to_string(),
            origin:   None
        }
    }
}

/// Template engine for slopctl (agents.md standard)
///
/// Handles template generation, fragment merging, placeholder resolution,
/// and skill installation. Supports V2-V4 template formats.
pub struct TemplateEngine
{
    config_dir: PathBuf,
    github:     github::GitHub,
    workspace:  PathBuf,
    home:       PathBuf,
    ui:         Ui
}

impl TemplateEngine
{
    /// Creates an engine for a manager's template cache, GitHub access, workspace, home directory, and output sink
    pub fn new(manager: &crate::TemplateManager) -> Self
    {
        Self {
            config_dir: manager.config_dir.clone(),
            github:     manager.github.clone(),
            workspace:  manager.workspace.clone(),
            home:       manager.home.clone(),
            ui:         manager.ui.clone()
        }
    }

    /// Returns the path to the global template storage directory
    pub fn config_dir(&self) -> &Path
    {
        &self.config_dir
    }
}

#[cfg(test)] mod tests;
