//! Configuration management for slopctl
//!
//! Supports two scopes:
//! - **Workspace** — `<workspace>/.slopctl/config.yml` (next to `tracker.yml`)
//! - **Global** — `$XDG_CONFIG_HOME/slopctl/config.yml` or `$HOME/.config/slopctl/config.yml`
//!
//! Consumer commands read an *effective* config that merges both scopes with
//! per-key Git-style precedence: workspace wins, global is the fallback.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt, fs,
    path::{Path, PathBuf}
};

use serde::{Deserialize, Serialize};

use crate::{Result, file_tracker::SLOPCTL_DIR};

/// Which configuration file an operation targets
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigScope
{
    Global,
    Workspace
}

impl fmt::Display for ConfigScope
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result
    {
        match self
        {
            | Self::Global => write!(f, "global"),
            | Self::Workspace => write!(f, "workspace")
        }
    }
}

/// Configuration structure for slopctl
///
/// Uses dotted keys following the convention `<command>.<parameter>`,
/// e.g. `templates.uri`, `agents.ref`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config
{
    #[serde(default)]
    pub templates:             TemplatesConfig,
    #[serde(default)]
    pub agents:                CatalogSourceConfig,
    /// The `models` section, retired in v27.0.0: read so it only warns, never written back
    #[serde(default, rename = "models", skip_serializing)]
    pub(crate) retired_models: Option<serde_yaml::Value>,
    /// The `merge` section, retired in v27.0.0: read so it only warns, never written back
    #[serde(default, rename = "merge", skip_serializing)]
    pub(crate) retired_merge:  Option<serde_yaml::Value>,
    /// Custom mission statement for AGENTS.md (SPEC-16); only the workspace configuration's counts
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission:               Option<String>
}

/// Configuration for the `templates` command
///
/// `uri` and `fallback_uri` may be either a remote URL (e.g.
/// `https://github.com/owner/repo/tree/branch/templates`) or a local
/// filesystem path (e.g. `/path/to/templates` or `~/work/templates`).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplatesConfig
{
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri:          Option<String>,
    #[serde(rename = "fallbackUri", skip_serializing_if = "Option::is_none")]
    pub fallback_uri: Option<String>,
    /// Branch or tag of a git `uri` (the remote's default branch when unset)
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub git_ref:      Option<String>,
    /// Subdirectory of `uri` holding `templates.yml`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path:         Option<String>,
    /// Additional template systems stacked on the baseline, in precedence order (later wins)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers:       Vec<LayerSpec>
}

/// One additional template system (layer) configured under `templates.layers`
///
/// `uri` accepts everything `templates.uri` does (local path, GitHub tree URL) plus git URLs.
/// `ref` and `path` select a branch/tag and a subdirectory; `ref` applies to git URLs only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerSpec
{
    pub id:      String,
    pub uri:     String,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path:    Option<String>
}

/// Config key prefix for template layers: `templates.layers.<id>.<field>`
const LAYER_KEY_PREFIX: &str = "templates.layers.";

/// Layer fields settable through `templates.layers.<id>.<field>`
const LAYER_FIELDS: [&str; 3] = ["uri", "ref", "path"];

/// Every single-value config key, in display order
const SCALAR_KEYS: [&str; 9] =
    ["templates.uri", "templates.fallbackUri", "templates.ref", "templates.path", "agents.uri", "agents.fallbackUri", "agents.ref", "agents.path", "mission"];

/// Config sections whose `uri` can carry a `ref` and a `path` from the same scope
const SOURCE_SECTIONS: [&str; 2] = ["templates", "agents"];

/// Config sections retired in v27.0.0 together with `merge`, `doctor --smart` and the model catalog
pub(crate) const RETIRED_SECTIONS: [&str; 2] = ["merge", "models"];

/// How the layer keys appear in the list of valid keys, right after the `templates.*` scalars
const LAYER_KEY_HELP: [&str; 3] = ["templates.layers.<id>.uri", "templates.layers.<id>.ref", "templates.layers.<id>.path"];

/// Returns true when `id` is a valid template system id (`[a-z0-9_-]+`)
pub fn is_valid_system_id(id: &str) -> bool
{
    id.is_empty() == false && id.bytes().all(|b| b.is_ascii_lowercase() == true || b.is_ascii_digit() == true || b == b'-' || b == b'_')
}

