//! Bill of Materials (BoM) functionality for template file management

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf
};

use serde::{Deserialize, Serialize};

use crate::Result;

/// File mapping with source and target paths
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileMapping
{
    pub source: String,
    pub target: String
}

/// Directory entry that an agent declares for creation during install
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryEntry
{
    pub target: String
}

/// Agent configuration with instructions, prompts, skills, and directories
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AgentConfig
{
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instructions: Vec<FileMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompts:      Vec<FileMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills:       Vec<SkillDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directories:  Vec<DirectoryEntry>
}

/// An agent section of `templates.yml`: the fields of [`AgentConfig`], with unknown keys rejected (SPEC-04)
///
/// `AgentConfig` itself cannot deny unknown fields: agent overlays flatten it next to the
/// agent-defaults fields and catch the leftover keys themselves.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentSection
{
    #[serde(default)]
    instructions: Vec<FileMapping>,
    #[serde(default)]
    prompts:      Vec<FileMapping>,
    #[serde(default)]
    skills:       Vec<SkillDefinition>,
    #[serde(default)]
    directories:  Vec<DirectoryEntry>
}

/// Deserializes the `agents` section, rejecting unknown keys in every agent
fn deserialize_agent_sections<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<HashMap<String, AgentConfig>, D::Error>
{
    let sections: HashMap<String, AgentSection> = HashMap::deserialize(deserializer)?;
    Ok(sections
        .into_iter()
        .map(|(name, section)| {
            (name, AgentConfig { instructions: section.instructions, prompts: section.prompts, skills: section.skills, directories: section.directories })
        })
        .collect())
}

/// Language configuration with files, optional includes, and optional skills
///
/// Languages can include shared file groups or other languages via `includes`.
/// Resolution order: included files first (depth-first), then own `files`.
/// Skills are placed for every installed language: into the shared skill directories of the
/// installed agents (`crate::placement`). Skills from included `shared` groups and included
/// languages are propagated (e.g. a framework language inherits its base language's skills).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageConfig
{
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub includes: Vec<String>,
    #[serde(default)]
    pub files:    Vec<FileMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills:   Vec<SkillDefinition>
}

/// Shared file group with files and optional skills
///
/// Shared groups are referenced by languages via `includes`. When a language
/// includes a shared group, the group's files are prepended and its skills
/// are propagated to the language's resolved skill list.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedConfig
{
    #[serde(default)]
    pub files:  Vec<FileMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<SkillDefinition>
}

/// Integration configuration with files
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntegrationConfig
{
    pub files: Vec<FileMapping>
}

/// Main file configuration
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MainConfig
{
    pub source: String,
    pub target: String
}

/// Skill definition used in agents, languages, and top-level skills sections
///
/// Skills are directories containing SKILL.md + optional supporting files.
/// The skill name is derived from the last path component of `source` (which
/// must match the SKILL.md `name` frontmatter per the agentskills.io spec).
/// The optional `target` field overrides the default install directory:
/// - Absent or `"$workspace"`: placement decides (`crate::placement`): the shared skill directories for top-level and language skills, the agent's own skill dir for
///   agent skills
/// - Any full path (e.g. `"$workspace/.agents/skills"`): resolved as-is
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillDefinition
{
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>
}

impl SkillDefinition
{
    /// Derives the skill name from the last path component of `source`.
    ///
    /// For local paths returns the final path component. For GitHub URLs the last component is
    /// typically the repo name, but `discover_skills()` overrides this with
    /// the actual in-repo directory name (which matches the SKILL.md `name`
    /// frontmatter per the agentskills.io spec).
    pub fn derive_name(&self) -> &str
    {
        self.source.rsplit(['/', '\\']).next().filter(|s| s.is_empty() == false).unwrap_or(&self.source)
    }
}

/// Default version for templates.yml (used when version field is missing)
///
/// Switched to version 5 in v12.0.0 (extensive skill handling improvements)
fn default_version() -> u32
{
    5
}

