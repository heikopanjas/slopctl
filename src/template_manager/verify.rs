//! Template verification command

use std::{
    fs,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::{CatalogSource, TemplateManager};
use crate::{
    Result,
    agent_overlay::{EffectiveCatalogs, configured_layers, load_effective_catalogs},
    bom::{self, TemplateConfig},
    config::LayerSpec,
    git,
    github::{GitHub, is_github_url, is_url, parse_github_url},
    template_engine::load_template_config,
    template_layer::{self, SourceManifest}
};

impl TemplateManager
{
    /// Verify local templates for YAML validity, file integrity, and source freshness
    ///
    /// Runs four sequential checks and prints results:
    /// - **C – YAML structure**: parses `templates.yml`, validates version and required fields
    /// - **A – Local file integrity**: every source file/directory declared in `templates.yml` must exist in the local template cache
    /// - **L – Template layers**: per configured layer, cache state, structure, file integrity and freshness, plus the override report
    /// - **D – Agent catalogs**: every agent must be in both `templates.yml` and `agent-defaults.yml`; overlay agents are listed and their sources and targets checked
    /// - **B – Source freshness**: downloads (or reads) `templates.yml` from the configured source and compares its content with the local copy
    ///
    /// Returns `Ok(())` when all checks pass, or `Err` (non-zero exit) if any issue is found.
    ///
    /// # Arguments
    ///
    /// * `source` - URL or local path used as the template source for the freshness check
    ///
    /// # Errors
    ///
    /// Returns an error summarising the number of issues found, or an I/O error if a
    /// critical operation fails before verification can complete.
    pub fn verify(&self, source: &str) -> Result<()>
    {
        self.verify_from(&CatalogSource::uri(source))
    }

    /// [`Self::verify`] against a source with optional git `ref` and subdirectory `path`
    ///
    /// # Errors
    ///
    /// Returns an error summarising the number of issues found
    pub fn verify_from(&self, source: &CatalogSource) -> Result<()>
    {
        let mut issues: Vec<String> = Vec::new();

        if self.has_global_templates() == false
        {
            eprintln!("{} Global templates not installed", "✗".red());
            eprintln!("{} Run: slopctl templates --update", "→".blue());
            return Err(anyhow::anyhow!("Verification found 1 issue(s)"));
        }

        // Section C: YAML structure
        let config = self.verify_yaml_structure(&mut issues);

        // Section A: Local file integrity (only possible when YAML parsed successfully)
        if let Some(ref cfg) = config
        {
            self.verify_local_integrity(cfg, &self.config_dir, &mut issues);
        }

        // Section L: Template layers, each checked against its own cache
        self.verify_layers(config.as_ref().map(|c| c.version), &mut issues);

        // Section D: Agent catalogs, including user overlays
        self.verify_agent_catalogs(config.as_ref(), &mut issues);

        // Section B: Source freshness
        self.verify_source_freshness(source, &mut issues);

        println!();
        if issues.is_empty() == true
        {
            println!("{} All checks passed", "✓".green());
            Ok(())
        }
        else
        {
            Err(anyhow::anyhow!("Verification found {} issue(s)", issues.len()))
        }
    }

    /// Section C: parse `templates.yml` and validate its structure
    ///
    /// Returns `Some(config)` on success so later sections can reuse the parsed config,
    /// or `None` when parsing fails (further checks are skipped).
    fn verify_yaml_structure(&self, issues: &mut Vec<String>) -> Option<TemplateConfig>
    {
        println!("{} YAML structure", "→".blue());

        let config = match load_template_config(&self.config_dir)
        {
            | Ok(c) => c,
            | Err(e) =>
            {
                println!("  {} templates.yml: {}", "✗".red(), e);
                issues.push(format!("templates.yml parse error: {}", e));
                return None;
            }
        };

        // Version range
        if (2..=5).contains(&config.version) == true
        {
            println!("  {} version: {}", "✓".green(), config.version);
        }
        else
        {
            let msg = format!("unsupported version: {}", config.version);
            println!("  {} {}", "✗".red(), msg);
            issues.push(msg);
        }

        // Main source present
        match &config.main
        {
            | Some(main) if main.source.is_empty() == false =>
            {
                println!("  {} main source present", "✓".green());
            }
            | _ =>
            {
                let msg = "main.source is missing or empty".to_string();
                println!("  {} {}", "✗".red(), msg);
                issues.push(msg);
            }
        }

        // No duplicate targets: collect all (source, target) pairs and check
        let duplicate_issues = collect_duplicate_target_issues(&config, &self.config_dir);
        if duplicate_issues.is_empty() == true
        {
            println!("  {} no duplicate targets", "✓".green());
        }
        else
        {
            for msg in &duplicate_issues
            {
                println!("  {} {}", "✗".red(), msg);
                issues.push(msg.clone());
            }
        }

        report_skill_conflicts(&config, issues);

        Some(config)
    }

    /// Section A: verify that every non-URL source file/dir exists in the local template cache
    fn verify_local_integrity(&self, config: &TemplateConfig, dir: &Path, issues: &mut Vec<String>)
    {
        println!("{} Local file integrity", "→".blue());

        let mut checked = 0u32;
        let mut local_issues: Vec<String> = Vec::new();

        // main source
        if let Some(main) = &config.main
        {
            check_source_file(dir, &main.source, &mut checked, &mut local_issues);
        }

        // agent instructions and prompts
        let mut agent_names: Vec<&str> = config.agents.keys().map(String::as_str).collect();
        agent_names.sort();
        for agent in agent_names
        {
            let agent_cfg = &config.agents[agent];
            for mapping in &agent_cfg.instructions
            {
                check_source_file(dir, &mapping.source, &mut checked, &mut local_issues);
            }
            for mapping in &agent_cfg.prompts
            {
                check_source_file(dir, &mapping.source, &mut checked, &mut local_issues);
            }
            for skill in &agent_cfg.skills
            {
                check_source_skill(dir, &skill.source, &mut checked, &mut local_issues);
            }
        }

        // language files and skills
        let mut lang_names: Vec<&str> = config.languages.keys().map(String::as_str).collect();
        lang_names.sort();
        for lang in lang_names
        {
            let lang_cfg = &config.languages[lang];
            for mapping in &lang_cfg.files
            {
                check_source_file(dir, &mapping.source, &mut checked, &mut local_issues);
            }
            for skill in &lang_cfg.skills
            {
                check_source_skill(dir, &skill.source, &mut checked, &mut local_issues);
            }
        }

        // shared group files and skills
        let mut shared_names: Vec<&str> = config.shared.keys().map(String::as_str).collect();
        shared_names.sort();
        for group in shared_names
        {
            let shared_cfg = &config.shared[group];
            for mapping in &shared_cfg.files
            {
                check_source_file(dir, &mapping.source, &mut checked, &mut local_issues);
            }
            for skill in &shared_cfg.skills
            {
                check_source_skill(dir, &skill.source, &mut checked, &mut local_issues);
            }
        }

        // integration files
        let mut int_names: Vec<&str> = config.integration.keys().map(String::as_str).collect();
        int_names.sort();
        for int_key in int_names
        {
            for mapping in &config.integration[int_key].files
            {
                check_source_file(dir, &mapping.source, &mut checked, &mut local_issues);
            }
        }

        // top-level skills
        for skill in &config.skills
        {
            check_source_skill(dir, &skill.source, &mut checked, &mut local_issues);
        }

        // preamble, principles, and mission fragments
        for mapping in config.preamble.iter().chain(config.principles.iter()).chain(config.mission.iter())
        {
            check_source_file(dir, &mapping.source, &mut checked, &mut local_issues);
        }

        if local_issues.is_empty() == true
        {
            println!("  {} {} file(s) present", "✓".green(), checked);
        }
        else
        {
            for msg in &local_issues
            {
                println!("  {} {}", "✗".red(), msg);
            }
            println!("  {} {} of {} file(s) OK", "!".yellow(), checked - local_issues.len() as u32, checked);
        }

        issues.extend(local_issues);
    }

    /// Section D: cross-check `templates.yml` against `agent-defaults.yml` and validate overlay agents
    fn verify_agent_catalogs(&self, shipped: Option<&TemplateConfig>, issues: &mut Vec<String>)
    {
        println!("{} Agent catalogs", "→".blue());

        let catalogs = std::env::current_dir()
            .map_err(anyhow::Error::from)
            .and_then(|workspace| load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), &workspace));
        let catalogs = match catalogs
        {
            | Ok(c) => c,
            | Err(e) =>
            {
                let msg = format!("agent catalogs: {}", e);
                println!("  {} {}", "✗".red(), msg);
                issues.push(msg);
                return;
            }
        };

        let shipped_duplicates = shipped.map(|config| collect_duplicate_target_issues(config, &self.config_dir)).unwrap_or_default();
        let catalog_issues = agent_catalog_issues(&catalogs, &self.config_dir, &shipped_duplicates);

        for overlay in &catalogs.overlays
        {
            println!("  {} overlay agent {} ({}): {}", "→".blue(), overlay.name.green(), overlay.scope, overlay.dir.display());
        }
        if catalog_issues.is_empty() == true
        {
            println!("  {} agent catalogs consistent", "✓".green());
        }
        else
        {
            for msg in &catalog_issues
            {
                println!("  {} {}", "✗".red(), msg);
            }
        }
        issues.extend(catalog_issues);
    }

    /// Section B: compare local `templates.yml` content with the remote/configured source
    fn verify_source_freshness(&self, source: &CatalogSource, issues: &mut Vec<String>)
    {
        println!("{} Source freshness", "→".blue());
        check_freshness(&self.github, source, &self.config_dir, issues);
    }

    /// Section L: verify every configured template layer and the merged result
    fn verify_layers(&self, baseline_version: Option<u32>, issues: &mut Vec<String>)
    {
        let layers = match std::env::current_dir().map_err(anyhow::Error::from).and_then(|workspace| configured_layers(self.global_dir.as_deref(), &workspace))
        {
            | Ok(layers) => layers,
            | Err(e) =>
            {
                let msg = format!("template layer configuration: {}", e);
                println!("{} Template layers\n  {} {}", "→".blue(), "✗".red(), msg);
                issues.push(msg);
                return;
            }
        };

        for (spec, scope) in &layers
        {
            println!("{} Template layer '{}' ({}, {})", "→".blue(), spec.id.green(), scope, spec.uri);
            let dir = template_layer::layer_cache_dir(&self.config_dir, &spec.id);
            let unusable = match SourceManifest::read(&dir)
            {
                | Ok(Some(manifest)) if manifest.matches(spec) == true =>
                {
                    self.verify_layer_cache(spec, &dir, &manifest, baseline_version, issues);
                    None
                }
                | Ok(Some(_)) => Some(format!("layer '{}' configuration changed since it was fetched - run: slopctl templates --update", spec.id)),
                | Ok(None) => Some(format!("layer '{}' has not been fetched - run: slopctl templates --update", spec.id)),
                | Err(e) => Some(format!("layer '{}': {}", spec.id, e))
            };
            if let Some(msg) = unusable
            {
                println!("  {} {}", "✗".red(), msg);
                issues.push(msg);
            }
        }

        if layers.is_empty() == false &&
            let Ok(catalogs) = std::env::current_dir()
                .map_err(anyhow::Error::from)
                .and_then(|workspace| load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), &workspace))
        {
            println!("{} Template layer overrides", "→".blue());
            if catalogs.systems.overrides.is_empty() == true
            {
                println!("  {} no baseline items overridden", "✓".green());
            }
            for item in &catalogs.systems.overrides
            {
                println!("  {} {} from '{}' replaces '{}'", "→".blue(), item.item, item.winner, item.shadowed);
            }
        }
    }

    /// Checks a fetched layer cache: catalog structure, file integrity and freshness
    fn verify_layer_cache(&self, spec: &LayerSpec, dir: &Path, manifest: &SourceManifest, baseline_version: Option<u32>, issues: &mut Vec<String>)
    {
        let config = match load_template_config(dir)
        {
            | Ok(config) => config,
            | Err(e) =>
            {
                let msg = format!("layer '{}' templates.yml: {}", spec.id, e);
                println!("  {} {}", "✗".red(), msg);
                issues.push(msg);
                return;
            }
        };

        let mut structure: Vec<String> = Vec::new();
        if config.id.as_deref() != Some(spec.id.as_str())
        {
            structure.push(format!("layer '{}' templates.yml must declare 'id: {}'", spec.id, spec.id));
        }
        if let Some(version) = baseline_version &&
            version != config.version
        {
            structure.push(format!("layer '{}' uses templates.yml version {}, the baseline uses {}", spec.id, config.version, version));
        }
        structure.extend(collect_duplicate_target_issues(&config, dir));
        structure.extend(
            url_skill_sources(&config)
                .into_iter()
                .filter(|source| manifest.url_skills.contains_key(*source) == false)
                .map(|source| format!("layer '{}' skill '{}' is not cached - run: slopctl templates --update", spec.id, source))
        );
        if structure.is_empty() == true
        {
            println!("  {} id, version and targets valid", "✓".green());
        }
        for msg in &structure
        {
            println!("  {} {}", "✗".red(), msg);
        }
        issues.extend(structure);

        report_skill_conflicts(&config, issues);
        self.verify_local_integrity(&config, dir, issues);
        check_freshness(&self.github, &CatalogSource::layer(spec), dir, issues);
    }
}