/// Splits `templates.layers.<id>[.<field>]` into `(id, field)`; `None` for any other key
fn parse_layer_key(key: &str) -> Option<(&str, Option<&str>)>
{
    let rest = key.strip_prefix(LAYER_KEY_PREFIX)?;
    match rest.split_once('.')
    {
        | Some((id, field)) => Some((id, Some(field))),
        | None => Some((rest, None))
    }
}

/// Source of the agent defaults catalog: the `agents` section
///
/// `uri` and `fallback_uri` take what `templates.uri` takes: a local path, a GitHub tree URL or a
/// git URL. `ref` and `path` select a branch/tag (git only) and the directory holding the file
/// (SPEC-07).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogSourceConfig
{
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri:          Option<String>,
    #[serde(rename = "fallbackUri", skip_serializing_if = "Option::is_none")]
    pub fallback_uri: Option<String>,
    /// Branch or tag of a git `uri` (the remote's default branch when unset)
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub git_ref:      Option<String>,
    /// Subdirectory of `uri` holding the catalog file
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path:         Option<String>
}

impl Config
{
    /// The retired sections (`merge`, `models`) this file still sets something in; they are ignored and dropped on the next save
    ///
    /// Older versions wrote every section, so an empty one (`merge: {}`) only means nothing was set
    /// and is not reported.
    pub fn retired_sections(&self) -> Vec<&'static str>
    {
        // A blank section (`merge:`) deserializes as `None`, so only an empty mapping needs skipping.
        let set = |value: &serde_yaml::Value| value.as_mapping().is_some_and(serde_yaml::Mapping::is_empty) == false;
        [(RETIRED_SECTIONS[0], &self.retired_merge), (RETIRED_SECTIONS[1], &self.retired_models)]
            .into_iter()
            .filter(|(_, value)| value.as_ref().is_some_and(set) == true)
            .map(|(section, _)| section)
            .collect()
    }

    // ── path helpers ──────────────────────────────────────────────

    /// Returns the **global** slopctl config directory
    ///
    /// Uses `$XDG_CONFIG_HOME/slopctl` if `xdg_config` (the value of `XDG_CONFIG_HOME`) is set,
    /// otherwise `<home>/.config/slopctl`. Called once, in `TemplateManager::new`.
    pub fn get_global_dir(home: &Path, xdg_config: Option<String>) -> PathBuf
    {
        xdg_config.map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("slopctl")
    }

    /// Returns the path of the **global** config file inside a global config directory
    pub fn global_path_in(global_dir: &Path) -> PathBuf
    {
        global_dir.join("config.yml")
    }

    /// Returns the path to the **workspace-local** config file
    pub fn get_workspace_path(workspace: &Path) -> PathBuf
    {
        workspace.join(SLOPCTL_DIR).join("config.yml")
    }

    // ── load / save (global) ──────────────────────────────────────

    /// Load the global configuration file from `global_dir` (returns default if missing)
    pub fn load_global(global_dir: &Path) -> Result<Self>
    {
        Self::load_from(&Self::global_path_in(global_dir))
    }

    /// Save to the global configuration file in `global_dir`
    pub fn save_global(&self, global_dir: &Path) -> Result<()>
    {
        Self::save_to(self, &Self::global_path_in(global_dir))
    }

    // ── load / save (workspace) ───────────────────────────────────

    /// Load the workspace-local configuration file (returns default if missing)
    pub fn load_workspace(workspace: &Path) -> Result<Self>
    {
        let path = Self::get_workspace_path(workspace);
        Self::load_from(&path)
    }

    /// Save to the workspace-local configuration file
    pub fn save_workspace(&self, workspace: &Path) -> Result<()>
    {
        let path = Self::get_workspace_path(workspace);
        Self::save_to(self, &path)
    }

    // ── internal helpers ──────────────────────────────────────────

    fn load_from(path: &Path) -> Result<Self>
    {
        require!(path.exists() == true, Ok(Self::default()));

        // A file that exists but does not parse is an error in every command, never ignored (SPEC-01).
        crate::utils::read_yaml(path).map_err(|e| anyhow::anyhow!("Invalid configuration file {}: {}", path.display(), e))
    }

    fn save_to(&self, path: &Path) -> Result<()>
    {
        // `with_file_name("")` is the parent directory without an `Option` (empty for a bare file name).
        fs::create_dir_all(path.with_file_name("")).and_then(|()| crate::utils::write_yaml(path, self))?;
        Ok(())
    }

