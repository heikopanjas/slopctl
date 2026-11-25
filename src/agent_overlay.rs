//! User-defined agent overlays on top of the shipped agent catalogs
//!
//! Users can add agents that the shipped `agent-defaults.yml` and `templates.yml` do not know,
//! without forking the template repository. Each overlay agent lives in its own directory
//! `agents/<name>/agent.yml`, either in the global slopctl config directory or in the workspace
//! `.slopctl/` directory. A workspace overlay shadows a global overlay of the same name. Overlays are
//! add-only: a name that clashes with a shipped agent is an error.
//!
//! [`load_effective_catalogs`] is the single entry point that merges the shipped catalogs with all
//! overlays. It also hosts the cross-check between the two shipped catalogs, so the rule "an agent must
//! be known to both `templates.yml` and `agent-defaults.yml`" lives in exactly one place.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf}
};

use serde::Deserialize;

use crate::{
    Result,
    agent_defaults::{self, AgentCatalog, AgentDefaultsEntry, PLACEHOLDER_WORKSPACE},
    bom::{self, AgentConfig, TemplateConfig},
    config::{ConfigScope, EffectiveConfig, LayerSpec},
    file_tracker::SLOPCTL_DIR,
    template_layer::{self, TemplateSystems}
};

/// Directory name (below the global config dir or the workspace `.slopctl/`) holding overlay agents
pub const AGENT_OVERLAY_DIR: &str = "agents";

/// File name of the overlay definition inside each agent directory
pub const AGENT_OVERLAY_FILE: &str = "agent.yml";

/// Origin of an overlay agent
#[derive(Debug, Clone)]
pub struct OverlayAgent
{
    /// Agent identifier
    pub name:  String,
    /// Whether the overlay came from the global config dir or the workspace
    pub scope: ConfigScope,
    /// Directory containing `agent.yml` and the agent's source files
    pub dir:   PathBuf
}

/// Shipped catalogs merged with all template layers and overlay agents
#[derive(Debug)]
pub struct EffectiveCatalogs
{
    /// `templates.yml` including template layers and overlay agent sections
    pub templates: TemplateConfig,
    /// `agent-defaults.yml` including template layers and overlay agent entries
    pub agents:    AgentCatalog,
    /// Overlay agents that were merged in, sorted by name
    pub overlays:  Vec<OverlayAgent>,
    /// Template systems (baseline and layers) that make up `templates`, with provenance
    pub systems:   TemplateSystems,
    /// Problems a lenient load skipped over, one message each; callers show them with `Ui::warnings`
    pub warnings:  Vec<String>
}

/// One parsed overlay agent before it is merged into the catalogs
struct LoadedOverlay
{
    agent:    OverlayAgent,
    defaults: AgentDefaultsEntry,
    config:   AgentConfig
}

/// Raw `agent.yml` layout: catalog fields and template fields side by side
///
/// `unknown` must stay last so it only receives keys the two flattened structs did not consume.
#[derive(Deserialize)]
struct AgentOverlayFile
{
    #[serde(flatten)]
    defaults: AgentDefaultsEntry,
    #[serde(flatten)]
    config:   AgentConfig,
    #[serde(flatten)]
    unknown:  BTreeMap<String, serde_yaml::Value>
}

/// Loads the shipped catalogs from `config_dir` and merges template layers and overlays into them
///
/// Pipeline: baseline catalogs, then the configured template layers in precedence order (see
/// [`crate::template_layer`]), then global and workspace overlay agents (add-only).
///
/// # Arguments
///
/// * `config_dir` - Global template cache directory holding `templates.yml` and `agent-defaults.yml`
/// * `workspace` - Workspace root whose `.slopctl/agents/` directory is scanned
///
/// # Errors
///
/// Returns an error if a shipped catalog cannot be loaded, a configured layer is unusable, an
/// overlay is malformed, or an overlay name clashes with a shipped agent.
pub fn load_effective_catalogs(config_dir: &Path, global_dir: Option<&Path>, workspace: &Path) -> Result<EffectiveCatalogs>
{
    let layers = configured_layers(global_dir, workspace)?;
    load_effective_catalogs_from(
        config_dir,
        global_overlay_root(global_dir).as_deref(),
        &workspace.join(SLOPCTL_DIR).join(AGENT_OVERLAY_DIR),
        &layers,
        false,
        Vec::new()
    )
}

