//! Resolution of the catalog into the files, fragments and directories a run installs

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{Resolution, TemplateEngine, UpdateOptions};
use crate::{
    Result, agent_defaults,
    agent_overlay::EffectiveCatalogs,
    bom,
    file_tracker::{AGENT_ALL, LANG_NONE, Provenance},
    github,
    utils::normalize_path
};

/// Context for the main AGENTS.md template and its fragments
///
/// Groups the source/target paths and fragment list that flow together
/// through `show_dry_run_files`, `handle_main_template`, and `merge_fragments`.
pub struct TemplateContext
{
    /// Path to the source AGENTS.md template in global storage
    pub source:           PathBuf,
    /// Path to the target AGENTS.md location in the workspace
    pub target:           PathBuf,
    /// Fragment files to merge into AGENTS.md: (source_path, category) pairs
    pub fragments:        Vec<(PathBuf, String)>,
    /// Template version from templates.yml for file tracking
    pub template_version: u32
}

/// A single resolved file with its provenance metadata
pub struct ResolvedFile
{
    pub source:     PathBuf,
    pub target:     PathBuf,
    /// Owners, tracker category (from the templates.yml section) and template system of the file
    pub provenance: Provenance
}

impl ResolvedFile
{
    /// A file copied from `source` to `target`, owned by the scalar `lang`/`agent` (sentinels mean none), without an origin yet
    pub fn new(source: PathBuf, target: PathBuf, lang: &str, agent: &str, category: impl Into<String>) -> Self
    {
        Self { source, target, provenance: Provenance::new(lang, agent, category) }
    }
}

/// All files, fragments, and directories resolved from templates.yml for a given set of options
///
/// Produced by `TemplateEngine::resolve_all_files()` and consumed by both `update()` (init)
/// and the merge command.
///
/// Holds an owned `TempDir` for any GitHub-downloaded sources so the temp files
/// remain on disk until the consumer has finished copying or reading them.
pub struct ResolvedFiles
{
    /// Main AGENTS.md template context (source, target, fragments, version)
    pub context:     TemplateContext,
    /// Resolved file entries with provenance metadata
    pub files:       Vec<ResolvedFile>,
    /// Directories to create (agent-declared workspace directories)
    pub directories: Vec<PathBuf>,
    /// RAII guard keeping any GitHub-downloaded source files alive
    _temp_dir:       tempfile::TempDir
}

/// Collapses entries that copy the same source to the same target, unioning their owners
///
/// One skill can be reached from several catalog lists in a single run (e.g. a language and the
/// top-level `skills`). Only entries with different sources for one target are real conflicts;
/// preflight still reports those.
fn merge_identical_entries(files: &mut Vec<ResolvedFile>)
{
    let mut index: HashMap<(PathBuf, PathBuf), usize> = HashMap::with_capacity(files.len());
    let mut merged: Vec<ResolvedFile> = Vec::with_capacity(files.len());
    for entry in files.drain(..)
    {
        match index.get(&(entry.target.clone(), entry.source.clone()))
        {
            | Some(&position) =>
            {
                let kept = &mut merged[position].provenance;
                kept.lang.extend(entry.provenance.lang);
                kept.lang.sort();
                kept.lang.dedup();
                kept.agent.extend(entry.provenance.agent);
                kept.agent.sort();
                kept.agent.dedup();
            }
            | None =>
            {
                index.insert((entry.target.clone(), entry.source.clone()), merged.len());
                merged.push(entry);
            }
        }
    }
    *files = merged;
}

/// A resolved file's content with provenance metadata for the merge command
pub struct ResolvedContent
{
    pub content:    String,
    /// Carried from the resolved file; category `"main"` and no origin for AGENTS.md, which merges fragments of every system
    pub provenance: Provenance
}

impl TemplateEngine
{
    /// Maps a templates.yml section name to its FileTracker category.
    ///
    /// The section namespace uses `"languages"` (plural, matching the YAML key and the
    /// AGENTS.md fragment marker) while the tracker category is `"language"` (singular);
    /// all other sections map to themselves. Categories are authoritative from the
    /// resolution pipeline and must never be derived from file paths.
    fn tracker_category_for_section(section: &str) -> String
    {
        if section == "languages"
        {
            "language".to_string()
        }
        else
        {
            section.to_string()
        }
    }

