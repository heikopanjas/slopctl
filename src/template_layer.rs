//! Template layers: additional template systems stacked on top of the baseline catalog
//!
//! The baseline is the catalog fetched from `templates.uri`. Every layer configured under
//! `templates.layers` is a complete template system of its own (a `templates.yml`, its files and
//! skills, and optionally an `agent-defaults.yml`) cached in `layers/<id>/` next to the baseline
//! cache. [`apply_layers`] merges the layers into the baseline in configuration order, item by item,
//! with the later system winning:
//!
//! - `main` is replaced; `$instructions` fragments are keyed by their source path relative to their system, every other file by its target; keyed sections
//!   (`languages`, `shared`, `integration`, `agents`) merge field by field
//! - skills in the lists that share install directories (top-level, languages, shared) are settled globally by name: a layer defining skill `x` anywhere replaces `x`
//!   in every such list, so one install slot never has two sources; agent skill lists merge per list
//!
//! Layer sources are rebased to absolute paths inside the layer cache so every existing
//! `config_dir.join(source)` site resolves them unchanged; URL skills are rebased to the cached copy
//! recorded in the layer's [`SourceManifest`].

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf}
};

use serde::{Deserialize, Serialize};

use crate::{
    Result,
    agent_defaults::{self, AGENT_DEFAULTS_FILE, AgentCatalog},
    bom::{self, FileMapping, SkillDefinition, TemplateConfig},
    config::{ConfigScope, LayerSpec, is_valid_system_id},
    github,
    utils::rebase_source
};

/// File name of the manifest every fetch writes into a template system's cache directory
pub const SOURCE_MANIFEST_FILE: &str = ".slopctl-source.yml";

/// Id of the baseline template system when its `templates.yml` declares none
pub const BASELINE_ID: &str = "baseline";

/// Directory next to the baseline cache that holds one subdirectory per layer
const LAYER_CACHE_DIR: &str = "layers";

/// Skill names discovered per URL-based skill source, keyed by the source URL
pub(crate) type UrlSkillNames = BTreeMap<String, Vec<String>>;

/// Records where a cached template system was fetched from
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceManifest
{
    pub uri:          String,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub git_ref:      Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path:         Option<String>,
    /// Commit id for git sources
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit:       Option<String>,
    /// SHA-256 over the files of a local source (`utils::hash_tree`), compared by `--verify`
    #[serde(rename = "hash", default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    /// Defaults catalogs (`agent-defaults.yml`) the source itself ships; a `model-defaults.yml` is ignored since v27.0.0
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ships:        Vec<String>,
    /// RFC 3339 timestamp of the fetch
    pub fetched:      String,
    /// Skill names discovered per URL-based skill source, cached under `skills/<name>/`
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub url_skills:   UrlSkillNames
}

impl SourceManifest
{
    /// Reads the manifest from a cache directory; `None` when the directory was never fetched
    ///
    /// # Errors
    ///
    /// Returns an error if the manifest exists but cannot be read or parsed
    pub fn read(dir: &Path) -> Result<Option<Self>>
    {
        Self::read_file(&dir.join(SOURCE_MANIFEST_FILE))
    }

    /// Reads a manifest stored under another name, e.g. the one of a defaults catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the manifest exists but cannot be read or parsed
    pub fn read_file(path: &Path) -> Result<Option<Self>>
    {
        require!(path.is_file() == true, Ok(None));
        // A manifest that is a file but cannot be read is reported like an invalid one.
        let manifest = crate::utils::read_yaml(path).map_err(|e| anyhow::anyhow!("Invalid {}: {}", path.display(), e))?;
        Ok(Some(manifest))
    }

    /// Writes the manifest into a cache directory
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be written
    pub fn write(&self, dir: &Path) -> Result<()>
    {
        self.write_file(&dir.join(SOURCE_MANIFEST_FILE))
    }

    /// Writes the manifest under another name, e.g. the one of a defaults catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be written
    pub fn write_file(&self, path: &Path) -> Result<()>
    {
        crate::utils::write_yaml(path, self)?;
        Ok(())
    }

    /// The source this cache was fetched from
    pub fn source(&self) -> crate::template_manager::CatalogSource<'_>
    {
        crate::template_manager::CatalogSource { uri: &self.uri, git_ref: self.git_ref.as_deref(), path: self.path.as_deref(), expected_id: None }
    }

    /// Returns true when the cache was fetched from exactly the configured source
    pub fn matches(&self, spec: &LayerSpec) -> bool
    {
        self.uri == spec.uri && self.git_ref == spec.git_ref && self.path == spec.path
    }
}