/// Compares a cached catalog with its source and records a stale cache as an issue
///
/// Git sources compare the cached commit with the remote ref (`git ls-remote`); other sources
/// compare `templates.yml` byte for byte. An unreachable source is only a warning (the network
/// may be unavailable).
fn check_freshness(github: &GitHub, source: &CatalogSource, dir: &Path, issues: &mut Vec<String>)
{
    let fresh = if git::is_git_url(source.uri) == true
    {
        let cached = SourceManifest::read(dir).ok().flatten().and_then(|manifest| manifest.commit);
        git::remote_commit(source.uri, source.git_ref).map(|remote| cached.as_deref() == Some(remote.as_str()))
    }
    else
    {
        let remote_root = match source.path
        {
            | Some(path) if is_url(source.uri) == false => Path::new(source.uri).join(path).to_string_lossy().into_owned(),
            | _ => source.uri.to_string()
        };
        match fs::read_to_string(dir.join("templates.yml"))
        {
            | Ok(local) => fetch_remote_templates_yml(github, &remote_root).map(|remote| remote == local),
            | Err(e) =>
            {
                let msg = format!("cannot read local templates.yml: {}", e);
                println!("  {} {}", "✗".red(), msg);
                issues.push(msg);
                return;
            }
        }
    };

    match fresh
    {
        | Ok(true) => println!("  {} local templates match source", "✓".green()),
        | Ok(false) =>
        {
            let msg = format!("local templates differ from source {}", source.uri);
            println!("  {} {} — run: slopctl templates --update", "!".yellow(), msg);
            issues.push(msg);
        }
        | Err(e) => println!("  {} could not fetch source: {}", "!".yellow(), e)
    }
}