    /// Resolves `$workspace` in a catalog path against this engine's workspace
    pub(super) fn resolve(&self, raw: &str) -> PathBuf
    {
        agent_defaults::resolve_placeholder_path(raw, &self.workspace)
    }

    /// Resolves a source string to a local file path
    ///
    /// If the source is a URL, downloads it to the temp directory and returns
    /// the temp path unless `local_cache_only` is set. Otherwise, joins it with
    /// `config_dir` for local lookup.
    fn resolve_source_to_path(&self, source: &str, temp_dir: &Path, local_cache_only: bool) -> Result<PathBuf>
    {
        require!(github::is_url(source) == true, Ok(self.config_dir.join(source)));
        require!(
            local_cache_only == false,
            Err(anyhow::anyhow!("Template source '{}' is not in the local template cache. Run 'slopctl templates --update' first.", source))
        );

        let parsed = github::parse_github_url(source).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL: {}", source))?;
        let filename = source.rsplit('/').next().unwrap_or("downloaded");
        let temp_path = temp_dir.join(filename);

        self.ui.progress(&format!("Downloading {}... ", filename.yellow()));
        let downloaded = self.github.download_github_file(&parsed, &temp_path);
        self.ui.done(downloaded.is_ok());
        downloaded.map(|()| temp_path)
    }

    /// Resolves a catalog file source to a local path; `None` for a file the cache does not have
    ///
    /// # Errors
    ///
    /// Returns an error if a URL source cannot be downloaded or `local_cache_only` forbids the
    /// download, or if `require_cached` is set and the file is missing from the cache
    fn source_file(&self, source: &str, temp_path: &Path, local_cache_only: bool, require_cached: bool) -> Result<Option<PathBuf>>
    {
        let path = self.resolve_source_to_path(source, temp_path, local_cache_only)?;
        require!(
            path.exists() == true || require_cached == false,
            Err(anyhow::anyhow!("Template file '{}' not found in local template cache. Run 'slopctl templates --update' first.", source))
        );
        Ok(Some(path).filter(|path| path.exists() == true))
    }

    /// Returns the cached skill directory for a skill name under the global template cache
    pub(super) fn cached_skill_dir(&self, skill_name: &str) -> PathBuf
    {
        self.config_dir.join("skills").join(skill_name)
    }

    /// `(skill name, source)` pairs to install for a skill definition
    ///
    /// A full run (`requested` is `None`) installs the skill itself. A partial run installs only
    /// requested names; for a URL skill, those are the requested names cached from a URL.
    pub(super) fn skill_pairs(&self, skill: &bom::SkillDefinition, requested: Option<&HashSet<String>>) -> Vec<(String, String)>
    {
        match requested
        {
            | None => vec![(skill.derive_name().to_string(), skill.source.clone())],
            | Some(requested) if github::is_url(&skill.source) == true =>
                requested.iter().filter(|name| self.cached_skill_dir(name).is_dir() == true).map(|name| (name.clone(), skill.source.clone())).collect(),
            | Some(requested) => requested.get(skill.derive_name()).map(|name| (name.clone(), skill.source.clone())).into_iter().collect()
        }
    }

    /// Returns true when a resolved workspace target matches a partial file selector
    fn target_matches_partial_files(&self, target: &Path, partial_files: &HashSet<String>, workspace: &Path) -> bool
    {
        let normalized_target = normalize_path(target);
        partial_files.iter().any(|requested| {
            let raw = Path::new(requested.as_str());
            let resolved = if raw.is_absolute() == true
            {
                normalize_path(raw)
            }
            else
            {
                normalize_path(&workspace.join(raw))
            };
            resolved == normalized_target
        })
    }