    /// Get a value by dotted key (e.g., "templates.uri")
    ///
    /// Returns None if key doesn't exist or path is invalid
    pub fn get(&self, key: &str) -> Option<String>
    {
        if let Some((id, field)) = parse_layer_key(key)
        {
            let layer = self.templates.layers.iter().find(|layer| layer.id == id)?;
            // The bare `templates.layers.<id>` key reads as the layer's uri so it can be deleted as a whole.
            return match field.unwrap_or("uri")
            {
                | "uri" => Some(layer.uri.clone()),
                | "ref" => layer.git_ref.clone(),
                | "path" => layer.path.clone(),
                | _ => None
            };
        }

        self.scalar(key).cloned().flatten()
    }

    /// Set a value by dotted key (e.g., "templates.uri")
    ///
    /// Returns error if key is not recognized
    pub fn set(&mut self, key: &str, value: &str) -> Result<()>
    {
        if let Some((id, field)) = parse_layer_key(key)
        {
            return self.set_layer_field(key, id, field, value);
        }

        *self.scalar_mut(key)? = Some(value.to_string());
        Ok(())
    }

    /// Checks a key before `config --set` stores a value under it in this scope (SPEC-02)
    ///
    /// A layer id must not be defined in the `other_scope` configuration, where it would make every
    /// command fail on the duplicate. Every source key takes git URLs since SPEC-07.
    ///
    /// # Errors
    ///
    /// Returns an error describing why the value is refused
    pub fn check_value(key: &str, other_scope: &Config) -> Result<()>
    {
        let duplicate = parse_layer_key(key).filter(|(id, _)| other_scope.templates.layers.iter().any(|layer| layer.id == *id) == true);
        require!(
            duplicate.is_none() == true,
            Err(anyhow::anyhow!(
                "Template layer '{}' is already defined in the other configuration scope; layer ids must be unique",
                duplicate.map(|(id, _)| id).unwrap_or_default()
            ))
        );
        Ok(())
    }

    /// Unset (remove) a value by dotted key
    ///
    /// Returns error if key is not recognized
    pub fn unset(&mut self, key: &str) -> Result<()>
    {
        if let Some((id, field)) = parse_layer_key(key)
        {
            let position = self.templates.layers.iter().position(|layer| layer.id == id).ok_or_else(|| anyhow::anyhow!("No template layer '{}' configured", id))?;
            match field
            {
                | None | Some("uri") =>
                {
                    self.templates.layers.remove(position);
                }
                | Some("ref") => self.templates.layers[position].git_ref = None,
                | Some("path") => self.templates.layers[position].path = None,
                | Some(_) => return Err(anyhow::anyhow!("Unknown config key: {}", key))
            }
            return Ok(());
        }

        *self.scalar_mut(key)? = None;
        Ok(())
    }

    /// List all configuration values as key-value pairs
    ///
    /// Returns a HashMap of dotted keys to their values
    pub fn list(&self) -> HashMap<String, String>
    {
        self.keys().into_iter().filter_map(|key| self.get(&key).map(|value| (key, value))).collect()
    }

    /// Every key that can hold a value in this config, set or not
    ///
    /// The single-value keys in display order, then the `uri`, `ref` and `path` keys of each configured
    /// template layer; layer ids that are not configured have no keys yet.
    pub fn keys(&self) -> Vec<String>
    {
        let layer_keys = self.templates.layers.iter().flat_map(|layer| LAYER_FIELDS.iter().map(move |field| format!("{}{}.{}", LAYER_KEY_PREFIX, layer.id, field)));
        SCALAR_KEYS.iter().map(|key| key.to_string()).chain(layer_keys).collect()
    }

    /// Sets one field of a template layer; `uri` on an unknown id appends a new layer
    fn set_layer_field(&mut self, key: &str, id: &str, field: Option<&str>, value: &str) -> Result<()>
    {
        let field = field.ok_or_else(|| anyhow::anyhow!("Config key '{}' needs a field: {}", key, LAYER_FIELDS.join(", ")))?;
        require!(LAYER_FIELDS.contains(&field) == true, Err(anyhow::anyhow!("Unknown config key: {}", key)));
        require!(is_valid_system_id(id) == true, Err(anyhow::anyhow!("Invalid template layer id '{}': use lowercase letters, digits, '-' and '_'", id)));

        let position = match self.templates.layers.iter().position(|layer| layer.id == id)
        {
            | Some(position) => position,
            | None =>
            {
                require!(field == "uri", Err(anyhow::anyhow!("Template layer '{}' does not exist; set {}{}.uri first", id, LAYER_KEY_PREFIX, id)));
                self.templates.layers.push(LayerSpec { id: id.to_string(), ..Default::default() });
                self.templates.layers.len() - 1
            }
        };

        let layer = &mut self.templates.layers[position];
        match field
        {
            | "uri" => layer.uri = value.to_string(),
            | "ref" => layer.git_ref = Some(value.to_string()),
            | _ => layer.path = Some(value.to_string())
        }
        Ok(())
    }