/// URL-based skill sources of a catalog, deduplicated
fn url_skill_sources(config: &TemplateConfig) -> std::collections::BTreeSet<&str>
{
    config
        .skills
        .iter()
        .chain(config.agents.values().flat_map(|agent| &agent.skills))
        .chain(config.languages.values().flat_map(|lang| &lang.skills))
        .chain(config.shared.values().flat_map(|group| &group.skills))
        .map(|skill| skill.source.as_str())
        .filter(|source| is_url(source) == true)
        .collect()
}

/// Reports skill names with several sources: conflicts in shared lists are issues, agent variants warnings
fn report_skill_conflicts(config: &TemplateConfig, issues: &mut Vec<String>)
{
    let conflicts = bom::skill_source_conflicts(config);
    if conflicts.is_empty() == true
    {
        println!("  {} no conflicting skill sources", "✓".green());
    }
    for conflict in &conflicts
    {
        let definitions: Vec<String> = conflict.definitions.iter().map(|(location, source)| format!("'{}' ({})", source, location)).collect();
        if conflict.agent_variants == true
        {
            println!("  {} skill '{}' has agent-specific variants: {}", "!".yellow(), conflict.name, definitions.join(", "));
        }
        else
        {
            let msg = format!("skill '{}' has different sources: {}", conflict.name, definitions.join(", "));
            println!("  {} {}", "✗".red(), msg);
            issues.push(msg);
        }
    }
}

