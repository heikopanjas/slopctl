//! Default filesystem paths and conventions for known AI coding agents
//!
//! Provides a registry of agent-specific paths for workspace detection markers,
//! prompt/command directories, and skill directories. The registry is loaded
//! from `agent-defaults.yml` in the global template cache. There is no
//! compile-time embedded fallback: the catalog is authoritative, matching
//! `templates.yml` and `model-defaults.yml`, and callers must handle a missing
//! or unparsable cache by pointing the user at `slopctl templates --update`.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Result;

/// File name of the agent defaults catalog
pub const AGENT_DEFAULTS_FILE: &str = "agent-defaults.yml";

/// Placeholder for the project workspace root directory
pub const PLACEHOLDER_WORKSPACE: &str = "$workspace";

/// The former home-directory placeholder; slopctl installs only into the workspace, so any path using it is rejected
pub const PLACEHOLDER_USERPROFILE: &str = "$userprofile";

/// Schema version of `agent-defaults.yml` this slopctl reads
///
/// Version 2 dropped `$userprofile` and `userprofile_skill_dir` and made `prompt_dir` optional.
pub const AGENT_CATALOG_VERSION: u32 = 2;

/// Cross-client skill directory per the agentskills.io specification.
///
/// Scanned by Codex, Copilot, OpenCode, Mistral Vibe, Gemini CLI, and Cursor in
/// addition to their native skill directories. Claude Code does **not** read
/// this path — it only scans its own native skill directory.
pub const CROSS_CLIENT_SKILL_DIR: &str = "$workspace/.agents/skills";

/// YAML representation of the agent defaults catalog
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentCatalog
{
    /// Catalog schema version
    #[serde(default = "default_catalog_version")]
    pub version: u32,
    /// Known agent defaults in detection order
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents:  Vec<AgentDefaultsEntry>
}

/// YAML representation of an agent default entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentDefaultsEntry
{
    /// Agent identifier
    pub name:                      String,
    /// Workspace-relative marker directories whose presence indicates this agent is active
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers:                   Vec<String>,
    /// Workspace directory for agent prompts/commands; `None` for agents that read prompts only from the home directory
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_dir:                Option<String>,
    /// Primary skill installation directory, with placeholder prefix
    pub skill_dir:                 String,
    /// Removed in catalog version 2; still parsed so a catalog that sets it is rejected instead of silently ignored
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub userprofile_skill_dir:     Option<String>,
    /// Whether this agent scans `.agents/skills/` in addition to its native skill dir
    pub reads_cross_client_skills: bool
}

fn default_catalog_version() -> u32
{
    AGENT_CATALOG_VERSION
}

/// Load the agent defaults catalog from a template cache directory
///
/// # Errors
///
/// Returns an error if `agent-defaults.yml` is missing, unreadable, unparsable,
/// or fails validation. Callers should point the user at
/// `slopctl templates --update` when this fails.
pub fn load_agent_catalog_from_dir(config_dir: &Path) -> Result<AgentCatalog>
{
    crate::utils::load_catalog(config_dir, AGENT_DEFAULTS_FILE, validate_agent_catalog)
}

/// Parse and validate an agent defaults YAML catalog
///
/// # Errors
///
/// Returns an error if YAML parsing or validation fails.
pub fn parse_agent_catalog(content: &str) -> Result<AgentCatalog>
{
    crate::utils::parse_catalog(content, validate_agent_catalog)
}

/// Validate agent defaults catalog structure and placeholder usage
///
/// # Errors
///
/// Returns an error when required fields are empty, names are duplicated, or
/// path placeholders are unsupported.
pub fn validate_agent_catalog(catalog: &AgentCatalog) -> Result<()>
{
    let names: Vec<&str> = catalog.agents.iter().map(|agent| agent.name.as_str()).collect();
    crate::utils::validate_named_entries(catalog.version, &names, &crate::utils::CatalogKind {
        catalog:   "agent defaults",
        entry:     "agent",
        duplicate: "agent defaults entry",
        version:   AGENT_CATALOG_VERSION,
        command:   "agents"
    })?;

    for agent in &catalog.agents
    {
        require!(agent.markers.is_empty() == false, Err(anyhow::anyhow!("agent '{}' must declare at least one marker", agent.name)));
        require!(
            agent.userprofile_skill_dir.is_none() == true,
            Err(anyhow::anyhow!("agent '{}'.userprofile_skill_dir is no longer supported: slopctl installs only into the workspace", agent.name))
        );
        if let Some(prompt_dir) = &agent.prompt_dir
        {
            validate_placeholder_path(prompt_dir, &format!("agent '{}'.prompt_dir", agent.name))?;
        }
        validate_placeholder_path(&agent.skill_dir, &format!("agent '{}'.skill_dir", agent.name))?;

        for marker in &agent.markers
        {
            validate_marker_path(marker, &agent.name)?;
        }
    }

    Ok(())
}

fn get_catalog_entry<'a>(catalog: &'a AgentCatalog, agent: &str) -> Option<&'a AgentDefaultsEntry>
{
    catalog.agents.iter().find(|entry| entry.name == agent)
}

/// Get the skill installation directory for an agent from a specific catalog
pub fn get_skill_dir_from_catalog<'a>(catalog: &'a AgentCatalog, agent: &str) -> Option<&'a str>
{
    get_catalog_entry(catalog, agent).map(|entry| entry.skill_dir.as_str())
}

