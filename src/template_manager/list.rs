//! Template list command

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{
    Result, agent_defaults,
    agent_overlay::{EffectiveCatalogs, load_effective_catalogs, load_effective_catalogs_lenient},
    bom::{self, BillOfMaterials, TemplateConfig},
    file_tracker::FileTracker,
    template_engine
};

impl TemplateManager
{
    pub(super) fn installed_agent_names(&self, workspace: &std::path::Path) -> Result<Vec<String>>
    {
        // Detection only needs the agent catalog, so a missing templates.yml is tolerated.
        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), workspace)?;
        Ok(agent_defaults::detect_all_installed_agents_from_catalog(&catalogs.agents, workspace))
    }

    /// Returns installed skill names from existing FileTracker entries.
    fn tracked_skill_names(file_tracker: &FileTracker, workspace: &Path) -> BTreeSet<String>
    {
        file_tracker
            .get_entries_by_category("skill")
            .into_iter()
            .filter_map(|(path, _)| {
                let absolute = workspace.join(&path);
                if absolute.exists() == true
                {
                    Self::extract_skill_name_from_path(&path)
                }
                else
                {
                    None
                }
            })
            .collect()
    }

    /// Collects the deduplicated set of slopctl-managed workspace files
    ///
    /// Merges candidates from the Bill of Materials, the FileTracker, and the main
    /// AGENTS.md path. Every candidate is canonicalized before deduplication so the
    /// same file collected from different sources (BoM `./x`, tracker `x`, absolute
    /// AGENTS.md) collapses to a single entry rather than surviving as distinct
    /// spellings. Only files that exist on disk are included; the result is sorted.
    fn collect_managed_files(current_dir: &Path, templates: Option<&TemplateConfig>, file_tracker: &FileTracker, agents_md_path: &Path) -> Vec<PathBuf>
    {
        let mut managed_files: Vec<PathBuf> = Vec::new();

        if let Some(templates) = templates
        {
            let bom = BillOfMaterials::from_template_config(templates);
            for agent_name in bom.get_agent_names()
            {
                if let Some(files) = bom.get_agent_files(&agent_name)
                {
                    managed_files.extend(files.iter().filter(|f| f.exists()).cloned());
                }
            }
        }

        for (path, _) in file_tracker.get_entries()
        {
            if path.exists() == true
            {
                managed_files.push(path);
            }
        }

        if agents_md_path.exists() == true
        {
            managed_files.push(agents_md_path.to_path_buf());
        }

        let mut normalized: Vec<PathBuf> = managed_files.iter().map(|file| template_engine::normalize_path(&current_dir.join(file))).collect();
        normalized.sort();
        normalized.dedup();
        normalized
    }

    /// Show workspace status
    ///
    /// Displays the current state of slopctl in the project:
    /// - Global template status (downloaded, location)
    /// - AGENTS.md status (exists, customized)
    /// - Installed agents (detected by checking for their files)
    /// - Installed skills (from FileTracker ownership records)
    /// - All slopctl managed files in current directory (verbose only)
    ///
    /// # Arguments
    ///
    /// * `verbose` - When true, prints the full list of managed files
    ///
    /// # Errors
    ///
    /// Returns an error if the current directory cannot be determined or templates.yml cannot be loaded
    pub fn status(&self, verbose: bool) -> Result<()>
    {
        self.list_workspace(verbose)
    }

    /// Show workspace state (default mode)
    fn list_workspace(&self, verbose: bool) -> Result<()>
    {
        let current_dir = std::env::current_dir()?;
        let _ = self.try_migrate_tracker(&current_dir, false);

        println!("{}", "slopctl status".bold());
        println!();

        // Global templates status
        println!("{}", "Global Templates:".bold());
        if self.has_global_templates() == true
        {
            println!("  {} Installed at: {}", "✓".green(), self.config_dir.display().to_string().yellow());

            if let Ok(catalogs) = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), &current_dir)
            {
                let config = &catalogs.templates;
                println!("  {} Template version: {}", "→".blue(), config.version.to_string().green());

                if config.agents.is_empty() == false
                {
                    let mut agents: Vec<&String> = config.agents.keys().collect();
                    agents.sort();
                    println!("  {} Available agents: {}", "→".blue(), agents.iter().map(|s| catalogs.agent_label(s)).collect::<Vec<_>>().join(", ").green());
                }

                let mut languages: Vec<&String> = config.languages.keys().collect();
                languages.sort();
                if languages.is_empty() == false
                {
                    println!("  {} Available languages: {}", "→".blue(), languages.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ").green());
                }
            }
        }
        else
        {
            println!("  {} Not installed", "✗".red());
            println!("  {} Run 'slopctl templates --update' to download templates", "→".blue());
        }

        println!();

        // AGENTS.md status
        println!("{}", "Project Status:".bold());
        let agents_md_path = current_dir.join("AGENTS.md");
        if agents_md_path.exists() == true
        {
            let customized = template_engine::is_file_customized(&agents_md_path).unwrap_or(false);
            if customized == true
            {
                println!("  {} AGENTS.md: {} (customized)", "✓".green(), "exists".green());
            }
            else
            {
                println!("  {} AGENTS.md: {} (from template)", "✓".green(), "exists".yellow());
            }
        }
        else
        {
            println!("  {} AGENTS.md: {}", "○".yellow(), "not found".yellow());
        }

        let file_tracker = FileTracker::new(&current_dir)?;

        // Detect installed agents via AgentDefaults markers. Some agents install
        // only marker directories and skills, so BoM file checks are insufficient.
        let installed_agents = self.installed_agent_names(&current_dir)?;

        if installed_agents.is_empty() == false
        {
            println!("  {} Installed agents: {}", "✓".green(), installed_agents.join(", ").green());
        }
        else
        {
            println!("  {} No agents installed", "○".yellow());
        }

        // Installed languages (from FileTracker ownership metadata)
        let installed_languages = file_tracker.get_installed_languages();
        if installed_languages.is_empty() == false
        {
            println!("  {} Installed languages: {}", "✓".green(), installed_languages.join(", ").green());
        }
        else
        {
            println!("  {} No languages installed", "○".yellow());
        }

        let skill_names = Self::tracked_skill_names(&file_tracker, &current_dir);

        if skill_names.is_empty() == false
        {
            println!("  {} Installed skills: {}", "✓".green(), skill_names.len().to_string().green());
            for name in &skill_names
            {
                println!("    {} {}", "•".blue(), name.yellow());
            }
        }
        else
        {
            println!("  {} No skills installed", "○".yellow());
        }

        if verbose == true
        {
            let catalogs = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), &current_dir).ok();
            let managed_files = Self::collect_managed_files(&current_dir, catalogs.as_ref().map(|c| &c.templates), &file_tracker, &agents_md_path);

            println!();

            let canonical_dir = fs::canonicalize(&current_dir).unwrap_or_else(|_| current_dir.clone());

            if managed_files.is_empty() == false
            {
                println!("{}", "Managed Files:".bold());
                for file in &managed_files
                {
                    let display_path = file.strip_prefix(&canonical_dir).unwrap_or(file);
                    println!("  • {}", display_path.display().to_string().yellow());
                }
            }
            else
            {
                println!("{}", "Managed Files:".bold());
                println!("  {} No slopctl files found in current directory", "○".yellow());
                println!("  {} Run 'slopctl init --lang <lang> --agent <agent>' to set up", "→".blue());
            }
        }

        Ok(())
    }

    /// Show available templates catalog
    ///
    /// Shows the available template catalog:
    /// - Available agents with install status and skill counts
    /// - Available languages with includes, resolved skill names
    /// - Top-level skills from templates.yml
    /// - Ad-hoc installed skills from FileTracker
    ///
    /// # Errors
    ///
    /// Returns an error if global templates are not installed or templates.yml cannot be loaded
    pub fn list_global(&self) -> Result<()>
    {
        println!("{}", "slopctl templates --list".bold());
        println!();

        if self.has_global_templates() == false
        {
            println!("{} Global templates not installed", "✗".red());
            println!("{} Run 'slopctl templates --update' to download templates", "→".blue());
            return Ok(());
        }

        let catalogs = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), &std::env::current_dir()?)?;
        let config = &catalogs.templates;
        let layered = catalogs.systems.systems.len() > 1;

        if layered == true
        {
            print_template_systems(&catalogs);
        }

        println!("{}", "Available Agents:".bold());
        if config.agents.is_empty() == true
        {
            println!("  {} agents.md standard - no agent-specific files", "→".blue());
            println!("  {} Single AGENTS.md works with all agents", "→".blue());
        }
        else
        {
            let mut agents: Vec<&String> = config.agents.keys().collect();
            agents.sort();
            let installed_agents: BTreeSet<String> = self.installed_agent_names(&std::env::current_dir()?)?.into_iter().collect();

            for agent_name in agents
            {
                let is_installed = installed_agents.contains(agent_name.as_str());

                let skill_count = config.agents.get(agent_name).map_or(0, |c| c.skills.len());

                let skill_info = if skill_count > 0
                {
                    format!(", {} skill(s)", skill_count)
                }
                else
                {
                    String::new()
                };

                let label = catalogs.agent_label(agent_name);
                if is_installed == true
                {
                    println!("  {} {} (installed{})", "✓".green(), label.green(), skill_info);
                }
                else if skill_count > 0
                {
                    println!("  {} {} ({} skill(s))", "○".blue(), label, skill_count);
                }
                else
                {
                    println!("  {} {}", "○".blue(), label);
                }
            }
        }
        println!();

        println!("{}", "Available Languages:".bold());
        let mut languages: Vec<&String> = config.languages.keys().collect();
        languages.sort();

        for lang_name in languages
        {
            let lang_config = config.languages.get(lang_name.as_str());
            let includes_annotation = lang_config.map(|lc| &lc.includes).filter(|inc| inc.is_empty() == false).map(|inc| format!("includes: {}", inc.join(", ")));

            let resolved_skills = bom::resolve_language_skills(lang_name, config).unwrap_or_default();
            let skill_annotation = if resolved_skills.is_empty() == false
            {
                Some(format!("{} skill(s)", resolved_skills.len()))
            }
            else
            {
                None
            };

            let layer_annotation = catalogs
                .systems
                .contributors
                .get(&format!("languages.{}", lang_name))
                .filter(|ids| layered == true && ids.is_empty() == false)
                .map(|ids| format!("from: {}", ids.join(" + ")));
            let annotations: Vec<String> = [includes_annotation, skill_annotation, layer_annotation].into_iter().flatten().collect();

            if annotations.is_empty() == true
            {
                println!("  • {}", lang_name);
            }
            else
            {
                println!("  • {} ({})", lang_name, annotations.join(", ").dimmed());
            }

            for skill in &resolved_skills
            {
                println!("    {} {} {}", "•".blue(), skill.derive_name(), skill_source_label(skill, &catalogs).dimmed());
            }
        }

        // Collect template-defined skill names for deduplication against installed
        // skills that came from older templates or previous slopctl versions.
        let mut template_skill_names: BTreeSet<String> = BTreeSet::new();

        if config.skills.is_empty() == false
        {
            println!();
            println!("{}", "Available Skills:".bold());
            for skill in &config.skills
            {
                template_skill_names.insert(skill.derive_name().to_string());
                println!("  • {} {}", skill.derive_name(), skill_source_label(skill, &catalogs).dimmed());
            }
        }

        // Show installed skills not in the current template config.
        let current_dir = std::env::current_dir().ok();
        if let Some(ref cwd) = current_dir
        {
            let file_tracker = FileTracker::new(cwd)?;
            let skill_entries = file_tracker.get_entries_by_category("skill");

            let mut external_names: BTreeSet<String> = BTreeSet::new();
            for (path, _) in &skill_entries
            {
                if let Some(name) = Self::extract_skill_name_from_path(path) &&
                    template_skill_names.contains(&name) == false
                {
                    external_names.insert(name);
                }
            }

            if external_names.is_empty() == false
            {
                if template_skill_names.is_empty() == true
                {
                    println!();
                    println!("{}", "Installed Skills:".bold());
                }
                for name in &external_names
                {
                    println!("  • {} {}", name, "(installed)".dimmed());
                }
            }
        }

        if catalogs.systems.overrides.is_empty() == false
        {
            println!();
            println!("{}", "Overrides:".bold());
            for item in &catalogs.systems.overrides
            {
                println!("  {} {} from {} {}", "→".blue(), item.item, item.winner.green(), format!("(replaces {})", item.shadowed).dimmed());
            }
        }

        println!();
        println!("{} Use 'slopctl init --lang <lang> --agent <agent>' to install", "→".blue());

        Ok(())
    }
}

