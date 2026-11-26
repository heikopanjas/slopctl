//! Skill placement: which directories receive a copy of each skill, and the files to copy

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{ResolvedFile, TemplateEngine};
use crate::{
    Result, agent_defaults,
    bom::{self, TemplateConfig},
    file_tracker::AGENT_ALL,
    github
};

/// Values every skill placement step of one `resolve_all_files_with` run shares, and the files it collects
pub(super) struct Resolution<'a>
{
    pub(super) agent_catalog:    &'a agent_defaults::AgentCatalog,
    /// The run's `--agent`
    pub(super) agent:            Option<&'a str>,
    /// Skills a partial run refreshes; `None` places every skill
    pub(super) requested:        Option<&'a HashSet<String>>,
    /// Temporary directory for GitHub downloads
    pub(super) temp_path:        &'a Path,
    /// Read URL skills from the global cache only
    pub(super) local_cache_only: bool,
    /// Files resolved so far
    pub(super) files:            Vec<ResolvedFile>
}

impl TemplateEngine
{
    /// Resolves a skill `target` field to an absolute base directory
    ///
    /// Bare `"$workspace"` returns `default` — the contextually correct skill dir for
    /// this skill type and agent (cross-client dir for cross-client agents on non-agent
    /// skills; native dir for agent-specific skills). This keeps `target: "$workspace"`
    /// semantically consistent with the `None` case and avoids routing skills to a
    /// native agent dir when the agent also scans the cross-client dir.
    ///
    /// Bare `"$userprofile"` resolves to the agent's userprofile skill dir, or to
    /// `~/.agents/skills` as fallback. Use this when
    /// you explicitly want a user-global (not workspace-local) installation.
    ///
    /// Any full path (e.g. `"$workspace/.agents/skills"`) is resolved via
    /// `resolve` as-is. `None` also falls back to `default`.
    fn resolve_skill_target(&self, run: &Resolution, target: Option<&str>, default: &Path) -> PathBuf
    {
        let Some(t) = target
        else
        {
            return default.to_path_buf();
        };

        if t == agent_defaults::PLACEHOLDER_WORKSPACE
        {
            // Treat bare "$workspace" as "use the smart contextual default" so that
            // explicit `target: '$workspace'` in templates.yml has the same routing as
            // no target at all.  This avoids native-dir routing for cross-client agents.
            return default.to_path_buf();
        }

        if t == agent_defaults::PLACEHOLDER_USERPROFILE
        {
            let raw = run
                .agent
                .map(|agent_name| agent_defaults::get_effective_userprofile_skill_dir_from_catalog(run.agent_catalog, agent_name))
                .unwrap_or_else(|| agent_defaults::USERPROFILE_SKILL_DIR.to_string());
            return self.resolve(&raw);
        }

        self.resolve(t)
    }