/// Collect duplicate-target violations across all single-install scenarios
///
/// Returns one error string per duplicate found.
/// Collects cross-check, overlay source and overlay target-collision issues for the effective catalogs
///
/// Duplicate targets already present in the shipped `templates.yml` are excluded so they are reported once.
fn agent_catalog_issues(catalogs: &EffectiveCatalogs, config_dir: &Path, shipped_duplicates: &[String]) -> Vec<String>
{
    let mut issues = catalogs.catalog_mismatches();

    let mut checked = 0u32;
    for overlay in &catalogs.overlays
    {
        if let Some(agent_cfg) = catalogs.templates.agents.get(&overlay.name)
        {
            for mapping in agent_cfg.instructions.iter().chain(&agent_cfg.prompts)
            {
                check_source_file(config_dir, &mapping.source, &mut checked, &mut issues);
            }
            for skill in &agent_cfg.skills
            {
                check_source_skill(config_dir, &skill.source, &mut checked, &mut issues);
            }
        }
    }

    if catalogs.overlays.is_empty() == false
    {
        issues.extend(collect_duplicate_target_issues(&catalogs.templates, config_dir).into_iter().filter(|msg| shipped_duplicates.contains(msg) == false));
    }
    issues
}

fn collect_duplicate_target_issues(config: &TemplateConfig, config_dir: &Path) -> Vec<String>
{
    let mut violations = collect_global_duplicate_target_issues(config, config_dir);
    violations.extend(collect_language_duplicate_target_issues(config));
    violations
}