/// Template configuration structure parsed from templates.yml
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateConfig
{
    #[serde(default = "default_version")]
    pub version:     u32,
    /// Template system id; required for layers, optional for the baseline (see `template_layer`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id:          Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main:        Option<MainConfig>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty", deserialize_with = "deserialize_agent_sections")]
    pub agents:      HashMap<String, AgentConfig>,
    // Defaulted so a layer may ship only skills or agents.
    #[serde(default)]
    pub languages:   HashMap<String, LanguageConfig>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub shared:      HashMap<String, SharedConfig>,
    // BTreeMap keeps '$instructions' fragment order deterministic across runs (HashMap iteration is randomized).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub integration: BTreeMap<String, IntegrationConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preamble:    Vec<FileMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub principles:  Vec<FileMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mission:     Vec<FileMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills:      Vec<SkillDefinition>
}

impl TemplateConfig
{
    /// Loads `templates.yml` from a template cache directory
    ///
    /// # Errors
    ///
    /// Returns an error if templates.yml is missing, cannot be read, or cannot be parsed
    pub fn load(config_dir: &std::path::Path) -> Result<Self>
    {
        let config_path = config_dir.join("templates.yml");
        require!(config_path.exists() == true, Err(anyhow::anyhow!("templates.yml not found in global template directory")));
        // A templates.yml that exists but cannot be read is reported like an invalid one.
        crate::utils::read_yaml(&config_path).and_then(|config: Self| config.reject_userprofile_targets().map(|()| config))
    }

    /// Fails when any target uses the removed `$userprofile` placeholder: slopctl installs only into the workspace
    ///
    /// # Errors
    ///
    /// Returns an error naming the first such target
    fn reject_userprofile_targets(&self) -> Result<()>
    {
        let mappings = self
            .preamble
            .iter()
            .chain(&self.principles)
            .chain(&self.mission)
            .chain(self.languages.values().flat_map(|lang| &lang.files))
            .chain(self.shared.values().flat_map(|group| &group.files))
            .chain(self.integration.values().flat_map(|group| &group.files))
            .chain(self.agents.values().flat_map(|agent| agent.instructions.iter().chain(&agent.prompts)))
            .map(|mapping| mapping.target.as_str());
        let directories = self.agents.values().flat_map(|agent| &agent.directories).map(|directory| directory.target.as_str());
        let skills = self.skill_lists().flatten().filter_map(|skill| skill.target.as_deref());
        self.main
            .iter()
            .map(|main| main.target.as_str())
            .chain(mappings)
            .chain(directories)
            .chain(skills)
            .try_for_each(|target| crate::agent_defaults::reject_userprofile(target, "templates.yml target"))
    }

    /// The skill lists that install into shared skill directories: top-level, languages, shared
    pub fn shared_skill_lists(&self) -> impl Iterator<Item = &Vec<SkillDefinition>>
    {
        std::iter::once(&self.skills).chain(self.languages.values().map(|lang| &lang.skills)).chain(self.shared.values().map(|group| &group.skills))
    }

    /// Every skill list: the shared ones, then each agent's
    pub fn skill_lists(&self) -> impl Iterator<Item = &Vec<SkillDefinition>>
    {
        self.shared_skill_lists().chain(self.agents.values().map(|agent| &agent.skills))
    }

    /// The shared skill lists, for changing them (see [`Self::shared_skill_lists`])
    pub fn shared_skill_lists_mut(&mut self) -> Vec<&mut Vec<SkillDefinition>>
    {
        Self::lists_mut(&mut self.skills, &mut self.languages, &mut self.shared)
    }

    /// Every skill list, for changing them (see [`Self::skill_lists`])
    pub fn skill_lists_mut(&mut self) -> Vec<&mut Vec<SkillDefinition>>
    {
        let mut lists = Self::lists_mut(&mut self.skills, &mut self.languages, &mut self.shared);
        lists.extend(self.agents.values_mut().map(|agent| &mut agent.skills));
        lists
    }