    /// Groups a skill list by their resolved install base directory
    ///
    /// Skills with an explicit `target` are routed to their resolved dir;
    /// skills without `target` use `default`. Returns a `Vec` of `(dir, skills)`
    /// pairs in insertion order, preserving the original skill ordering within each group.
    pub(super) fn group_skills_by_target<'s>(
        &self, run: &Resolution, skills: &'s [bom::SkillDefinition], default: &Path
    ) -> Vec<(PathBuf, Vec<&'s bom::SkillDefinition>)>
    {
        let mut order: Vec<PathBuf> = Vec::new();
        let mut map: HashMap<PathBuf, Vec<&bom::SkillDefinition>> = HashMap::new();

        for skill in skills
        {
            let dir = self.resolve_skill_target(run, skill.target.as_deref(), default);
            if map.contains_key(&dir) == false
            {
                order.push(dir.clone());
            }
            map.entry(dir).or_default().push(skill);
        }

        order
            .into_iter()
            .map(|dir| {
                let skills = map.remove(&dir).unwrap_or_default();
                (dir, skills)
            })
            .collect()
    }

    /// Returns true when a skill uses smart multi-target distribution (omitted target or bare `$workspace`).
    fn skill_uses_smart_distribution(target: Option<&str>) -> bool
    {
        target.is_none() == true || target == Some(agent_defaults::PLACEHOLDER_WORKSPACE)
    }

    /// Compute all workspace skill directories for non-agent-specific skills.
    ///
    /// Distributes language and top-level skills based on installed agents:
    /// - no agents: `.agents/skills/` only
    /// - cross-client agents: one shared copy in `.agents/skills/`
    /// - native-only agents: one copy per native skill dir
    /// - mixed: both shared and each native-only copy
    pub(super) fn non_agent_skill_target_dirs(&self, run: &Resolution) -> Vec<PathBuf>
    {
        let agent_catalog = run.agent_catalog;
        let cross_client_dir = self.resolve(agent_defaults::CROSS_CLIENT_SKILL_DIR);
        let mut installed = agent_defaults::detect_all_installed_agents_from_catalog(agent_catalog, &self.workspace);
        installed.extend(run.agent.map(str::to_string));
        let reads_cross_client = |agent_name: &String| agent_defaults::reads_cross_client_skills_from_catalog(agent_catalog, agent_name) == true;

        let mut dirs: Vec<PathBuf> = Vec::new();
        if installed.is_empty() == true || installed.iter().any(reads_cross_client) == true
        {
            dirs.push(cross_client_dir.clone());
        }
        // Native-only agents with a `$userprofile` skill dir get no workspace copy.
        dirs.extend(
            installed
                .iter()
                .filter(|agent_name| reads_cross_client(agent_name) == false)
                .filter_map(|agent_name| agent_defaults::get_skill_dir_from_catalog(agent_catalog, agent_name))
                .filter(|raw_skill_dir| raw_skill_dir.starts_with(agent_defaults::PLACEHOLDER_WORKSPACE) == true)
                .map(|raw_skill_dir| self.resolve(raw_skill_dir))
        );
        let mut seen = HashSet::new();
        dirs.retain(|dir| seen.insert(dir.clone()) == true);

        if dirs.is_empty() == true
        {
            dirs.push(cross_client_dir);
        }

        dirs
    }

    /// Installs non-agent-specific skills into their target directories
    ///
    /// A skill with an omitted target or bare `$workspace` goes into every directory of
    /// `target_dirs` (smart distribution); an explicit target names its own directory. In a partial
    /// run (`requested`), only the requested skills are installed. Callers pass at least one target
    /// directory; `non_agent_skill_target_dirs` never returns an empty list.
    pub(super) fn install_non_agent_skills(
        &self, run: &mut Resolution, skills: &[bom::SkillDefinition], target_dirs: &[PathBuf], lang: &str, agent: &str
    ) -> Result<()>
    {
        let default_dir = target_dirs.first().cloned().unwrap_or_default();
        for (dir, group) in self.group_skills_by_target(run, skills, &default_dir)
        {
            for skill in group
            {
                let pairs = self.skill_pairs(skill, run.requested);
                let dirs = if Self::skill_uses_smart_distribution(skill.target.as_deref()) == true
                {
                    target_dirs
                }
                else
                {
                    std::slice::from_ref(&dir)
                };
                for target_dir in dirs
                {
                    self.install_skills(run, &pairs, target_dir, lang, agent)?;
                }
            }
        }

        Ok(())
    }

    /// Hydrate language skills for already-installed languages into a native-only agent directory.
    ///
    /// Hydration is best effort: a language that left the catalog has no skills to place. It runs
    /// only for a non-partial run with an agent and without a language, so `run` already carries
    /// that agent and no skill selection.
    pub(super) fn hydrate_language_skills_for_native_agent(
        &self, run: &mut Resolution, native_skill_dir: &Path, config: &TemplateConfig, installed_languages: &[String]
    ) -> Result<()>
    {
        let target_dirs = [native_skill_dir.to_path_buf()];
        for lang in installed_languages
        {
            let lang_skills = bom::resolve_language_skills(lang, config).unwrap_or_default();
            self.install_non_agent_skills(run, &lang_skills, &target_dirs, lang, AGENT_ALL)?;
        }

        Ok(())
    }

    /// Install skills into the given skill directory
    ///
    /// For each skill, resolves the source (local or GitHub) and adds file entries
    /// to the files_to_copy list. GitHub skills are discovered via SKILL.md scanning
    /// and downloaded recursively (including subdirectories). Local skills are copied
    /// recursively; absolute paths are used directly while relative paths are resolved
    /// against the global template cache.
    ///
    /// # Arguments
    ///
    /// * `run` - The resolution run: temp directory for GitHub downloads, cache-only mode, and the collected files
    /// * `skills` - (name, source) pairs
    /// * `skill_base_dir` - Resolved target directory for skills
    pub(super) fn install_skills(&self, run: &mut Resolution, skills: &[(String, String)], skill_base_dir: &Path, lang: &str, agent: &str) -> Result<()>
    {
        for (skill_name, source) in skills
        {
            let (skill_name, source) = (skill_name.as_str(), source.as_str());
            if github::is_url(source) == true
            {
                if run.local_cache_only == true
                {
                    let source_dir = self.cached_skill_dir(skill_name);
                    require!(
                        source_dir.is_dir() == true,
                        Err(anyhow::anyhow!("Skill '{}' not found in local template cache. Run 'slopctl templates --update' first.", skill_name))
                    );
                    let target_base = skill_base_dir.join(skill_name);
                    Self::collect_local_skill_files(&source_dir, &target_base, lang, agent, &mut run.files);
                    continue;
                }

                let parsed = github::parse_github_url(source).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL for skill '{}': {}", skill_name, source))?;

                self.ui.info(&format!("Installing skills from {}...", source.yellow()));

                let staging = run.temp_path.join(format!("repo_{}_{}", parsed.owner, parsed.repo));
                let repo_root = self.github.fetch_repo_extracted_into(&parsed.owner, &parsed.repo, &parsed.branch, &staging)?;
                for (name, skill_path) in github::discover_skills_at(&repo_root, &parsed, source, &self.ui)
                {
                    let target_base = skill_base_dir.join(&name);
                    self.ui.info(&format!("Installing skill '{}' from GitHub...", name.green()));
                    Self::collect_local_skill_files(&skill_path, &target_base, lang, agent, &mut run.files);
                }
            }
            else
            {
                let source_path = Path::new(source);
                let source_dir = if source_path.is_absolute() == true
                {
                    source_path.to_path_buf()
                }
                else
                {
                    self.config_dir.join(source)
                };
                let label = if source_path.is_absolute() == true
                {
                    source
                }
                else
                {
                    "local templates"
                };

                let target_base = skill_base_dir.join(skill_name);
                if source_dir.exists() == true && run.local_cache_only == false
                {
                    self.ui.info(&format!("Installing skill '{}' from {}...", skill_name.green(), label.yellow()));
                }
                if source_dir.is_dir() == true
                {
                    Self::collect_local_skill_files(&source_dir, &target_base, lang, agent, &mut run.files);
                }
                else if source_dir.is_file() == true
                {
                    // A single-file skill keeps its file name inside the skill directory.
                    let target = target_base.join(source_dir.file_name().unwrap_or_default());
                    run.files.push(ResolvedFile::new(source_dir, target, lang, agent, "skill"));
                }
                else if run.local_cache_only == true
                {
                    return Err(anyhow::anyhow!("Skill '{}' not found in local template cache. Run 'slopctl templates --update' first.", skill_name));
                }
                else
                {
                    self.ui.warn(&format!("Skill source not found: {}", source.yellow()));
                }
            }
        }

        Ok(())
    }

    /// Recursively collect all files from a local skill directory
    ///
    /// Unreadable directories and entries are skipped, like in the other directory walks.
    pub fn collect_local_skill_files(source_dir: &Path, target_base: &Path, lang: &str, agent: &str, files_to_copy: &mut Vec<ResolvedFile>)
    {
        for entry in crate::utils::read_dir_lenient(source_dir)
        {
            let path = entry.path();
            let target = target_base.join(entry.file_name());
            if path.is_dir() == true
            {
                Self::collect_local_skill_files(&path, &target, lang, agent, files_to_copy);
            }
            else if path.is_file() == true
            {
                files_to_copy.push(ResolvedFile::new(path, target, lang, agent, "skill"));
            }
        }
    }
}
