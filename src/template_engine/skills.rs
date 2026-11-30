//! The files of each placed skill copy (`crate::placement` decides which copies exist)

use std::{collections::HashSet, path::Path};

use owo_colors::OwoColorize;

use super::{ResolvedFile, TemplateEngine};
use crate::{Result, file_tracker::Provenance, github};

/// Values every skill placement step of one `resolve_all_files_with` run shares, and the files it collects
pub(super) struct Resolution<'a>
{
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
    /// * `owners` - Provenance recorded on every file of the copies
    pub(super) fn install_skills(&self, run: &mut Resolution, skills: &[(String, String)], skill_base_dir: &Path, owners: &Provenance) -> Result<()>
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
                    Self::collect_local_skill_files(&source_dir, &target_base, owners, &mut run.files);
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
                    Self::collect_local_skill_files(&skill_path, &target_base, owners, &mut run.files);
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
                    Self::collect_local_skill_files(&source_dir, &target_base, owners, &mut run.files);
                }
                else if source_dir.is_file() == true
                {
                    // A single-file skill keeps its file name inside the skill directory.
                    let target = target_base.join(source_dir.file_name().unwrap_or_default());
                    run.files.push(ResolvedFile { source: source_dir, target, provenance: owners.clone() });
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
    pub fn collect_local_skill_files(source_dir: &Path, target_base: &Path, owners: &Provenance, files_to_copy: &mut Vec<ResolvedFile>)
    {
        for entry in crate::utils::read_dir_lenient(source_dir)
        {
            let path = entry.path();
            let target = target_base.join(entry.file_name());
            if path.is_dir() == true
            {
                Self::collect_local_skill_files(&path, &target, owners, files_to_copy);
            }
            else if path.is_file() == true
            {
                files_to_copy.push(ResolvedFile { source: path, target, provenance: owners.clone() });
            }
        }
    }
}