/// Prints the template systems (baseline and layers) that make up the effective catalog
fn print_template_systems(catalogs: &EffectiveCatalogs)
{
    println!("{}", "Template Systems:".bold());
    for system in &catalogs.systems.systems
    {
        let role = match system.scope
        {
            | Some(scope) => format!("{} layer", scope),
            | None => "baseline".to_string()
        };
        let source = system.manifest.as_ref().map(|manifest| {
            let commit = manifest.commit.as_deref().map(|commit| format!(" @ {}", &commit[..commit.len().min(12)])).unwrap_or_default();
            format!("{}{}", manifest.uri, commit)
        });
        println!("  • {} {} {}", system.id.green(), format!("[{}]", role).dimmed(), source.unwrap_or_default().dimmed());
    }
    println!();
}

/// Display label for a skill's source: its template system (when layers exist) or GitHub/local
fn skill_source_label(skill: &bom::SkillDefinition, catalogs: &EffectiveCatalogs) -> String
{
    if catalogs.systems.systems.len() > 1 &&
        let Some(origin) = catalogs.origin_of(std::path::Path::new(&skill.source))
    {
        return format!("[{}]", origin);
    }
    if crate::github::is_url(&skill.source) == true
    {
        "(GitHub)".to_string()
    }
    else
    {
        "(local)".to_string()
    }
}

#[cfg(test)] mod tests;