    /// The shared skill lists from the borrowed fields, so callers can borrow the agents alongside
    fn lists_mut<'a>(
        skills: &'a mut Vec<SkillDefinition>, languages: &'a mut HashMap<String, LanguageConfig>, shared: &'a mut HashMap<String, SharedConfig>
    ) -> Vec<&'a mut Vec<SkillDefinition>>
    {
        let mut lists = vec![skills];
        lists.extend(languages.values_mut().map(|lang| &mut lang.skills));
        lists.extend(shared.values_mut().map(|group| &mut group.skills));
        lists
    }

    /// Every file mapping except `main`: sections, language, shared, integration and agent files
    pub fn file_mappings_mut(&mut self) -> Vec<&mut FileMapping>
    {
        let mut mappings: Vec<&mut FileMapping> = Vec::new();
        mappings.extend(self.preamble.iter_mut().chain(self.principles.iter_mut()).chain(self.mission.iter_mut()));
        mappings.extend(self.languages.values_mut().flat_map(|lang| lang.files.iter_mut()));
        mappings.extend(self.shared.values_mut().flat_map(|group| group.files.iter_mut()));
        mappings.extend(self.integration.values_mut().flat_map(|group| group.files.iter_mut()));
        mappings.extend(self.agents.values_mut().flat_map(|agent| agent.instructions.iter_mut().chain(agent.prompts.iter_mut())));
        mappings
    }

    /// URL-based skill sources of every skill list, deduplicated and sorted
    pub fn url_skill_sources(&self) -> std::collections::BTreeSet<&str>
    {
        self.skill_lists().flatten().map(|skill| skill.source.as_str()).filter(|source| crate::github::is_url(source) == true).collect()
    }
}

/// Resolves a language's complete file list by recursively expanding includes
///
/// Looks up each include name in the `shared` section first, then in `languages`.
/// Included files are prepended (depth-first), the language's own `files` come last.
///
/// After resolution, validates that no two entries target the same disk file.
/// Entries targeting `$instructions` (AGENTS.md fragments) are exempt since
/// multiple fragments are expected and merged.
///
/// # Arguments
///
/// * `lang` - Language name to resolve
/// * `config` - Parsed template configuration
///
/// # Errors
///
/// Returns an error if a circular include is detected, a referenced name
/// is found in neither `shared` nor `languages`, or two entries target
/// the same disk file
pub fn resolve_language_files(lang: &str, config: &TemplateConfig) -> Result<Vec<FileMapping>>
{
    let mut stack = HashSet::new();
    let mut files = resolve_language_files_inner(lang, config, &mut stack)?;

    // A group reached through several includes contributes identical entries; keep the first.
    let mut seen_entries: HashSet<(String, String)> = HashSet::new();
    files.retain(|entry| seen_entries.insert((entry.source.clone(), entry.target.clone())));

    let mut seen_targets: HashMap<&str, &str> = HashMap::new();
    for entry in &files
    {
        if entry.target.starts_with("$instructions") == false &&
            let Some(previous_source) = seen_targets.insert(&entry.target, &entry.source)
        {
            return Err(anyhow::anyhow!(
                "Duplicate target '{}' in language '{}': '{}' and '{}' both write to the same file", entry.target, lang, previous_source, entry.source
            ));
        }
    }

    Ok(files)
}

/// Recursive helper for `resolve_language_files` with cycle detection
///
/// `stack` holds the languages on the current include path only, so a language reached through
/// two separate paths (a diamond) is not mistaken for a cycle.
fn resolve_language_files_inner(lang: &str, config: &TemplateConfig, stack: &mut HashSet<String>) -> Result<Vec<FileMapping>>
{
    require!(stack.insert(lang.to_string()) == true, Err(anyhow::anyhow!("Circular include detected: '{}'", lang)));

    let lang_config = config.languages.get(lang).ok_or_else(|| anyhow::anyhow!("Language '{}' not found in templates.yml", lang))?;

    let mut files = Vec::new();

    for include_name in &lang_config.includes
    {
        if let Some(shared_config) = config.shared.get(include_name.as_str())
        {
            files.extend(shared_config.files.iter().cloned());
        }
        else if config.languages.contains_key(include_name.as_str()) == true
        {
            let included = resolve_language_files_inner(include_name, config, stack)?;
            files.extend(included);
        }
        else
        {
            return Err(anyhow::anyhow!("Include '{}' (referenced by '{}') not found in shared or languages", include_name, lang));
        }
    }

    files.extend(lang_config.files.iter().cloned());
    stack.remove(lang);

    Ok(files)
}