    /// Get list of all valid config keys
    pub fn valid_keys() -> Vec<&'static str>
    {
        let (templates, others) = SCALAR_KEYS.split_at(4);
        templates.iter().chain(&LAYER_KEY_HELP).chain(others).copied().collect()
    }

    /// The field behind a single-value key; `None` for an unknown key
    fn scalar(&self, key: &str) -> Option<&Option<String>>
    {
        match key
        {
            | "templates.uri" => Some(&self.templates.uri),
            | "templates.fallbackUri" => Some(&self.templates.fallback_uri),
            | "templates.ref" => Some(&self.templates.git_ref),
            | "templates.path" => Some(&self.templates.path),
            | "agents.uri" => Some(&self.agents.uri),
            | "agents.fallbackUri" => Some(&self.agents.fallback_uri),
            | "agents.ref" => Some(&self.agents.git_ref),
            | "agents.path" => Some(&self.agents.path),
            | "mission" => Some(&self.mission),
            | _ => None
        }
    }

    /// The field behind a single-value key, for writing
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown key, naming the retirement for a key of a retired section
    fn scalar_mut(&mut self, key: &str) -> Result<&mut Option<String>>
    {
        match key
        {
            | "templates.uri" => Ok(&mut self.templates.uri),
            | "templates.fallbackUri" => Ok(&mut self.templates.fallback_uri),
            | "templates.ref" => Ok(&mut self.templates.git_ref),
            | "templates.path" => Ok(&mut self.templates.path),
            | "agents.uri" => Ok(&mut self.agents.uri),
            | "agents.fallbackUri" => Ok(&mut self.agents.fallback_uri),
            | "agents.ref" => Ok(&mut self.agents.git_ref),
            | "agents.path" => Ok(&mut self.agents.path),
            | "mission" => Ok(&mut self.mission),
            | _ => Err(retired_key(key).unwrap_or_else(|| anyhow::anyhow!("Unknown config key: {}", key)))
        }
    }
}

/// The error for a key of a section retired in v27.0.0; `None` for any other key
fn retired_key(key: &str) -> Option<anyhow::Error>
{
    let section = key.split('.').next().filter(|section| RETIRED_SECTIONS.contains(section) == true)?;
    Some(anyhow::anyhow!(
        "'{}' belongs to the '{}' section, which was retired in v27.0.0 with 'slopctl merge' and the model catalog; slopctl no longer calls an LLM",
        key,
        section
    ))
}

/// A catalog source resolved from config (see [`EffectiveConfig::configured_source`])
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredSource
{
    pub uri:     String,
    pub git_ref: Option<String>,
    pub path:    Option<String>
}

/// Merged view of workspace + global config with per-key precedence
///
/// For every key the workspace value wins; if not set there, the global
/// value is returned.  Consumer commands (`templates --update`, `agents --update`, `init`)
/// use this to read configuration.
pub struct EffectiveConfig
{
    pub workspace: Config,
    pub global:    Config
}

impl EffectiveConfig
{
    /// Load the workspace config and, when `global_dir` is given, the global config
    ///
    /// `global_dir` comes from [`Config::get_global_dir`] once per process (see
    /// `TemplateManager::new`); `None` means no global configuration, as in tests.
    pub fn load(global_dir: Option<&Path>, workspace: &Path) -> Result<Self>
    {
        let ws = Config::load_workspace(workspace)?;
        let gl = match global_dir
        {
            | Some(dir) => Config::load_global(dir)?,
            | None => Config::default()
        };
        Ok(Self { workspace: ws, global: gl })
    }

    /// Get a value with workspace-wins-over-global precedence
    pub fn get(&self, key: &str) -> Option<String>
    {
        self.workspace.get(key).or_else(|| self.global.get(key))
    }