/// Like [`load_effective_catalogs`], but a missing shipped catalog file counts as empty
///
/// `remove` uses this so it can still fall back to tracker records after the template cache was
/// cleared. Malformed shipped files and overlays are still errors.
///
/// # Errors
///
/// Returns an error if a shipped catalog exists but is invalid, an overlay is malformed, or an
/// overlay name clashes with a shipped agent. Unusable template layers are skipped and reported
/// in [`EffectiveCatalogs::warnings`].
pub fn load_effective_catalogs_lenient(config_dir: &Path, global_dir: Option<&Path>, workspace: &Path) -> Result<EffectiveCatalogs>
{
    let (layers, warnings) = match configured_layers(global_dir, workspace)
    {
        | Ok(layers) => (layers, Vec::new()),
        | Err(e) => (Vec::new(), vec![format!("Ignoring template layers: {}", e)])
    };
    load_effective_catalogs_from(config_dir, global_overlay_root(global_dir).as_deref(), &workspace.join(SLOPCTL_DIR).join(AGENT_OVERLAY_DIR), &layers, true, warnings)
}

/// Configured template layers for a workspace, in precedence order
///
/// `global_dir` is the global config directory, or `None` to use the workspace config only.
///
/// # Errors
///
/// Returns an error if a config file cannot be parsed or the layer configuration is invalid
pub fn configured_layers(global_dir: Option<&Path>, workspace: &Path) -> Result<Vec<(LayerSpec, ConfigScope)>>
{
    EffectiveConfig::load(global_dir, workspace)?.layers()
}

/// Global overlay root inside the global config directory, if there is one
fn global_overlay_root(global_dir: Option<&Path>) -> Option<PathBuf>
{
    global_dir.map(|dir| dir.join(AGENT_OVERLAY_DIR))
}

fn load_effective_catalogs_from(
    config_dir: &Path, global_root: Option<&Path>, workspace_root: &Path, layers: &[(LayerSpec, ConfigScope)], lenient: bool, mut warnings: Vec<String>
) -> Result<EffectiveCatalogs>
{
    let mut templates = if lenient == true && config_dir.join("templates.yml").exists() == false
    {
        TemplateConfig::default()
    }
    else
    {
        TemplateConfig::load(config_dir)?
    };
    let mut agents = if lenient == true && config_dir.join(agent_defaults::AGENT_DEFAULTS_FILE).exists() == false
    {
        AgentCatalog::default()
    }
    else
    {
        agent_defaults::load_agent_catalog_from_dir(config_dir)?
    };
    let mut systems = template_layer::apply_layers(&mut templates, &mut agents, config_dir, layers, lenient)?;
    warnings.append(&mut systems.warnings);

    // Workspace entries are inserted last so they shadow global ones with the same name.
    let mut loaded = BTreeMap::new();
    if let Some(root) = global_root
    {
        loaded.extend(load_overlay_root(root, ConfigScope::Global)?);
    }
    loaded.extend(load_overlay_root(workspace_root, ConfigScope::Workspace)?);

    let mut overlays = Vec::new();
    for (name, overlay) in loaded
    {
        require!(
            templates.agents.contains_key(&name) == false && agents.agents.iter().any(|entry| entry.name == name) == false,
            Err(anyhow::anyhow!("Overlay agent '{}' ({}) clashes with a shipped agent; overlays are add-only", name, overlay.agent.dir.display()))
        );
        agents.agents.push(overlay.defaults);
        templates.agents.insert(name, overlay.config);
        overlays.push(overlay.agent);
    }

    // Lenient loads (remove, status) must keep working on a catalog that fails this check.
    if lenient == false
    {
        bom::require_unique_skill_sources(&templates)?;
    }

    Ok(EffectiveCatalogs { templates, agents, overlays, systems, warnings })
}