/// Get the prompt installation directory for an agent from a specific catalog
pub fn get_prompt_dir_from_catalog<'a>(catalog: &'a AgentCatalog, agent: &str) -> Option<&'a str>
{
    get_catalog_entry(catalog, agent).and_then(|entry| entry.prompt_dir.as_deref())
}

/// Return whether an agent scans `.agents/skills/` according to a specific catalog
pub fn reads_cross_client_skills_from_catalog(catalog: &AgentCatalog, agent: &str) -> bool
{
    get_catalog_entry(catalog, agent).is_none_or(|entry| entry.reads_cross_client_skills)
}

/// Return workspace marker directories for an agent from a specific catalog
pub fn get_workspace_marker_dirs_from_catalog(catalog: &AgentCatalog, agent: &str, workspace: &Path) -> Vec<PathBuf>
{
    get_catalog_entry(catalog, agent).map(|entry| entry.markers.iter().map(|marker| workspace.join(marker)).collect()).unwrap_or_default()
}

/// Return the workspace marker directories of every agent in a catalog
pub fn all_workspace_marker_dirs(catalog: &AgentCatalog, workspace: &Path) -> Vec<PathBuf>
{
    catalog.agents.iter().flat_map(|entry| entry.markers.iter().map(|marker| workspace.join(marker))).collect()
}

/// Agents whose marker directory exists in the workspace
///
/// A marker is only a hint that the agent app ran here; it never makes an agent installed
/// (SPEC-19). Only `status` uses this, to show detected agents that are not installed.
pub fn detect_agents_by_markers(catalog: &AgentCatalog, workspace: &Path) -> Vec<String>
{
    let mut found = Vec::new();
    for agent in &catalog.agents
    {
        for marker in &agent.markers
        {
            if workspace.join(marker).exists() == true
            {
                found.push(agent.name.clone());
                break;
            }
        }
    }
    found
}

/// Checks that a catalog path lies in the workspace: it must start with `$workspace`
///
/// # Errors
///
/// Returns an error for an empty path, a `$userprofile` path, or any other root
pub(crate) fn validate_placeholder_path(path: &str, field: &str) -> Result<()>
{
    require!(path.trim().is_empty() == false, Err(anyhow::anyhow!("{} cannot be empty", field)));
    reject_userprofile(path, field)?;
    require!(path.starts_with(PLACEHOLDER_WORKSPACE) == true, Err(anyhow::anyhow!("{} must start with {}", field, PLACEHOLDER_WORKSPACE)));
    Ok(())
}

/// Fails when a catalog path uses the removed `$userprofile` placeholder
///
/// # Errors
///
/// Returns an error naming `what` and explaining that slopctl installs only into the workspace
pub(crate) fn reject_userprofile(path: &str, what: &str) -> Result<()>
{
    require!(
        path.starts_with(PLACEHOLDER_USERPROFILE) == false,
        Err(anyhow::anyhow!("{} '{}' uses {}, which is no longer supported: slopctl installs only into the workspace", what, path, PLACEHOLDER_USERPROFILE))
    );
    Ok(())
}

fn validate_marker_path(marker: &str, agent_name: &str) -> Result<()>
{
    require!(marker.trim().is_empty() == false, Err(anyhow::anyhow!("agent '{}' has an empty marker path", agent_name)));
    require!(marker.contains('$') == false, Err(anyhow::anyhow!("agent '{}' marker '{}' must not contain placeholders", agent_name, marker)));
    let path = Path::new(marker);
    require!(path.is_absolute() == false, Err(anyhow::anyhow!("agent '{}' marker '{}' must be relative", agent_name, marker)));
    require!(marker.contains(':') == false, Err(anyhow::anyhow!("agent '{}' marker '{}' must be a relative directory path", agent_name, marker)));

    for component in path.components()
    {
        match component
        {
            | Component::Normal(_) =>
            {}
            | _ => return Err(anyhow::anyhow!("agent '{}' marker '{}' must not escape the workspace", agent_name, marker))
        }
    }

    require!(path.extension().is_none() == true, Err(anyhow::anyhow!("agent '{}' marker '{}' must be a directory path, not a file", agent_name, marker)));

    Ok(())
}

/// Resolve a placeholder path to an absolute filesystem path
///
/// Replaces the `$workspace` prefix with `workspace`; any other string is treated as a literal
/// path. Catalog loading rejects every other root, so resolved catalog paths lie in the workspace.
///
/// # Arguments
///
/// * `raw` - Placeholder path
/// * `workspace` - Absolute path to the project workspace root
pub fn resolve_placeholder_path(raw: &str, workspace: &Path) -> PathBuf
{
    match raw.strip_prefix(PLACEHOLDER_WORKSPACE)
    {
        | Some(suffix) => workspace.join(suffix.trim_start_matches('/').trim_start_matches('\\')),
        | None => PathBuf::from(raw)
    }
}

/// Return the workspace skill directory of every agent in the catalog, plus the cross-client directory
///
/// `remove` searches these for skill files; marker directories play no part (SPEC-19), and
/// the deletion gate keeps every untracked file found here.
pub fn get_workspace_skill_search_dirs_from_catalog(catalog: &AgentCatalog, workspace: &Path) -> Vec<PathBuf>
{
    let mut dirs: Vec<PathBuf> = catalog.agents.iter().map(|agent| resolve_placeholder_path(&agent.skill_dir, workspace)).collect();

    let cross_client = resolve_placeholder_path(CROSS_CLIENT_SKILL_DIR, workspace);
    if dirs.contains(&cross_client) == false
    {
        dirs.push(cross_client);
    }

    dirs
}

#[cfg(test)] mod tests;