    /// Get a value together with its origin scope
    pub fn get_with_origin(&self, key: &str) -> Option<(String, ConfigScope)>
    {
        if let Some(v) = self.workspace.get(key)
        {
            Some((v, ConfigScope::Workspace))
        }
        else
        {
            self.global.get(key).map(|v| (v, ConfigScope::Global))
        }
    }

    /// The configured source of `section` (`templates` or `agents`): its `uri` with `ref` and `path`
    ///
    /// `ref` and `path` are read from the same scope as `uri`, so a workspace uri is never combined
    /// with a global path meant for a different source. `None` when the section's `uri` is not set.
    pub fn configured_source(&self, section: &str) -> Option<ConfiguredSource>
    {
        let (uri, scope) = self.get_with_origin(&format!("{}.uri", section))?;
        let config = match scope
        {
            | ConfigScope::Workspace => &self.workspace,
            | ConfigScope::Global => &self.global
        };
        Some(ConfiguredSource { uri, git_ref: config.get(&format!("{}.ref", section)), path: config.get(&format!("{}.path", section)) })
    }

    /// Configured template layers of a workspace, in precedence order
    ///
    /// Loads the workspace config and, with `global_dir`, the global config, then calls [`Self::layers`].
    ///
    /// # Errors
    ///
    /// Returns an error if a config file cannot be parsed or the layer configuration is invalid
    pub fn configured_layers(global_dir: Option<&Path>, workspace: &Path) -> Result<Vec<(LayerSpec, ConfigScope)>>
    {
        Self::load(global_dir, workspace)?.layers()
    }

    /// Configured template layers in precedence order: global layers, then workspace layers
    ///
    /// Unlike scalar keys, layers from both scopes are concatenated rather than shadowed.
    ///
    /// # Errors
    ///
    /// Returns an error if a layer id is invalid, a layer has no uri, or the same id is configured
    /// in both scopes (the layer cache is keyed by id)
    pub fn layers(&self) -> Result<Vec<(LayerSpec, ConfigScope)>>
    {
        let mut layers: Vec<(LayerSpec, ConfigScope)> = Vec::new();
        for (scope, config) in [(ConfigScope::Global, &self.global), (ConfigScope::Workspace, &self.workspace)]
        {
            for layer in &config.templates.layers
            {
                require!(is_valid_system_id(&layer.id) == true, Err(anyhow::anyhow!("Invalid template layer id '{}' in {} config", layer.id, scope)));
                require!(layer.uri.is_empty() == false, Err(anyhow::anyhow!("Template layer '{}' in {} config has no uri", layer.id, scope)));
                require!(
                    layers.iter().any(|(existing, _)| existing.id == layer.id) == false,
                    Err(anyhow::anyhow!("Template layer '{}' is configured more than once (global and workspace); ids must be unique", layer.id))
                );
                layers.push((layer.clone(), scope));
            }
        }
        Ok(layers)
    }

    /// Listed keys whose value has no effect (SPEC-02), each with the `uri` key it depends on
    ///
    /// `<section>.ref` and `<section>.path` count only in the scope that sets `<section>.uri` (see
    /// [`Self::configured_source`]); listed from any other scope, or without that `uri`, they are inactive.
    pub fn inactive_keys(&self) -> Vec<(String, String)>
    {
        self.list_with_origin()
            .into_iter()
            .filter_map(|(key, (_, scope))| {
                let (section, field) = key.split_once('.').unwrap_or((key.as_str(), ""));
                let uri_key = format!("{}.uri", section);
                let inactive = SOURCE_SECTIONS.contains(&section) == true &&
                    ["ref", "path"].contains(&field) == true &&
                    self.get_with_origin(&uri_key).map(|(_, uri_scope)| uri_scope) != Some(scope);
                inactive.then_some((key, uri_key))
            })
            .collect()
    }

    /// Every key either scope can hold a value for, set or not, sorted and without duplicates
    pub fn keys(&self) -> BTreeSet<String>
    {
        self.global.keys().into_iter().chain(self.workspace.keys()).collect()
    }

    /// Merged list of all set keys with their origin scope (deterministic order)
    pub fn list_with_origin(&self) -> BTreeMap<String, (String, ConfigScope)>
    {
        let mut map = BTreeMap::new();

        for (k, v) in self.global.list()
        {
            map.insert(k, (v, ConfigScope::Global));
        }
        for (k, v) in self.workspace.list()
        {
            map.insert(k, (v, ConfigScope::Workspace));
        }

        map
    }
}

#[cfg(test)] mod tests;