/// Resolves a language's complete skill list including skills from shared groups
/// and included languages
///
/// Collects the language's own `skills` plus skills from any `shared` groups or
/// other languages referenced via `includes`. Recurses into included languages
/// depth-first with cycle detection. Included skills are prepended; the
/// language's own skills come last.
///
/// # Arguments
///
/// * `lang` - Language name to resolve
/// * `config` - Parsed template configuration
///
/// # Errors
///
/// Returns an error if the language is not found in templates.yml or a circular
/// include is detected
pub fn resolve_language_skills(lang: &str, config: &TemplateConfig) -> Result<Vec<SkillDefinition>>
{
    let mut stack = HashSet::new();
    let mut skills = resolve_language_skills_inner(lang, config, &mut stack)?;

    // A group reached through several includes contributes identical definitions; keep the first.
    let mut seen: HashSet<(String, Option<String>)> = HashSet::new();
    skills.retain(|skill| seen.insert((skill.source.clone(), skill.target.clone())));

    Ok(skills)
}

/// Recursive helper for `resolve_language_skills` with cycle detection
///
/// `stack` holds the languages on the current include path only (see `resolve_language_files_inner`).
fn resolve_language_skills_inner(lang: &str, config: &TemplateConfig, stack: &mut HashSet<String>) -> Result<Vec<SkillDefinition>>
{
    require!(stack.insert(lang.to_string()) == true, Err(anyhow::anyhow!("Circular include detected in skills: '{}'", lang)));

    let lang_config = config.languages.get(lang).ok_or_else(|| anyhow::anyhow!("Language '{}' not found in templates.yml", lang))?;

    let mut skills = Vec::new();

    for include_name in &lang_config.includes
    {
        if let Some(shared_config) = config.shared.get(include_name.as_str()) &&
            shared_config.skills.is_empty() == false
        {
            skills.extend(shared_config.skills.iter().cloned());
        }
        else if config.languages.contains_key(include_name.as_str()) == true
        {
            let included = resolve_language_skills_inner(include_name, config, stack)?;
            skills.extend(included);
        }
    }

    skills.extend(lang_config.skills.iter().cloned());
    stack.remove(lang);

    Ok(skills)
}

/// A skill name that the catalog defines with more than one source
#[derive(Debug, PartialEq, Eq)]
pub struct SkillSourceConflict
{
    pub name:           String,
    /// `(location, source)` pairs, e.g. `("languages.Rust++", "skills/x")`, one per distinct source
    pub definitions:    Vec<(String, String)>,
    /// True when only agent skill lists disagree with the rest; an agent's variant goes into its own
    /// directory and replaces the shared copy for that agent (SPEC-27)
    pub agent_variants: bool
}