    /// Resolves all files against already loaded catalogs
    ///
    /// Same as [`Self::resolve_all_files`], but lets callers that resolve repeatedly (partial
    /// update, merge) load the shipped and overlay catalogs once.
    ///
    /// # Errors
    ///
    /// Returns an error if the agent or language is unknown, the agent is missing from one of the
    /// two catalogs, or any source resolution fails
    pub fn resolve_all_files_with(&self, options: &UpdateOptions, catalogs: &EffectiveCatalogs) -> Result<ResolvedFiles>
    {
        // Creating the temp dir cannot fail in practice; it shares the error path of the template check.
        let temp_dir = crate::template_manager::require_global_templates(&self.config_dir).and_then(|()| tempfile::TempDir::new().map_err(anyhow::Error::from))?;

        let config = &catalogs.templates;
        let agent_catalog = &catalogs.agents;

        if let Some(agent_name) = options.agent
        {
            catalogs.require_known_agent(agent_name)?;
        }

        if let Some(lang) = options.lang
        {
            catalogs.require_known_language(lang)?;
        }

        let workspace = &self.workspace;

        let main_config = config.main.as_ref().ok_or_else(|| anyhow::anyhow!("Missing 'main' section in templates.yml"))?;
        let main_target = self.resolve(&main_config.target);
        let skill_only_partial = options.partial.is_some_and(|partial| partial.files.is_empty() == true && partial.skills.is_empty() == false);
        let main_source = if skill_only_partial == true || options.local_cache_only == true
        {
            self.config_dir.join(&main_config.source)
        }
        else
        {
            self.resolve_source_to_path(&main_config.source, temp_dir.path(), false)?
        };

        if options.partial.is_none() == true && main_source.exists() == false
        {
            return Err(anyhow::anyhow!("Main template not found: {}", main_source.display()));
        }

        let mut fragments: Vec<(PathBuf, String)> = Vec::new();
        let mut directories_to_create: Vec<PathBuf> = Vec::new();
        let temp_path = temp_dir.path();
        let local_cache_only = options.local_cache_only;
        let partial_files = options.partial.map(|partial| partial.files);
        let mut run = Resolution {
            agent_catalog,
            agent: options.agent,
            installed_agents: options.installed_agents,
            requested: options.partial.map(|partial| partial.skills),
            temp_path,
            local_cache_only,
            files: Vec::new()
        };
        // A partial refresh reports a file missing from the cache; a full run installs what the cache has.
        let require_cached = options.partial.is_some() == true && local_cache_only == true;

        let mut process_errors: Vec<String> = Vec::new();
        {
            let mut process_entry = |source: &str, target: &str, category: &str, lang: &str, agent: &str| {
                let target_path = self.resolve(target);
                if partial_files.is_some_and(|files| self.target_matches_partial_files(&target_path, files, workspace) == false) == true
                {
                    return;
                }
                match self.source_file(source, temp_path, local_cache_only, require_cached)
                {
                    | Ok(Some(source_path)) if target.starts_with("$instructions") == true => fragments.push((source_path, category.to_string())),
                    | Ok(Some(source_path)) => run.files.push(ResolvedFile::new(source_path, target_path, lang, agent, Self::tracker_category_for_section(category))),
                    | Ok(None) =>
                    {}
                    | Err(e) => process_errors.push(format!("Failed to resolve {}: {}", source, e))
                }
            };

            for entry in &config.preamble
            {
                process_entry(&entry.source, &entry.target, "preamble", LANG_NONE, AGENT_ALL);
            }
            for entry in &config.principles
            {
                process_entry(&entry.source, &entry.target, "principles", LANG_NONE, AGENT_ALL);
            }
            if options.mission.is_none() == true
            {
                for entry in &config.mission
                {
                    process_entry(&entry.source, &entry.target, "mission", LANG_NONE, AGENT_ALL);
                }
            }
            if let Some(lang) = options.lang
            {
                for file_entry in &bom::resolve_language_files(lang, config)?
                {
                    process_entry(&file_entry.source, &file_entry.target, "languages", lang, AGENT_ALL);
                }
            }
            for file_entry in config.integration.values().flat_map(|integration| &integration.files)
            {
                process_entry(&file_entry.source, &file_entry.target, "integration", LANG_NONE, AGENT_ALL);
            }
            if let Some(agent_name) = options.agent
            {
                for entry in config.agents.get(agent_name).into_iter().flat_map(|agent| agent.instructions.iter().chain(&agent.prompts))
                {
                    process_entry(&entry.source, &entry.target, "agent", LANG_NONE, agent_name);
                }
            }
        }

        // A partial refresh fails on any unresolvable selected file; a full run warns and goes on.
        require!(options.partial.is_none() == true || process_errors.is_empty() == true, Err(anyhow::anyhow!("{}", process_errors.join("\n"))));
        for err in &process_errors
        {
            self.ui.warn(&err.yellow().to_string());
        }

        if options.partial.is_none() == true &&
            let Some(agent_name) = options.agent
        {
            directories_to_create.extend(agent_defaults::get_workspace_marker_dirs_from_catalog(agent_catalog, agent_name, workspace));
            directories_to_create.extend(config.agents.get(agent_name).into_iter().flat_map(|agent| &agent.directories).map(|dir| self.resolve(&dir.target)));
            let mut seen = HashSet::new();
            directories_to_create.retain(|dir| seen.insert(dir.clone()) == true);
        }

        // A known agent has a skill directory and a templates entry (`require_known_agent` above).
        let agent_skill_dir =
            options.agent.and_then(|agent| agent_defaults::get_skill_dir_from_catalog(agent_catalog, agent)).map(|dir| self.resolve(dir)).unwrap_or_default();
        if let Some(agent_name) = options.agent
        {
            let agent_skills = config.agents.get(agent_name).map(|agent| agent.skills.as_slice()).unwrap_or_default();
            for (dir, group) in self.group_skills_by_target(&run, agent_skills, &agent_skill_dir)
            {
                let pairs: Vec<(String, String)> = group.iter().flat_map(|skill| self.skill_pairs(skill, run.requested)).collect();
                self.install_skills(&mut run, &pairs, &dir, LANG_NONE, agent_name)?;
            }
        }

        let non_agent_skill_dirs = self.non_agent_skill_target_dirs(&run);
        if let Some(lang) = options.lang
        {
            // Skill resolution fails only where file resolution above already failed (unknown language, include cycle).
            let lang_skills = bom::resolve_language_skills(lang, config).unwrap_or_default();
            self.install_non_agent_skills(&mut run, &lang_skills, &non_agent_skill_dirs, lang, AGENT_ALL)?;
        }

        // Top-level skills are owned by the run's language and agent; a partial refresh leaves them unowned.
        let (top_lang, top_agent) = match options.partial
        {
            | Some(_) => (LANG_NONE, AGENT_ALL),
            | None => (options.lang.unwrap_or(LANG_NONE), options.agent.unwrap_or(AGENT_ALL))
        };
        self.install_non_agent_skills(&mut run, &config.skills, &non_agent_skill_dirs, top_lang, top_agent)?;

        // When adding a native-only agent after language install, hydrate language skills from
        // templates into the agent's native skill dir (placement, not a copy of .agents/skills/).
        if options.partial.is_none() == true &&
            options.lang.is_none() == true &&
            let Some(agent_name) = options.agent &&
            agent_defaults::reads_cross_client_skills_from_catalog(agent_catalog, agent_name) == false
        {
            self.hydrate_language_skills_for_native_agent(&mut run, &agent_skill_dir, config, options.installed_languages)?;
        }

        let ctx = TemplateContext { source: main_source, target: main_target, fragments, template_version: config.version };
        let mut files_to_copy = run.files;
        for entry in &mut files_to_copy
        {
            entry.provenance.origin = catalogs.origin_of(&entry.source).map(str::to_string);
        }
        merge_identical_entries(&mut files_to_copy);

        Ok(ResolvedFiles { context: ctx, files: files_to_copy, directories: directories_to_create, _temp_dir: temp_dir })
    }