/// Loads every `<root>/<name>/agent.yml`; a missing root yields no overlays
fn load_overlay_root(root: &Path, scope: ConfigScope) -> Result<BTreeMap<String, LoadedOverlay>>
{
    let mut loaded = BTreeMap::new();
    require!(root.is_dir() == true, Ok(loaded));

    let mut entries = crate::utils::read_dir_entries(root)?;
    entries.sort_by_key(|entry| entry.path());

    for entry in entries
    {
        let agent_dir = entry.path();
        if agent_dir.is_dir() == true
        {
            // A name that is not valid UTF-8 cannot match a catalog name; lossy is enough to report it.
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            let file = agent_dir.join(AGENT_OVERLAY_FILE);
            require!(file.is_file() == true, Err(anyhow::anyhow!("Overlay agent directory {} has no {}", agent_dir.display(), AGENT_OVERLAY_FILE)));

            let content = fs::read_to_string(&file)?;
            let (defaults, config) =
                parse_overlay(&content, &dir_name, &agent_dir, scope).map_err(|e| anyhow::anyhow!("Invalid overlay {}: {}", file.display(), e))?;
            loaded.insert(defaults.name.clone(), LoadedOverlay { agent: OverlayAgent { name: defaults.name.clone(), scope, dir: agent_dir }, defaults, config });
        }
    }

    Ok(loaded)
}

/// Parses, validates and rebases one `agent.yml`
fn parse_overlay(content: &str, dir_name: &str, agent_dir: &Path, scope: ConfigScope) -> Result<(AgentDefaultsEntry, AgentConfig)>
{
    let mut mapping: serde_yaml::Mapping = serde_yaml::from_str(content)?;
    let name_key = serde_yaml::Value::String("name".to_string());
    match mapping.get(&name_key)
    {
        | Some(serde_yaml::Value::String(name)) => require!(name == dir_name, Err(anyhow::anyhow!("name '{}' does not match directory name '{}'", name, dir_name))),
        | Some(_) => return Err(anyhow::anyhow!("name must be a string")),
        | None =>
        {
            mapping.insert(name_key, serde_yaml::Value::String(dir_name.to_string()));
        }
    }

    let AgentOverlayFile { defaults, mut config, unknown } = serde_yaml::from_value(serde_yaml::Value::Mapping(mapping))?;
    require!(unknown.is_empty() == true, Err(anyhow::anyhow!("unknown keys: {}", unknown.keys().map(String::as_str).collect::<Vec<_>>().join(", "))));

    agent_defaults::validate_agent_catalog(&AgentCatalog { version: 1, agents: vec![defaults.clone()] })?;

    validate_target(&defaults.prompt_dir, "prompt_dir", scope)?;
    validate_target(&defaults.skill_dir, "skill_dir", scope)?;
    if let Some(dir) = &defaults.userprofile_skill_dir
    {
        validate_target(dir, "userprofile_skill_dir", scope)?;
    }

    let base = std::path::absolute(agent_dir)?;
    for mapping in config.instructions.iter_mut().chain(config.prompts.iter_mut())
    {
        validate_target(&mapping.target, "target", scope)?;
        mapping.source = crate::utils::rebase_source(&mapping.source, &base)?;
    }
    for skill in &mut config.skills
    {
        if let Some(target) = &skill.target
        {
            validate_target(target, "skill target", scope)?;
        }
        skill.source = crate::utils::rebase_source(&skill.source, &base)?;
    }
    for directory in &config.directories
    {
        validate_target(&directory.target, "directory target", scope)?;
    }

    Ok((defaults, config))
}

/// Validates a target placeholder path; workspace overlays may only write below `$workspace`
fn validate_target(target: &str, field: &str, scope: ConfigScope) -> Result<()>
{
    agent_defaults::validate_placeholder_path(target, field)?;
    require!(
        (scope == ConfigScope::Global || target.starts_with(PLACEHOLDER_WORKSPACE) == true) == true,
        Err(anyhow::anyhow!("{} '{}' must start with {} in a workspace overlay", field, target, PLACEHOLDER_WORKSPACE))
    );
    Ok(())
}