/// Returns the cache directory of layer `id`, a sibling of the baseline cache `config_dir`
pub fn layer_cache_dir(config_dir: &Path, id: &str) -> PathBuf
{
    config_dir.parent().unwrap_or(config_dir).join(LAYER_CACHE_DIR).join(id)
}

/// One template system taking part in the effective catalog
#[derive(Debug, Clone)]
pub struct TemplateSystem
{
    pub id:       String,
    /// Config scope that configured the layer; `None` for the baseline
    pub scope:    Option<ConfigScope>,
    /// Cache directory holding the system's `templates.yml`
    pub dir:      PathBuf,
    pub manifest: Option<SourceManifest>
}

/// An item of an earlier template system replaced by a later one
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override
{
    /// Human-readable item, e.g. `skill 'review'` or `file '$workspace/.editorconfig' (languages.Rust++)`
    pub item:     String,
    /// Id of the system whose definition wins
    pub winner:   String,
    /// Id of the system whose definition was replaced
    pub shadowed: String
}

/// The template systems merged into an effective catalog, with provenance
#[derive(Debug, Default)]
pub struct TemplateSystems
{
    /// Baseline first, then layers in precedence order
    pub systems:      Vec<TemplateSystem>,
    pub overrides:    Vec<Override>,
    /// Ids of the systems defining each keyed entry, e.g. `"languages.swift" -> ["baseline", "private"]`
    pub contributors: BTreeMap<String, Vec<String>>,
    /// Layers a lenient load skipped, one message each; the loader moves them into `EffectiveCatalogs.warnings`
    pub warnings:     Vec<String>
}

impl TemplateSystems
{
    /// Returns the id of the system whose cache contains `source`
    ///
    /// Layer sources are absolute paths inside their cache directory; everything else (relative
    /// baseline sources and files downloaded at install time) belongs to the baseline.
    pub fn origin_of(&self, source: &Path) -> Option<&str>
    {
        origin_in(&self.systems, source)
    }

    /// Returns true when a system with this id takes part in the effective catalog
    pub fn contains(&self, id: &str) -> bool
    {
        self.systems.iter().any(|system| system.id == id)
    }
}

/// Source path relative to its system directory, with `/` separators: the key of a fragment
///
/// Layer sources are absolute paths inside their cache directory; baseline sources are already
/// relative to the baseline and stay as written. A layer fragment that replaces a baseline one has
/// the same key, so its fence and tracker record carry over. Overlays define no fragments: their
/// targets must start with `$workspace`.
pub(crate) fn relative_source(systems: &[TemplateSystem], source: &str) -> String
{
    let path = Path::new(source);
    systems
        .iter()
        .skip(1)
        .find_map(|system| path.strip_prefix(&system.dir).ok())
        .map_or_else(|| source.to_string(), |relative| relative.to_string_lossy().into_owned())
        .replace('\\', "/")
}

/// Id of the system in `systems` (baseline first) whose cache contains `source`
fn origin_in<'a>(systems: &'a [TemplateSystem], source: &Path) -> Option<&'a str>
{
    let (baseline, layers) = systems.split_first()?;
    Some(layers.iter().find(|system| source.starts_with(&system.dir) == true).unwrap_or(baseline).id.as_str())
}

/// Merges the configured layers into the baseline catalogs
///
/// # Arguments
///
/// * `templates` / `agents` - Baseline catalogs, merged in place
/// * `config_dir` - Baseline cache directory (layer caches are its siblings)
/// * `layers` - Configured layers in precedence order
/// * `lenient` - Skip unusable layers with a warning instead of failing (remove, status)
///
/// # Errors
///
/// Returns an error if a layer is not fetched or out of sync with its configuration, its catalog is
/// invalid, its id or version does not match, or its sources escape its cache directory
pub fn apply_layers(
    templates: &mut TemplateConfig, agents: &mut AgentCatalog, config_dir: &Path, layers: &[(LayerSpec, ConfigScope)], lenient: bool
) -> Result<TemplateSystems>
{
    let baseline_id = templates.id.clone().unwrap_or_else(|| BASELINE_ID.to_string());
    require!(is_valid_system_id(&baseline_id) == true, Err(anyhow::anyhow!("Invalid template system id '{}' in baseline templates.yml", baseline_id)));

    let manifest = SourceManifest::read(config_dir).ok().flatten();
    let missing = resolve_url_skills(templates, manifest.as_ref().map(|manifest| &manifest.url_skills).unwrap_or(&UrlSkillNames::new()));
    require!(missing.is_empty() == true || lenient == true, Err(not_cached(&missing)));
    let mut result = TemplateSystems {
        systems: vec![TemplateSystem { id: baseline_id.clone(), scope: None, dir: config_dir.to_path_buf(), manifest }],
        warnings: missing.iter().map(|source| format!("Skipping skill '{}': it is not cached; run 'slopctl templates --update'", source)).collect(),
        ..Default::default()
    };
    record_contributors(&mut result.contributors, templates, &baseline_id);

    for (spec, scope) in layers
    {
        let dir = layer_cache_dir(config_dir, &spec.id);
        match load_layer(spec, &dir, templates.version)
        {
            | Ok((layer, layer_agents, manifest)) =>
            {
                require!(
                    result.contains(&spec.id) == false,
                    Err(anyhow::anyhow!("Template system id '{}' is used by more than one system; ids must be unique", spec.id))
                );
                result.systems.push(TemplateSystem { id: spec.id.clone(), scope: Some(*scope), dir, manifest: Some(manifest) });
                record_contributors(&mut result.contributors, &layer, &spec.id);

                let mut merger = Merger { systems: &result.systems, overrides: &mut result.overrides };
                merger.merge(templates, layer);
                if let Some(layer_agents) = layer_agents
                {
                    merger.merge_agent_defaults(agents, layer_agents);
                }
            }
            | Err(e) if lenient == true =>
            {
                result.warnings.push(format!("Skipping template layer '{}': {}", spec.id, e));
            }
            | Err(e) => return Err(e)
        }
    }

    Ok(result)
}