/// Collect duplicate-target violations for non-language sections
///
/// Language and shared files are checked separately per resolved language because
/// only one language is installed by `init` at a time. Cross-language target
/// overlap is valid catalog data.
fn collect_global_duplicate_target_issues(config: &TemplateConfig, config_dir: &Path) -> Vec<String>
{
    use std::collections::HashMap;

    let mut seen: HashMap<String, String> = HashMap::new();
    let mut violations: Vec<String> = Vec::new();

    // $instructions is a cumulative merge target: multiple sources are
    // expected and intentional, so it is exempt from duplicate detection.
    let mut record = |source: &str, target: &str| {
        if target.starts_with("$instructions") == true
        {
            return;
        }
        let resolved = resolve_target(target, config_dir);
        let key = resolved.to_string_lossy().to_string();
        if let Some(prev_source) = seen.insert(key.clone(), source.to_string())
        {
            violations.push(format!("duplicate target '{}': '{}' and '{}'", key, prev_source, source));
        }
    };

    if let Some(main) = &config.main
    {
        record(&main.source, &main.target);
    }

    for agent_cfg in config.agents.values()
    {
        for m in agent_cfg.instructions.iter().chain(agent_cfg.prompts.iter())
        {
            record(&m.source, &m.target);
        }
    }

    for int_cfg in config.integration.values()
    {
        for m in &int_cfg.files
        {
            record(&m.source, &m.target);
        }
    }

    violations
}

/// Collect duplicate-target violations within each resolved language
///
/// `bom::resolve_language_files` expands shared includes and already contains
/// the single-language duplicate-target validation used during install.
fn collect_language_duplicate_target_issues(config: &TemplateConfig) -> Vec<String>
{
    let mut violations: Vec<String> = Vec::new();
    let mut lang_names: Vec<&str> = config.languages.keys().map(String::as_str).collect();
    lang_names.sort();

    for lang in lang_names
    {
        if let Err(e) = bom::resolve_language_files(lang, config)
        {
            violations.push(format!("language {}: {}", lang, e));
        }
    }

    violations
}

/// Resolve a target string to a display path, replacing `$workspace` with `<workspace>`
/// and stripping `$instructions` markers, for use in duplicate-target reporting only.
fn resolve_target(target: &str, _config_dir: &Path) -> PathBuf
{
    let normalized = target
        .replace("$workspace/", "")
        .replace("$workspace\\", "")
        .replace("$instructions", "<instructions>")
        .replace("$userprofile/", "")
        .replace("$userprofile\\", "");
    PathBuf::from(normalized)
}

/// Check that a source file path (relative to `config_dir`) exists on disk
///
/// Skips `$instructions` and `$userprofile` targets, and URL-based sources.
/// Increments `checked` for each file inspected.
fn check_source_file(config_dir: &Path, source: &str, checked: &mut u32, issues: &mut Vec<String>)
{
    if is_url(source) == true
    {
        return;
    }

    let path = config_dir.join(source);
    *checked += 1;

    if path.exists() == false
    {
        issues.push(format!("{} (missing)", source));
    }
}

/// Check that a skill source directory exists in the local template cache
///
/// Only checks local-path skills (skips GitHub URL sources).
/// Increments `checked` for each directory inspected.
fn check_source_skill(config_dir: &Path, source: &str, checked: &mut u32, issues: &mut Vec<String>)
{
    if is_url(source) == true || is_github_url(source) == true
    {
        return;
    }

    let path = config_dir.join(source);
    *checked += 1;

    if path.exists() == false
    {
        issues.push(format!("{} (missing)", source));
    }
}

/// Fetch `templates.yml` from a remote URL or local path and return its content
///
/// For GitHub URLs the raw download URL for `templates.yml` is constructed via
/// `GitHub::raw_file_url`. For local paths the file is read directly.
fn fetch_remote_templates_yml(github: &GitHub, source: &str) -> Result<String>
{
    if is_github_url(source) == true
    {
        let gh = parse_github_url(source).ok_or_else(|| anyhow::anyhow!("Cannot parse GitHub URL: {}", source))?;
        let raw_url = github.raw_file_url(&gh, "templates.yml");
        let tmp = tempfile::NamedTempFile::new()?;
        github.download_file(&raw_url, tmp.path())?;
        Ok(fs::read_to_string(tmp.path())?)
    }
    else if is_url(source) == true
    {
        let url = format!("{}/templates.yml", source.trim_end_matches('/'));
        let tmp = tempfile::NamedTempFile::new()?;
        github.download_file(&url, tmp.path())?;
        Ok(fs::read_to_string(tmp.path())?)
    }
    else
    {
        let path = Path::new(source).join("templates.yml");
        Ok(fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("Cannot read {}: {}", path.display(), e))?)
    }
}

#[cfg(test)] mod tests;