impl EffectiveCatalogs
{
    /// Id of the template system that provides `source`; `None` for overlay agent files
    pub fn origin_of(&self, source: &Path) -> Option<&str>
    {
        require!(self.overlays.iter().any(|overlay| source.starts_with(&overlay.dir) == true) == false, None);
        self.systems.origin_of(source)
    }

    /// Returns the overlay record for an agent, if it came from an overlay
    pub fn overlay(&self, name: &str) -> Option<&OverlayAgent>
    {
        self.overlays.iter().find(|overlay| overlay.name == name)
    }

    /// Display label for an agent: the bare name, or the name annotated with its overlay origin
    pub fn agent_label(&self, name: &str) -> String
    {
        match self.overlay(name)
        {
            | Some(overlay) => format!("{} (overlay: {})", name, overlay.scope),
            | None => name.to_string()
        }
    }

    fn in_templates(&self, name: &str) -> bool
    {
        self.templates.agents.contains_key(name)
    }

    fn in_defaults(&self, name: &str) -> bool
    {
        self.agents.agents.iter().any(|entry| entry.name == name)
    }

    /// Fails when an agent is known to only one of the two catalogs
    ///
    /// An agent in neither catalog passes: `remove` still falls back to tracker records for those.
    ///
    /// # Errors
    ///
    /// Returns an error naming the catalog the agent is missing from.
    pub fn require_agent_consistent(&self, agent: &str) -> Result<()>
    {
        match (self.in_templates(agent), self.in_defaults(agent))
        {
            | (true, false) => Err(anyhow::anyhow!(
                "Agent '{}' is defined in templates.yml but missing from agent-defaults.yml.\nRun 'slopctl agents --update' to refresh the agent catalog.",
                agent
            )),
            | (false, true) => Err(anyhow::anyhow!(
                "Agent '{}' is defined in agent-defaults.yml but missing from templates.yml.\nRun 'slopctl templates --update' to refresh the templates.",
                agent
            )),
            | (true, true) | (false, false) => Ok(())
        }
    }

    /// Fails unless an agent is known to both catalogs
    ///
    /// # Errors
    ///
    /// Returns an error listing the available agents when the agent is unknown, or the cross-check
    /// error when it is known to only one catalog.
    pub fn require_known_agent(&self, agent: &str) -> Result<()>
    {
        self.require_agent_consistent(agent)?;
        require!(
            self.in_templates(agent) == true,
            Err(anyhow::anyhow!("Agent '{}' not found in templates.yml.\nAvailable agents: {}", agent, self.available_agents().join(", ")))
        );
        Ok(())
    }

    /// Fails unless the templates catalog defines `lang`
    ///
    /// # Errors
    ///
    /// Returns an error listing the available languages when the language is unknown
    pub fn require_known_language(&self, lang: &str) -> Result<()>
    {
        require!(
            self.templates.languages.contains_key(lang) == true,
            Err(anyhow::anyhow!(
                "Language '{}' not found in templates.yml.\nAvailable languages: {}",
                lang,
                crate::utils::sorted_keys(&self.templates.languages).join(", ")
            ))
        );
        Ok(())
    }

    /// Sorted names of all agents in the templates catalog, including overlays
    fn available_agents(&self) -> Vec<&str>
    {
        crate::utils::sorted_keys(&self.templates.agents)
    }

    /// Describes every agent that is known to only one of the two catalogs
    pub fn catalog_mismatches(&self) -> Vec<String>
    {
        let mut mismatches = Vec::new();
        for name in self.available_agents()
        {
            if self.in_defaults(name) == false
            {
                mismatches.push(format!("Agent '{}' is in templates.yml but missing from agent-defaults.yml", name));
            }
        }
        let mut default_names: Vec<&str> = self.agents.agents.iter().map(|entry| entry.name.as_str()).collect();
        default_names.sort_unstable();
        for name in default_names
        {
            if self.in_templates(name) == false
            {
                mismatches.push(format!("Agent '{}' is in agent-defaults.yml but missing from templates.yml", name));
            }
        }
        mismatches
    }
}

#[cfg(test)] mod tests;
