//! Download management functionality for slopctl
//!
//! Handles downloading templates from GitHub repositories.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Write},
    path::PathBuf
};

use owo_colors::OwoColorize;

use crate::{
    Result,
    agent_defaults::{self, AGENT_DEFAULTS_FILE},
    bom::TemplateConfig,
    github::{self, GitHub},
    model_defaults::{self, MODEL_DEFAULTS_FILE}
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
    github:     GitHub
}

impl DownloadManager
{
    /// Creates a new DownloadManager instance
    ///
    /// # Arguments
    ///
    /// * `config_dir` - Path to the global template storage directory
    pub fn new(config_dir: PathBuf, github: GitHub) -> Self
    {
        Self { config_dir, github }
    }

    /// Downloads templates from a GitHub URL
    ///
    /// Downloads template files from a GitHub repository based on templates.yml configuration.
    ///
    /// # Arguments
    ///
    /// * `url` - GitHub URL to download from
    ///
    /// # Returns
    ///
    /// The skill names discovered for each URL-based skill source (see [`Self::cache_url_skills`])
    ///
    /// # Errors
    ///
    /// Returns an error if URL parsing or download fails
    pub fn download_templates_from_url(&self, url: &str) -> Result<UrlSkillNames>
    {
        let parsed =
            github::parse_github_url(url).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL format. Expected: https://github.com/owner/repo/tree/branch/path"))?;

        println!("{} Repository: {}/{} (branch: {})", "→".blue(), parsed.owner.green(), parsed.repo.green(), parsed.branch.yellow());

        // Build base raw URL
        let base_url = format!("{}/{}/{}/{}", self.github.raw_base, parsed.owner, parsed.repo, parsed.branch);
        let url_path = if parsed.path.is_empty() == false
        {
            format!("/{}", parsed.path)
        }
        else
        {
            String::new()
        };

        fs::create_dir_all(&self.config_dir)?;

        let mut tarball_cache = github::RepoTarballCache::new();

        // Load template configuration
        let config = self.load_template_config(&base_url, &url_path)?;

        // Helper closure to download a file entry
        let download_entry = |source: &str| -> Result<()> {
            let file_url = format!("{}{}/{}", base_url, url_path, source);
            let dest_path = self.config_dir.join(source);

            print!("{} Downloading {}... ", "→".blue(), source.yellow());
            io::stdout().flush()?;

            match self.github.download_file(&file_url, &dest_path)
            {
                | Ok(_) => println!("{}", "✓".green()),
                | Err(error) =>
                {
                    println!("{} ({})", "✗".red(), error);
                    return Err(error);
                }
            }
            Ok(())
        };

        // Download main AGENTS.md template if present
        if let Some(main) = &config.main
        {
            download_entry(&main.source)?;
        }

        for entry in &config.preamble
        {
            download_entry(&entry.source)?;
        }

        for entry in &config.principles
        {
            download_entry(&entry.source)?;
        }

        for entry in &config.mission
        {
            download_entry(&entry.source)?;
        }

        // Download shared file groups (used by language includes)
        for shared_config in config.shared.values()
        {
            for file_entry in &shared_config.files
            {
                download_entry(&file_entry.source)?;
            }
        }

        // Download language templates
        for lang_config in config.languages.values()
        {
            for file_entry in &lang_config.files
            {
                download_entry(&file_entry.source)?;
            }
        }

        for integration_config in config.integration.values()
        {
            for file_entry in &integration_config.files
            {
                download_entry(&file_entry.source)?;
            }
        }

        for agent_config in config.agents.values()
        {
            for entry in agent_config.instructions.iter().chain(&agent_config.prompts)
            {
                download_entry(&entry.source)?;
            }
        }

        // Copy bundled skill directories from a single template-repo tarball
        let skill_sources = Self::collect_local_skill_sources(&config);
        for source in &skill_sources
        {
            self.copy_template_skill_from_tarball(&mut tarball_cache, &parsed, source)?;
        }

        let url_skills = self.cache_url_skills_with(&mut tarball_cache, &config)?;

        println!("{} Templates downloaded successfully", "✓".green());

        Ok(url_skills)
    }

