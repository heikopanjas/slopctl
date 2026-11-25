//! Download management functionality for slopctl
//!
//! Caches URL-based skills from GitHub repository tarballs.

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf
};

use owo_colors::OwoColorize;

use crate::{
    Result,
    bom::TemplateConfig,
    github::{self, GitHub},
    ui::Ui
};

/// Skill names discovered per URL-based skill source, keyed by the source URL
pub type UrlSkillNames = BTreeMap<String, Vec<String>>;

/// Manages downloading templates from remote sources
///
/// The `DownloadManager` handles all operations related to downloading
/// templates from GitHub repositories.
pub struct DownloadManager
{
    config_dir: PathBuf,
    github:     GitHub,
    ui:         Ui
}

impl DownloadManager
{
    /// Creates a new DownloadManager instance
    ///
    /// # Arguments
    ///
    /// * `config_dir` - Path to the global template storage directory
    /// * `github` - GitHub endpoints for the skill downloads
    /// * `ui` - Destination for progress messages
    pub fn new(config_dir: PathBuf, github: GitHub, ui: Ui) -> Self
    {
        Self { config_dir, github, ui }
    }

    /// Caches every URL-based skill of `config` into `config_dir/skills/<name>/`
    ///
    /// One tarball is fetched per external repository; `tarball_cache` also holds tarballs fetched earlier in the run. A URL can yield several skills (a
    /// repository root containing many skill directories), so the discovered names are returned
    /// per URL; the template cache manifest records them.
    ///
    /// # Errors
    ///
    /// Returns an error if a skill URL is invalid or cannot be fetched
    pub fn cache_url_skills(&self, tarball_cache: &mut github::RepoTarballCache, config: &TemplateConfig) -> Result<UrlSkillNames>
    {
        let mut url_skills = UrlSkillNames::new();
        for source in Self::collect_url_skill_sources(config)
        {
            let names = self.download_url_skill_to_cache(tarball_cache, &source)?;
            url_skills.insert(source, names);
        }
        Ok(url_skills)
    }

    /// Collects deduplicated URL-based skill sources from all config sections
    fn collect_url_skill_sources(config: &TemplateConfig) -> Vec<String>
    {
        let mut seen = HashSet::new();
        let mut sources = Vec::new();

        let all_skills = config
            .skills
            .iter()
            .chain(config.agents.values().flat_map(|a| &a.skills))
            .chain(config.languages.values().flat_map(|l| &l.skills))
            .chain(config.shared.values().flat_map(|s| &s.skills));

        for skill in all_skills
        {
            if github::is_url(&skill.source) == true && seen.insert(skill.source.clone()) == true
            {
                sources.push(skill.source.clone());
            }
        }

        sources
    }

    /// Downloads a URL-based skill repository into `config_dir/skills/<name>/` and returns the skill names
    fn download_url_skill_to_cache(&self, cache: &mut github::RepoTarballCache, source: &str) -> Result<Vec<String>>
    {
        let parsed = github::parse_github_url(source).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL for skill cache: {}", source))?;

        self.ui.info(&format!("Caching skills from {}...", source.yellow()));

        let key = github::RepoTarballKey::from_github_url(&parsed);
        let repo_root = cache.repo_root(&self.github, &key)?;
        let search_root = if parsed.path.is_empty() == true
        {
            repo_root.to_path_buf()
        }
        else
        {
            repo_root.join(&parsed.path)
        };

        let discovered = github::discover_skills_in_dir(&search_root);
        if discovered.is_empty() == true
        {
            self.ui.warn(&format!("No skills found (no SKILL.md) at {}", source.yellow()));
            return Ok(Vec::new());
        }

        let mut names = Vec::with_capacity(discovered.len());
        for (skill_name, skill_path) in discovered
        {
            let dest = self.config_dir.join("skills").join(&skill_name);
            self.ui.progress(&format!("Caching skill '{}'... ", skill_name.green()));
            github::copy_skill_tree(&skill_path, &dest)?;
            self.ui.done(true);
            names.push(skill_name);
        }

        Ok(names)
    }
}

#[cfg(test)] mod tests;