/// Finds skill names that are defined with different sources across the catalog
///
/// Top-level, language and shared skills install into the same skill directories, so a name with
/// two sources there makes the installed content depend on resolution order. Agent skill lists are
/// checked as well but flagged as `agent_variants` when the shared lists alone agree.
pub fn skill_source_conflicts(config: &TemplateConfig) -> Vec<SkillSourceConflict>
{
    let mut lists: Vec<(String, bool, &[SkillDefinition])> = vec![("skills".to_string(), false, config.skills.as_slice())];
    let mut languages: Vec<_> = config.languages.iter().collect();
    languages.sort_by(|a, b| a.0.cmp(b.0));
    lists.extend(languages.into_iter().map(|(name, lang)| (format!("languages.{}", name), false, lang.skills.as_slice())));
    let mut shared: Vec<_> = config.shared.iter().collect();
    shared.sort_by(|a, b| a.0.cmp(b.0));
    lists.extend(shared.into_iter().map(|(name, group)| (format!("shared.{}", name), false, group.skills.as_slice())));
    let mut agents: Vec<_> = config.agents.iter().collect();
    agents.sort_by(|a, b| a.0.cmp(b.0));
    lists.extend(agents.into_iter().map(|(name, agent)| (format!("agents.{}", name), true, agent.skills.as_slice())));

    // name -> distinct (location, source, is_agent) definitions in catalog order
    let mut by_name: BTreeMap<&str, Vec<(&str, &str, bool)>> = BTreeMap::new();
    for (location, is_agent, skills) in &lists
    {
        for skill in skills.iter()
        {
            let definitions = by_name.entry(skill.derive_name()).or_default();
            if definitions.iter().any(|(_, source, _)| *source == skill.source.as_str()) == false
            {
                definitions.push((location.as_str(), skill.source.as_str(), *is_agent));
            }
        }
    }

    by_name
        .into_iter()
        .filter(|(_, definitions)| definitions.len() > 1)
        .map(|(name, definitions)| {
            let shared_sources = definitions.iter().filter(|(_, _, is_agent)| *is_agent == false).count();
            SkillSourceConflict {
                name:           name.to_string(),
                agent_variants: shared_sources <= 1,
                definitions:    definitions.into_iter().map(|(location, source, _)| (location.to_string(), source.to_string())).collect()
            }
        })
        .collect()
}

/// The `templates.yml` versions this slopctl reads
pub const SUPPORTED_VERSIONS: std::ops::RangeInclusive<u32> = 2..=5;

/// Fails unless slopctl reads `templates.yml` version `version`
///
/// The strict catalog loader checks it, so every command that installs or refreshes files does,
/// not only `init` (SPEC-29); a layer must match the baseline's version.
///
/// # Errors
///
/// Returns an error pointing to the V5 catalog for version 1, or to a newer slopctl otherwise
pub fn require_supported_version(version: u32) -> Result<()>
{
    require!(
        version != 1,
        Err(anyhow::anyhow!(
            "V1 templates are no longer supported. Point templates.uri at a V5 catalog, or remove it with 'slopctl config --delete templates.uri' to use the \
             built-in starter catalog"
        ))
    );
    require!(
        SUPPORTED_VERSIONS.contains(&version) == true,
        Err(anyhow::anyhow!("Unsupported template version: {}. Please update slopctl to the latest version.", version))
    );
    Ok(())
}

/// Rejects a catalog whose shared skill lists define one skill name with several sources
///
/// # Errors
///
/// Returns an error describing every conflicting name (agent-only variants are not errors)
pub fn require_unique_skill_sources(config: &TemplateConfig) -> Result<()>
{
    let conflicts: Vec<String> = skill_source_conflicts(config)
        .into_iter()
        .filter(|conflict| conflict.agent_variants == false)
        .map(|conflict| {
            let definitions: Vec<String> = conflict.definitions.iter().map(|(location, source)| format!("'{}' ({})", source, location)).collect();
            format!("skill '{}' has different sources: {}", conflict.name, definitions.join(", "))
        })
        .collect();
    require!(conflicts.is_empty() == true, Err(anyhow::anyhow!("templates.yml defines conflicting skills:\n  {}", conflicts.join("\n  "))));
    Ok(())
}

/// Names the catalog cannot tell apart
///
/// A shared group that is also a language resolves its files from one and its skills from the other
/// (SPEC-04); `none` and `all` as a language or agent name are the tracker's legacy owner
/// placeholders and would silently lose their ownership (SPEC-13).
pub fn name_conflicts(config: &TemplateConfig) -> Vec<String>
{
    let mut conflicts: Vec<String> = config
        .shared
        .keys()
        .filter(|name| config.languages.contains_key(*name) == true)
        .map(|name| format!("'{}' is both a shared group and a language; an include cannot tell them apart", name))
        .collect();
    conflicts.extend(
        config
            .languages
            .keys()
            .chain(config.agents.keys())
            .filter(|name| [crate::file_tracker::LANG_NONE, crate::file_tracker::AGENT_ALL].contains(&name.as_str()) == true)
            .map(|name| format!("'{}' is reserved and cannot name a language or agent", name))
    );
    conflicts.sort();
    conflicts
}