    /// Caches every URL-based skill of `config` into `config_dir/skills/<name>/`
    ///
    /// One tarball is fetched per external repository. A URL can yield several skills (a
    /// repository root containing many skill directories), so the discovered names are returned
    /// per URL; the template cache manifest records them.
    ///
    /// # Errors
    ///
    /// Returns an error if a skill URL is invalid or cannot be fetched
    pub fn cache_url_skills(&self, config: &TemplateConfig) -> Result<UrlSkillNames>
    {
        self.cache_url_skills_with(&mut github::RepoTarballCache::new(), config)
    }

    /// [`Self::cache_url_skills`] reusing an existing tarball cache
    fn cache_url_skills_with(&self, tarball_cache: &mut github::RepoTarballCache, config: &TemplateConfig) -> Result<UrlSkillNames>
    {
        let mut url_skills = UrlSkillNames::new();
        for source in Self::collect_url_skill_sources(config)
        {
            let names = self.download_url_skill_to_cache(tarball_cache, &source)?;
            url_skills.insert(source, names);
        }
        Ok(url_skills)
    }

    /// Downloads the agent defaults catalog from a GitHub URL
    ///
    /// Downloads only `agent-defaults.yml` into the global template cache.
    ///
    /// # Arguments
    ///
    /// * `url` - GitHub URL to download from
    ///
    /// # Errors
    ///
    /// Returns an error if URL parsing or download fails
    pub fn download_agent_defaults_from_url(&self, url: &str) -> Result<()>
    {
        let parsed =
            github::parse_github_url(url).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL format. Expected: https://github.com/owner/repo/tree/branch/path"))?;

        println!("{} Repository: {}/{} (branch: {})", "→".blue(), parsed.owner.green(), parsed.repo.green(), parsed.branch.yellow());

        let base_url = format!("{}/{}/{}/{}", self.github.raw_base, parsed.owner, parsed.repo, parsed.branch);
        let url_path = if parsed.path.is_empty() == false
        {
            format!("/{}", parsed.path)
        }
        else
        {
            String::new()
        };

        let catalog_url = format!("{}{}/{}", base_url, url_path, AGENT_DEFAULTS_FILE);
        let temp_dir = tempfile::TempDir::new()?;
        let temp_path = temp_dir.path().join(AGENT_DEFAULTS_FILE);

        print!("{} Downloading {}... ", "→".blue(), AGENT_DEFAULTS_FILE.yellow());
        io::stdout().flush()?;

        match self.github.download_file(&catalog_url, &temp_path)
        {
            | Ok(_) =>
            {
                agent_defaults::load_agent_catalog_file(&temp_path)?;
                fs::create_dir_all(&self.config_dir)?;
                fs::copy(&temp_path, self.config_dir.join(AGENT_DEFAULTS_FILE))?;
                println!("{}", "✓".green());
                Ok(())
            }
            | Err(e) =>
            {
                println!("{}", "✗".red());
                Err(anyhow::anyhow!("Failed to download {}: {}", AGENT_DEFAULTS_FILE, e))
            }
        }
    }

    /// Downloads the model defaults catalog from a GitHub URL
    ///
    /// Downloads only `model-defaults.yml` into the global template cache.
    ///
    /// # Arguments
    ///
    /// * `url` - GitHub URL to download from
    ///
    /// # Errors
    ///
    /// Returns an error if URL parsing or download fails
    pub fn download_model_defaults_from_url(&self, url: &str) -> Result<()>
    {
        let parsed =
            github::parse_github_url(url).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL format. Expected: https://github.com/owner/repo/tree/branch/path"))?;

        println!("{} Repository: {}/{} (branch: {})", "→".blue(), parsed.owner.green(), parsed.repo.green(), parsed.branch.yellow());

        let base_url = format!("{}/{}/{}/{}", self.github.raw_base, parsed.owner, parsed.repo, parsed.branch);
        let url_path = if parsed.path.is_empty() == false
        {
            format!("/{}", parsed.path)
        }
        else
        {
            String::new()
        };

        let catalog_url = format!("{}{}/{}", base_url, url_path, MODEL_DEFAULTS_FILE);
        let temp_dir = tempfile::TempDir::new()?;
        let temp_path = temp_dir.path().join(MODEL_DEFAULTS_FILE);

        print!("{} Downloading {}... ", "→".blue(), MODEL_DEFAULTS_FILE.yellow());
        io::stdout().flush()?;

        match self.github.download_file(&catalog_url, &temp_path)
        {
            | Ok(_) =>
            {
                model_defaults::load_model_catalog_file(&temp_path)?;
                fs::create_dir_all(&self.config_dir)?;
                fs::copy(&temp_path, self.config_dir.join(MODEL_DEFAULTS_FILE))?;
                println!("{}", "✓".green());
                Ok(())
            }
            | Err(e) =>
            {
                println!("{}", "✗".red());
                Err(anyhow::anyhow!("Failed to download {}: {}", MODEL_DEFAULTS_FILE, e))
            }
        }
    }