    /// Builds a map from resolved workspace target path to fresh template content
    ///
    /// Calls `resolve_all_files()` and reads each source file into a `HashMap`.
    /// For the main AGENTS.md, generates a fresh merged version with all fragments
    /// filled in. This is consumed by the merge command to compare against disk.
    ///
    /// # Arguments
    ///
    /// * `options` - Aggregated CLI parameters controlling which sections are resolved
    /// * `catalogs` - Shipped catalogs merged with agent overlays
    ///
    /// # Errors
    ///
    /// Returns an error if file resolution or reading fails
    pub fn build_target_content_map(&self, options: &UpdateOptions, catalogs: &EffectiveCatalogs) -> Result<HashMap<PathBuf, ResolvedContent>>
    {
        let resolved = self.resolve_all_files_with(options, catalogs)?;
        let mut map: HashMap<PathBuf, ResolvedContent> = HashMap::new();

        let fresh_main = Self::generate_fresh_main(&resolved.context, options)?;
        let main_target = normalize_path(&resolved.context.target);
        map.insert(main_target, ResolvedContent { content: fresh_main, provenance: options.main_provenance() });

        for entry in &resolved.files
        {
            // Binary files such as images in a skill are not merged.
            if let Ok(content) = fs::read_to_string(&entry.source)
            {
                map.insert(normalize_path(&entry.target), ResolvedContent { content, provenance: entry.provenance.clone() });
            }
        }

        Ok(map)
    }
}
