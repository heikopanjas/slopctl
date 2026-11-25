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
    template_engine,
    ui::{Mark, Ui}
};

impl TemplateManager
{
    pub(super) fn installed_agent_names(&self, workspace: &std::path::Path) -> Result<Vec<String>>
    {
        // Detection only needs the agent catalog, so a missing templates.yml is tolerated.
        let catalogs = load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), workspace)?;
        self.ui.warnings(&catalogs.warnings);
        Ok(agent_defaults::detect_all_installed_agents_from_catalog(&catalogs.agents, workspace))
    }

    /// Returns installed skill names from existing FileTracker entries.
    fn tracked_skill_names(file_tracker: &FileTracker, workspace: &Path) -> BTreeSet<String>
    {
        file_tracker
            .get_entries_by_category("skill")
            .into_iter()
            .map(|(path, _)| path)
            .filter(|path| workspace.join(path).exists() == true)
            .filter_map(|path| Self::extract_skill_name_from_path(&path))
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
        if let Some(bom) = templates.map(BillOfMaterials::from_template_config)
        {
            for agent_name in bom.get_agent_names()
            {
                managed_files.extend(bom.get_agent_files(&agent_name).into_iter().flatten().cloned());
            }
        }
        managed_files.extend(file_tracker.get_entries().into_iter().map(|(path, _)| path));
        managed_files.push(agents_md_path.to_path_buf());

        // Relative tracker keys resolve against the workspace; only files that exist are managed.
        let mut normalized: Vec<PathBuf> =
            managed_files.iter().map(|file| current_dir.join(file)).filter(|file| file.exists() == true).map(|file| template_engine::normalize_path(&file)).collect();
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
        let current_dir = &self.workspace;
        let _ = self.try_migrate_tracker(current_dir, false);

        self.ui.heading("slopctl status");
        self.ui.blank();

        // Global templates status
        self.ui.heading("Global Templates:");
        if self.has_global_templates() == true
        {
            self.ui.item(Mark::Ok, &format!("Installed at: {}", self.config_dir.display().to_string().yellow()));

            if let Ok(catalogs) = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), current_dir)
            {
                let config = &catalogs.templates;
                self.ui.item(Mark::Info, &format!("Template version: {}", config.version.to_string().green()));

                if config.agents.is_empty() == false
                {
                    let mut agents: Vec<&String> = config.agents.keys().collect();
                    agents.sort();
                    self.ui.item(Mark::Info, &format!("Available agents: {}", agents.iter().map(|s| catalogs.agent_label(s)).collect::<Vec<_>>().join(", ").green()));
                }

                let mut languages: Vec<&String> = config.languages.keys().collect();
                languages.sort();
                if languages.is_empty() == false
                {
                    self.ui.item(Mark::Info, &format!("Available languages: {}", languages.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ").green()));
                }
            }
        }
        else
        {
            self.ui.item(Mark::Fail, "Not installed");
            self.ui.item(Mark::Info, "Run 'slopctl templates --update' to download templates");
        }

        self.ui.blank();

        // AGENTS.md status
        self.ui.heading("Project Status:");
        let agents_md_path = current_dir.join("AGENTS.md");
        if agents_md_path.exists() == true
        {
            let customized = template_engine::is_file_customized(&agents_md_path).unwrap_or(false);
            if customized == true
            {
                self.ui.item(Mark::Ok, &format!("AGENTS.md: {} (customized)", "exists".green()));
            }
            else
            {
                self.ui.item(Mark::Ok, &format!("AGENTS.md: {} (from template)", "exists".yellow()));
            }
        }
        else
        {
            self.ui.item(Mark::Skip, &format!("AGENTS.md: {}", "not found".yellow()));
        }

        let file_tracker = FileTracker::open(current_dir, &self.ui, self.now)?;

        // Detect installed agents via AgentDefaults markers. Some agents install
        // only marker directories and skills, so BoM file checks are insufficient.
        let installed_agents = self.installed_agent_names(current_dir)?;

        if installed_agents.is_empty() == false
        {
            self.ui.item(Mark::Ok, &format!("Installed agents: {}", installed_agents.join(", ").green()));
        }
        else
        {
            self.ui.item(Mark::Skip, "No agents installed");
        }

        // Installed languages (from FileTracker ownership metadata)
        let installed_languages = file_tracker.get_installed_languages();
        if installed_languages.is_empty() == false
        {
            self.ui.item(Mark::Ok, &format!("Installed languages: {}", installed_languages.join(", ").green()));
        }
        else
        {
            self.ui.item(Mark::Skip, "No languages installed");
        }

        let skill_names = Self::tracked_skill_names(&file_tracker, current_dir);

        if skill_names.is_empty() == false
        {
            self.ui.item(Mark::Ok, &format!("Installed skills: {}", skill_names.len().to_string().green()));
            for name in &skill_names
            {
                self.ui.line(&format!("    {} {}", "•".blue(), name.yellow()));
            }
        }
        else
        {
            self.ui.item(Mark::Skip, "No skills installed");
        }

        if verbose == true
        {
            let catalogs = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), current_dir).ok();
            let managed_files = Self::collect_managed_files(current_dir, catalogs.as_ref().map(|c| &c.templates), &file_tracker, &agents_md_path);

            self.ui.blank();

            let canonical_dir = fs::canonicalize(current_dir).unwrap_or(current_dir.clone());

            if managed_files.is_empty() == false
            {
                self.ui.heading("Managed Files:");
                for file in &managed_files
                {
                    let display_path = file.strip_prefix(&canonical_dir).unwrap_or(file);
                    self.ui.line(&format!("  • {}", display_path.display().to_string().yellow()));
                }
            }
            else
            {
                self.ui.heading("Managed Files:");
                self.ui.item(Mark::Skip, "No slopctl files found in current directory");
                self.ui.item(Mark::Info, "Run 'slopctl init --lang <lang> --agent <agent>' to set up");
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
        self.ui.heading("slopctl templates --list");
        self.ui.blank();

        if self.has_global_templates() == false
        {
            self.ui.fail("Global templates not installed");
            self.ui.info("Run 'slopctl templates --update' to download templates");
            return Ok(());
        }

        let catalogs = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), &self.workspace)?;
        let config = &catalogs.templates;
        let layered = catalogs.systems.systems.len() > 1;

        if layered == true
        {
            print_template_systems(&self.ui, &catalogs);
        }

        self.ui.heading("Available Agents:");
        if config.agents.is_empty() == true
        {
            self.ui.item(Mark::Info, "agents.md standard - no agent-specific files");
            self.ui.item(Mark::Info, "Single AGENTS.md works with all agents");
        }
        else
        {
            let mut agents: Vec<&String> = config.agents.keys().collect();
            agents.sort();
            let installed_agents: BTreeSet<String> = agent_defaults::detect_all_installed_agents_from_catalog(&catalogs.agents, &self.workspace).into_iter().collect();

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
                    self.ui.item(Mark::Ok, &format!("{} (installed{})", label.green(), skill_info));
                }
                else if skill_count > 0
                {
                    self.ui.line(&format!("  {} {} ({} skill(s))", "○".blue(), label, skill_count));
                }
                else
                {
                    self.ui.line(&format!("  {} {}", "○".blue(), label));
                }
            }
        }
        self.ui.blank();

        self.ui.heading("Available Languages:");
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
                self.ui.line(&format!("  • {}", lang_name));
            }
            else
            {
                self.ui.line(&format!("  • {} ({})", lang_name, annotations.join(", ").dimmed()));
            }

            for skill in &resolved_skills
            {
                self.ui.line(&format!("    {} {} {}", "•".blue(), skill.derive_name(), skill_source_label(skill, &catalogs).dimmed()));
            }
        }

        // Collect template-defined skill names for deduplication against installed
        // skills that came from older templates or previous slopctl versions.
        let mut template_skill_names: BTreeSet<String> = BTreeSet::new();

        if config.skills.is_empty() == false
        {
            self.ui.blank();
            self.ui.heading("Available Skills:");
            for skill in &config.skills
            {
                template_skill_names.insert(skill.derive_name().to_string());
                self.ui.line(&format!("  • {} {}", skill.derive_name(), skill_source_label(skill, &catalogs).dimmed()));
            }
        }

        // Show installed skills not in the current template config.
        {
            let file_tracker = FileTracker::open(&self.workspace, &self.ui, self.now)?;
            let skill_entries = file_tracker.get_entries_by_category("skill");

            let external_names: BTreeSet<String> = skill_entries
                .iter()
                .filter_map(|(path, _)| Self::extract_skill_name_from_path(path))
                .filter(|name| template_skill_names.contains(name) == false)
                .collect();

            if external_names.is_empty() == false
            {
                if template_skill_names.is_empty() == true
                {
                    self.ui.blank();
                    self.ui.heading("Installed Skills:");
                }
                for name in &external_names
                {
                    self.ui.line(&format!("  • {} {}", name, "(installed)".dimmed()));
                }
            }
        }

        if catalogs.systems.overrides.is_empty() == false
        {
            self.ui.blank();
            self.ui.heading("Overrides:");
            for item in &catalogs.systems.overrides
            {
                self.ui.item(Mark::Info, &format!("{} from {} {}", item.item, item.winner.green(), format!("(replaces {})", item.shadowed).dimmed()));
            }
        }

        self.ui.blank();
        self.ui.info("Use 'slopctl init --lang <lang> --agent <agent>' to install");

        Ok(())
    }
}

/// Prints the template systems (baseline and layers) that make up the effective catalog
fn print_template_systems(ui: &Ui, catalogs: &EffectiveCatalogs)
{
    ui.heading("Template Systems:");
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
        ui.line(&format!("  • {} {} {}", system.id.green(), format!("[{}]", role).dimmed(), source.unwrap_or_default().dimmed()));
    }
    ui.blank();
}

/// Display label for a skill's source: its template system (when layers exist) or GitHub/local
fn skill_source_label(skill: &bom::SkillDefinition, catalogs: &EffectiveCatalogs) -> String
{
    let layered = catalogs.systems.systems.len() > 1;
    match catalogs.origin_of(std::path::Path::new(&skill.source)).filter(|_| layered == true)
    {
        | Some(origin) => format!("[{}]", origin),
        | None if crate::github::is_url(&skill.source) == true => "(GitHub)".to_string(),
        | None => "(local)".to_string()
    }
}

#[cfg(test)] mod tests;