/// Loads, validates and rebases one fetched layer
fn load_layer(spec: &LayerSpec, dir: &Path, baseline_version: u32) -> Result<(TemplateConfig, Option<AgentCatalog>, SourceManifest)>
{
    let manifest =
        SourceManifest::read(dir)?.ok_or_else(|| anyhow::anyhow!("template layer '{}' has not been fetched yet; run 'slopctl templates --update'", spec.id))?;
    require!(
        manifest.matches(spec) == true,
        Err(anyhow::anyhow!("the configuration of template layer '{}' changed since it was fetched; run 'slopctl templates --update'", spec.id))
    );

    let mut config = TemplateConfig::load(dir).map_err(|e| anyhow::anyhow!("template layer '{}': {}", spec.id, e))?;
    match config.id.as_deref()
    {
        | Some(id) if id == spec.id =>
        {}
        | Some(id) => return Err(anyhow::anyhow!("template layer '{}' declares id '{}' in its templates.yml; the configured id must match", spec.id, id)),
        | None => return Err(anyhow::anyhow!("template layer '{}' must declare 'id: {}' in its templates.yml", spec.id, spec.id))
    }
    require!(
        config.version == baseline_version,
        Err(anyhow::anyhow!("template layer '{}' uses templates.yml version {}, the baseline uses {}", spec.id, config.version, baseline_version))
    );
    // Names are checked after the rewrite, so a URL skill counts under its discovered name (SPEC-06).
    rebase_layer(&mut config, dir, &manifest)
        .and_then(|()| bom::require_unique_skill_sources(&config))
        .map_err(|e| anyhow::anyhow!("template layer '{}': {}", spec.id, e))?;
    let agents = if dir.join(AGENT_DEFAULTS_FILE).is_file() == true
    {
        Some(agent_defaults::load_agent_catalog_from_dir(dir).map_err(|e| anyhow::anyhow!("template layer '{}': {}", spec.id, e))?)
    }
    else
    {
        None
    };

    Ok((config, agents, manifest))
}

/// Replaces every URL skill by its cached copies, one definition `skills/<name>` per skill the URL yielded
///
/// After a fetch every URL skill is a local cached skill under its discovered name (SPEC-05), so
/// `init`, `update` and `merge` read only the cache, and every name check sees the installed name
/// (SPEC-06). Returns the URL sources the manifest does not list; their definitions are dropped.
pub(crate) fn resolve_url_skills(config: &mut TemplateConfig, url_skills: &UrlSkillNames) -> Vec<String>
{
    let mut missing = Vec::new();
    for skills in config.skill_lists_mut()
    {
        let mut resolved = Vec::with_capacity(skills.len());
        for skill in skills.drain(..)
        {
            match url_skills.get(&skill.source)
            {
                | Some(names) => resolved.extend(names.iter().map(|name| SkillDefinition { source: format!("skills/{}", name), target: skill.target.clone() })),
                | None if github::is_url(&skill.source) == true => missing.push(skill.source),
                | None => resolved.push(skill)
            }
        }
        *skills = resolved;
    }
    missing.sort();
    missing.dedup();
    missing
}

