//! Template list command

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{TemplateManager, scope::catalog_skill_names};
use crate::{
    Result, agent_defaults,
    agent_overlay::EffectiveCatalogs,
    bom,
    file_tracker::{FileStatus, FileTracker},
    template_engine::AGENTS_MD,
    ui::{Mark, Ui},
    utils::{plural, sorted_keys}
};

impl TemplateManager
{
    /// Agents whose marker directory exists in the workspace, whether slopctl installed them or not
    ///
    /// Markers are hints only; `status` shows the ones that are not installed (SPEC-46).
    fn detected_agent_names(&self) -> Result<Vec<String>>
    {
        // Detection only needs the agent catalog, so a missing templates.yml is tolerated.
        let catalogs = self.catalogs_lenient()?;
        Ok(agent_defaults::detect_agents_by_markers(&catalogs.agents, &self.workspace))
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

    /// Collects the slopctl-managed workspace files: every tracked file that exists, sorted
    ///
    /// Only the tracker counts; a catalog file the user or an agent app wrote is not managed
    /// (SPEC-46).
    fn collect_managed_files(current_dir: &Path, file_tracker: &FileTracker) -> Vec<PathBuf>
    {
        // Relative tracker keys resolve against the workspace; only files that exist are managed.
        let mut normalized: Vec<PathBuf> =
            file_tracker.get_entries().into_iter().map(|(file, _)| current_dir.join(file)).filter(|file| file.exists() == true).collect();
        normalized.sort();
        normalized.dedup();
        normalized
    }

    /// Show workspace status
    ///
    /// Displays the current state of slopctl in the project:
    /// - Global template status (downloaded, location)
    /// - AGENTS.md status (exists, customized)
    /// - Installed agents and languages (tracker owners), and agents detected by their marker directory that are not installed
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
        let current_dir = &self.workspace;
        let _ = self.try_migrate_tracker(false);

        self.ui.heading("slopctl status");
        self.ui.blank();

        // Global templates status
        self.ui.heading("Global Templates:");
        if self.has_global_templates() == true
        {
            self.ui.item(Mark::Ok, &format!("Installed at: {}", self.config_dir.display().to_string().yellow()));

            if let Ok(catalogs) = self.catalogs()
            {
                let config = &catalogs.templates;
                self.ui.item(Mark::Info, &format!("Template version: {}", config.version.to_string().green()));

                if config.agents.is_empty() == false
                {
                    let agents: Vec<String> = sorted_keys(&config.agents).into_iter().map(|name| catalogs.agent_label(name)).collect();
                    self.ui.item(Mark::Info, &format!("Available agents: {}", agents.join(", ").green()));
                }

                let languages = sorted_keys(&config.languages);
                if languages.is_empty() == false
                {
                    self.ui.item(Mark::Info, &format!("Available languages: {}", languages.join(", ").green()));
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
        // The workspace was searched upward from the current directory (SPEC-50).
        if self.require_workspace().is_ok() == true
        {
            self.ui.item(Mark::Ok, &format!("Workspace: {}", current_dir.display().to_string().yellow()));
        }
        else
        {
            self.ui.item(Mark::Skip, &format!("No slopctl workspace here or above; 'slopctl init' creates one in {}", current_dir.display().to_string().yellow()));
        }
        let agents_md_path = current_dir.join(AGENTS_MD);
        let file_tracker = FileTracker::open(current_dir, &self.ui, self.now)?;
        if agents_md_path.exists() == true
        {
            // Customized means changed since slopctl wrote it, as for every file (SPEC-15); a file
            // that cannot be read counts as customized.
            let note = match file_tracker.check_modification(&agents_md_path).unwrap_or(FileStatus::Modified)
            {
                | FileStatus::Unmodified | FileStatus::Deleted => "from template",
                | FileStatus::Modified | FileStatus::Merged => "customized",
                | FileStatus::NotTracked => "not installed by slopctl"
            };
            self.ui.item(Mark::Ok, &format!("AGENTS.md: {} ({})", "exists".green(), note));
        }
        else
        {
            self.ui.item(Mark::Skip, &format!("AGENTS.md: {}", "not found".yellow()));
        }

        // Installed means owning a tracker entry; a marker directory is only a hint (SPEC-46).
        let installed_agents = file_tracker.get_installed_agents();
        if installed_agents.is_empty() == false
        {
            self.ui.item(Mark::Ok, &format!("Installed agents: {}", installed_agents.join(", ").green()));
        }
        else
        {
            self.ui.item(Mark::Skip, "No agents installed");
        }
        let detected: Vec<String> = self.detected_agent_names()?.into_iter().filter(|name| installed_agents.contains(name) == false).collect();
        if detected.is_empty() == false
        {
            self.ui.item(Mark::Info, &format!("Detected, not installed: {} (use 'slopctl init --agent <agent>' to install)", detected.join(", ").yellow()));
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
            let managed_files = Self::collect_managed_files(current_dir, &file_tracker);

            self.ui.blank();

            if managed_files.is_empty() == false
            {
                self.ui.heading("Managed Files:");
                for file in &managed_files
                {
                    let display_path = file.strip_prefix(current_dir).unwrap_or(file);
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

        let catalogs = self.catalogs()?;
        let config = &catalogs.templates;
        let layered = catalogs.systems.systems.len() > 1;
        let file_tracker = FileTracker::open(&self.workspace, &self.ui, self.now)?;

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
            let agents = sorted_keys(&config.agents);
            let installed_agents = file_tracker.get_installed_agents();

            for agent_name in agents
            {
                let is_installed = installed_agents.iter().any(|installed| installed == agent_name);

                let skill_count = config.agents.get(agent_name).map_or(0, |c| c.skills.len());

                let skill_info = if skill_count > 0
                {
                    format!(", {} skill{}", skill_count, plural(skill_count, "", "s"))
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
                    self.ui.line(&format!("  {} {} ({} skill{})", "○".blue(), label, skill_count, plural(skill_count, "", "s")));
                }
                else
                {
                    self.ui.line(&format!("  {} {}", "○".blue(), label));
                }
            }
        }
        self.ui.blank();

        // Skills are listed under the list that defines them and marked when copies exist (SPEC-09).
        let installed_skills: BTreeSet<String> =
            file_tracker.get_entries_by_category("skill").iter().filter_map(|(path, _)| Self::extract_skill_name_from_path(path)).collect();
        let installed_mark = |name: &str| {
            if installed_skills.contains(name) == true
            {
                " (installed)"
            }
            else
            {
                ""
            }
        };

        self.ui.heading("Available Languages:");
        for lang_name in sorted_keys(&config.languages)
        {
            let lang_config = config.languages.get(lang_name);
            let includes_annotation = lang_config.map(|lc| &lc.includes).filter(|inc| inc.is_empty() == false).map(|inc| format!("includes: {}", inc.join(", ")));

            let resolved_skills = bom::resolve_language_skills(lang_name, config).unwrap_or_default();
            let skill_annotation = if resolved_skills.is_empty() == false
            {
                Some(format!("{} skill{}", resolved_skills.len(), plural(resolved_skills.len(), "", "s")))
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
                let label = format!("{}{}", skill_source_label(skill, &catalogs), installed_mark(skill.derive_name()));
                self.ui.line(&format!("    {} {} {}", "•".blue(), skill.derive_name(), label.dimmed()));
            }
        }

        if config.skills.is_empty() == false
        {
            self.ui.blank();
            self.ui.heading("Available Skills:");
            for skill in &config.skills
            {
                let label = format!("{}{}", skill_source_label(skill, &catalogs), installed_mark(skill.derive_name()));
                self.ui.line(&format!("  • {} {}", skill.derive_name(), label.dimmed()));
            }
        }

        // Installed skills no list of the catalog defines any more, e.g. from older templates.
        let catalog_names = catalog_skill_names(config);
        let orphans: Vec<&String> = installed_skills.iter().filter(|name| catalog_names.contains(*name) == false).collect();
        if orphans.is_empty() == false
        {
            self.ui.blank();
            self.ui.heading("Installed Skills Not in the Catalog:");
            for name in orphans
            {
                self.ui.line(&format!("  • {} {}", name, "(installed)".dimmed()));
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
    // URL skills are loaded as their cached copies; the manifests remember which names came from a URL.
    let from_url = catalogs
        .systems
        .systems
        .iter()
        .filter_map(|system| system.manifest.as_ref())
        .any(|manifest| manifest.url_skills.values().flatten().any(|name| name == skill.derive_name()));
    match catalogs.origin_of(std::path::Path::new(&skill.source)).filter(|_| layered == true)
    {
        | Some(origin) => format!("[{}]", origin),
        | None if from_url == true => "(GitHub)".to_string(),
        | None => "(local)".to_string()
    }
}

#[cfg(test)] mod tests;