    /// Collects deduplicated local-path skill sources from all config sections
    ///
    /// Gathers skill sources from top-level skills, agent skills, language skills,
    /// and shared group skills. Skips URL-based sources (handled at install time).
    fn collect_local_skill_sources(config: &TemplateConfig) -> Vec<String>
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
            if github::is_url(&skill.source) == false && seen.insert(skill.source.clone()) == true
            {
                sources.push(skill.source.clone());
            }
        }

        sources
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

    /// Copies a bundled skill directory from the template repository tarball
    fn copy_template_skill_from_tarball(&self, cache: &mut github::RepoTarballCache, parsed: &github::GitHubUrl, source: &str) -> Result<()>
    {
        let key = github::RepoTarballKey::from_github_url(parsed);
        let repo_root = cache.repo_root(&self.github, &key)?;
        let skill_src = repo_root.join(github::repo_relative_template_path(parsed, source));
        let skill_dest = self.config_dir.join(source);

        print!("{} Caching {}... ", "→".blue(), source.yellow());
        io::stdout().flush()?;

        if skill_src.is_dir() == false
        {
            return Err(anyhow::anyhow!("Skill source not found in repository tarball: {}", skill_src.display()));
        }

        github::copy_skill_tree(&skill_src, &skill_dest)?;
        println!("{}", "✓".green());
        Ok(())
    }

    /// Downloads a URL-based skill repository into `config_dir/skills/<name>/` and returns the skill names
    fn download_url_skill_to_cache(&self, cache: &mut github::RepoTarballCache, source: &str) -> Result<Vec<String>>
    {
        let parsed = github::parse_github_url(source).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL for skill cache: {}", source))?;

        println!("{} Caching skills from {}...", "→".blue(), source.yellow());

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
            println!("{} No skills found (no SKILL.md) at {}", "!".yellow(), source.yellow());
            return Ok(Vec::new());
        }

        let mut names = Vec::with_capacity(discovered.len());
        for (skill_name, skill_path) in discovered
        {
            let dest = self.config_dir.join("skills").join(&skill_name);
            print!("{} Caching skill '{}'... ", "→".blue(), skill_name.green());
            io::stdout().flush()?;
            github::copy_skill_tree(&skill_path, &dest)?;
            println!("{}", "✓".green());
            names.push(skill_name);
        }

        Ok(names)
    }

    /// Loads template configuration from templates.yml
    ///
    /// Downloads templates.yml from the remote URL.
    ///
    /// # Arguments
    ///
    /// * `base_url` - Base URL for downloading templates.yml from GitHub
    /// * `url_path` - Path within the repository
    ///
    /// # Errors
    ///
    /// Returns an error if templates.yml cannot be loaded or parsed
    fn load_template_config(&self, base_url: &str, url_path: &str) -> Result<TemplateConfig>
    {
        let config_path = self.config_dir.join("templates.yml");
        let config_url = format!("{}{}/templates.yml", base_url, url_path);

        print!("{} Downloading templates.yml... ", "→".blue());
        io::stdout().flush()?;

        match self.github.download_file(&config_url, &config_path)
        {
            | Ok(_) => println!("{}", "✓".green()),
            | Err(e) =>
            {
                println!("{}", "✗".red());
                return Err(anyhow::anyhow!("Failed to download templates.yml: {}", e));
            }
        }

        let content = fs::read_to_string(&config_path)?;
        let config: TemplateConfig = serde_yaml::from_str(&content)?;
        Ok(config)
    }
}

#[cfg(test)] mod tests;