/// The error for URL skills a catalog lists but its cache does not hold
fn not_cached(missing: &[String]) -> anyhow::Error
{
    anyhow::anyhow!("skill '{}' is not cached; run 'slopctl templates --update'", missing.join("', '"))
}

/// Rewrites every source of a layer catalog to an absolute path inside the layer cache
///
/// File sources must be relative paths. URL skill sources are replaced by their cached copies,
/// one definition per skill the URL yielded.
fn rebase_layer(config: &mut TemplateConfig, dir: &Path, manifest: &SourceManifest) -> Result<()>
{
    for mapping in config.file_mappings_mut()
    {
        mapping.source = rebase_file_source(&mapping.source, dir)?;
    }
    if let Some(main) = &mut config.main
    {
        main.source = rebase_file_source(&main.source, dir)?;
    }

    let missing = resolve_url_skills(config, &manifest.url_skills);
    require!(missing.is_empty() == true, Err(not_cached(&missing)));
    for skill in config.skill_lists_mut().into_iter().flatten()
    {
        skill.source = rebase_source(&skill.source, dir)?;
    }
    Ok(())
}

/// Rebases a layer file source; URLs are only supported for skills
fn rebase_file_source(source: &str, dir: &Path) -> Result<String>
{
    require!(github::is_url(source) == false, Err(anyhow::anyhow!("file source '{}' must be a relative path; URL sources are only supported for skills", source)));
    rebase_source(source, dir)
}

/// Records `id` as a contributor of every keyed entry of `config`
fn record_contributors(contributors: &mut BTreeMap<String, Vec<String>>, config: &TemplateConfig, id: &str)
{
    let keys = config
        .languages
        .keys()
        .map(|name| format!("languages.{}", name))
        .chain(config.shared.keys().map(|name| format!("shared.{}", name)))
        .chain(config.integration.keys().map(|name| format!("integration.{}", name)))
        .chain(config.agents.keys().map(|name| format!("agents.{}", name)));
    // Each system records its keys once, and system ids are unique.
    for key in keys
    {
        contributors.entry(key).or_default().push(id.to_string());
    }
}

/// Merges one layer into the effective catalog, recording overrides
struct Merger<'a>
{
    /// All systems merged so far, the layer being merged last
    systems:   &'a [TemplateSystem],
    overrides: &'a mut Vec<Override>
}

impl Merger<'_>
{
    /// Id of the layer being merged
    fn layer_id(&self) -> String
    {
        self.systems.last().map(|system| system.id.clone()).unwrap_or_default()
    }

    /// Id of the system a source string belongs to
    fn origin(&self, source: &str) -> String
    {
        origin_in(self.systems, Path::new(source)).unwrap_or(BASELINE_ID).to_string()
    }

    /// Records that `item`, defined by the system owning `shadowed_source`, was replaced
    fn record(&mut self, item: String, shadowed_source: &str)
    {
        let shadowed = self.origin(shadowed_source);
        let winner = self.layer_id();
        if self.overrides.iter().any(|existing| existing.item == item && existing.winner == winner) == false
        {
            self.overrides.push(Override { item, winner, shadowed });
        }
    }

    fn merge(&mut self, base: &mut TemplateConfig, layer: TemplateConfig)
    {
        // Computed before the layer's file lists are moved out below.
        let winners: BTreeMap<String, SkillDefinition> = layer.shared_skill_lists().flatten().map(|skill| (skill.derive_name().to_string(), skill.clone())).collect();
        // Layer sources point into the layer's own cache, so a replaced definition always differs.
        if let Some(previous) = layer.main.and_then(|main| base.main.replace(main))
        {
            self.record("main template".to_string(), &previous.source);
        }
        self.merge_files(&mut base.preamble, layer.preamble, "preamble");
        self.merge_files(&mut base.principles, layer.principles, "principles");
        self.merge_files(&mut base.mission, layer.mission, "mission");

        // Settle shared-list skills globally first: the layer's definition of a name replaces it in
        // every top-level, language and shared list of the base, keeping one source per install slot.
        for list in base.shared_skill_lists_mut()
        {
            for skill in list.iter_mut()
            {
                if let Some(winner) = winners.get(skill.derive_name())
                {
                    let item = format!("skill '{}'", skill.derive_name());
                    let previous = std::mem::replace(skill, winner.clone());
                    self.record(item, &previous.source);
                }
            }
        }

        self.merge_skills(&mut base.skills, layer.skills);
        for (name, lang) in layer.languages
        {
            let location = format!("languages.{}", name);
            match base.languages.get_mut(&name)
            {
                | Some(existing) =>
                {
                    for include in lang.includes
                    {
                        if existing.includes.contains(&include) == false
                        {
                            existing.includes.push(include);
                        }
                    }
                    self.merge_files(&mut existing.files, lang.files, &location);
                    self.merge_skills(&mut existing.skills, lang.skills);
                }
                | None =>
                {
                    base.languages.insert(name, lang);
                }
            }
        }
        for (name, group) in layer.shared
        {
            let location = format!("shared.{}", name);
            match base.shared.get_mut(&name)
            {
                | Some(existing) =>
                {
                    self.merge_files(&mut existing.files, group.files, &location);
                    self.merge_skills(&mut existing.skills, group.skills);
                }
                | None =>
                {
                    base.shared.insert(name, group);
                }
            }
        }
        for (name, group) in layer.integration
        {
            let location = format!("integration.{}", name);
            match base.integration.get_mut(&name)
            {
                | Some(existing) => self.merge_files(&mut existing.files, group.files, &location),
                | None =>
                {
                    base.integration.insert(name, group);
                }
            }
        }
        for (name, agent) in layer.agents
        {
            let location = format!("agents.{}", name);
            match base.agents.get_mut(&name)
            {
                | Some(existing) =>
                {
                    self.merge_files(&mut existing.instructions, agent.instructions, &location);
                    self.merge_files(&mut existing.prompts, agent.prompts, &location);
                    self.merge_agent_skills(&mut existing.skills, agent.skills, &location);
                    for directory in agent.directories
                    {
                        if existing.directories.iter().any(|known| known.target == directory.target) == false
                        {
                            existing.directories.push(directory);
                        }
                    }
                }
                | None =>
                {
                    base.agents.insert(name, agent);
                }
            }
        }
    }