/// Fails when the catalog has names it cannot tell apart (see [`name_conflicts`])
///
/// # Errors
///
/// Returns an error listing every conflict
pub fn require_unambiguous_names(config: &TemplateConfig) -> Result<()>
{
    let conflicts = name_conflicts(config);
    require!(conflicts.is_empty() == true, Err(anyhow::anyhow!("templates.yml has ambiguous names:\n  {}", conflicts.join("\n  "))));
    Ok(())
}

/// Bill of Materials - maps agent names to their target file paths
#[derive(Debug)]
pub struct BillOfMaterials
{
    agent_files: HashMap<String, Vec<PathBuf>>
}

impl Default for BillOfMaterials
{
    fn default() -> Self
    {
        Self::new()
    }
}

impl BillOfMaterials
{
    /// Create a new empty Bill of Materials
    pub fn new() -> Self
    {
        Self { agent_files: HashMap::new() }
    }

    /// Build a Bill of Materials from an already parsed template configuration
    ///
    /// Used with the effective (shipped plus overlay) configuration so overlay agents are included.
    pub fn from_template_config(template_config: &TemplateConfig) -> Self
    {
        let mut bom = Self::new();

        for (agent_name, agent_config) in &template_config.agents
        {
            let mut file_paths = Vec::new();

            for mapping in agent_config.instructions.iter().chain(&agent_config.prompts)
            {
                if let Some(path) = Self::resolve_workspace_path(&mapping.target)
                {
                    file_paths.push(path);
                }
            }

            if file_paths.is_empty() == false
            {
                bom.agent_files.insert(agent_name.clone(), file_paths);
            }
        }

        bom
    }

    /// Resolve a target path placeholder to an actual workspace path
    ///
    /// Only resolves $workspace placeholders. Returns None for $instructions
    /// placeholders (fragments merged into AGENTS.md, not standalone files).
    ///
    /// # Arguments
    ///
    /// * `target` - Target path with potential placeholder
    ///
    /// # Returns
    ///
    /// Some(PathBuf) if the path is workspace-relative, None otherwise
    pub fn resolve_workspace_path(target: &str) -> Option<PathBuf>
    {
        // Skip instruction fragments (merged into AGENTS.md, not standalone files)
        if target.contains("$instructions")
        {
            return None;
        }

        // Resolve workspace paths to current directory
        if target.contains("$workspace")
        {
            let resolved = target.replace("$workspace", ".");
            return Some(PathBuf::from(resolved));
        }

        // If no placeholder, treat as workspace-relative
        Some(PathBuf::from(target))
    }

    /// Get the list of file paths for a specific agent
    ///
    /// # Arguments
    ///
    /// * `agent_name` - Name of the agent
    ///
    /// # Returns
    ///
    /// Some(&[PathBuf]) if the agent exists in the BoM, None otherwise
    pub fn get_agent_files(&self, agent_name: &str) -> Option<&[PathBuf]>
    {
        self.agent_files.get(agent_name).map(|v| v.as_slice())
    }

    /// Get all agent names in the Bill of Materials
    ///
    /// # Returns
    ///
    /// A vector of agent names
    pub fn get_agent_names(&self) -> Vec<String>
    {
        self.agent_files.keys().cloned().collect()
    }

    /// Check if an agent exists in the Bill of Materials
    ///
    /// # Arguments
    ///
    /// * `agent_name` - Name of the agent to check
    ///
    /// # Returns
    ///
    /// true if the agent has files in the BoM, false otherwise
    pub fn has_agent(&self, agent_name: &str) -> bool
    {
        self.agent_files.contains_key(agent_name)
    }
}

#[cfg(test)] mod tests;