    /// Merges file mappings: fragments by relative source, other files by target
    fn merge_files(&mut self, base: &mut Vec<FileMapping>, layer: Vec<FileMapping>, location: &str)
    {
        for mapping in layer
        {
            let key = self.file_key(&mapping);
            match base.iter().position(|existing| self.file_key(existing) == key)
            {
                | Some(position) =>
                {
                    let previous = std::mem::replace(&mut base[position], mapping);
                    if previous.source != base[position].source
                    {
                        let kind = if previous.target.starts_with("$instructions") == true
                        {
                            "fragment"
                        }
                        else
                        {
                            "file"
                        };
                        self.record(format!("{} '{}' ({})", kind, key, location), &previous.source);
                    }
                }
                | None => base.push(mapping)
            }
        }
    }

    /// Item key of a file mapping within its list
    fn file_key(&self, mapping: &FileMapping) -> String
    {
        if mapping.target.starts_with("$instructions") == true
        {
            relative_source(self.systems, &mapping.source)
        }
        else
        {
            mapping.target.clone()
        }
    }

    /// Merges a shared-list skill list by name; overrides were already recorded by the global pass
    fn merge_skills(&mut self, base: &mut Vec<SkillDefinition>, layer: Vec<SkillDefinition>)
    {
        for skill in layer
        {
            match base.iter().position(|existing| existing.derive_name() == skill.derive_name())
            {
                | Some(position) => base[position] = skill,
                | None => base.push(skill)
            }
        }
    }

    /// Merges an agent's own skill list by name, recording replaced variants
    fn merge_agent_skills(&mut self, base: &mut Vec<SkillDefinition>, layer: Vec<SkillDefinition>, location: &str)
    {
        for skill in layer
        {
            match base.iter().position(|existing| existing.derive_name() == skill.derive_name())
            {
                | Some(position) =>
                {
                    let previous = std::mem::replace(&mut base[position], skill);
                    if previous.source != base[position].source
                    {
                        self.record(format!("skill '{}' ({})", previous.derive_name(), location), &previous.source);
                    }
                }
                | None => base.push(skill)
            }
        }
    }

    /// Merges a layer's `agent-defaults.yml` by agent name, later wins
    fn merge_agent_defaults(&mut self, base: &mut AgentCatalog, layer: AgentCatalog)
    {
        let winner = self.layer_id();
        for entry in layer.agents
        {
            match base.agents.iter().position(|existing| existing.name == entry.name)
            {
                | Some(position) =>
                {
                    // Agent defaults carry no source path; the replaced entry is attributed to the system
                    // merged just before this layer. A layer names each agent once (validation rejects
                    // duplicates), so the override is new.
                    let shadowed = self.systems.iter().rev().nth(1).map(|system| system.id.clone()).unwrap_or_default();
                    self.overrides.push(Override { item: format!("agent defaults '{}'", entry.name), winner: winner.clone(), shadowed });
                    base.agents[position] = entry;
                }
                | None => base.agents.push(entry)
            }
        }
    }
}

#[cfg(test)] mod tests;
