//! Template verification command

use std::path::{Path, PathBuf};

use owo_colors::OwoColorize;

use super::{CatalogSource, SourceKind, TemplateManager};
use crate::{
    Result,
    agent_overlay::EffectiveCatalogs,
    bom::{self, TemplateConfig},
    config::{EffectiveConfig, LayerSpec},
    git,
    github::{GitHub, is_url},
    template_layer::{self, SourceManifest},
    ui::{Mark, Ui},
    utils::{plural, sorted_keys}
};

impl TemplateManager
{
    /// Verifies the template cache and its freshness
    ///
    /// Freshness is checked against `from` when given, otherwise against the source the cache was
    /// fetched from (noting when that is not the `configured` one), so `--update --from X` followed
    /// by `--verify` compares with X (SPEC-08). An unreachable source is a warning unless `strict`.
    ///
    /// # Errors
    ///
    /// Returns an error summarising the number of issues found
    pub fn verify_from(&self, from: Option<&CatalogSource>, configured: &CatalogSource, strict: bool) -> Result<()>
    {
        let mut issues: Vec<String> = Vec::new();

        if self.has_global_templates() == false
        {
            self.ui.error("Global templates not installed");
            self.ui.hint("Run: slopctl templates --update");
            return Err(anyhow::anyhow!("Verification found 1 issue"));
        }

        // Section C: YAML structure
        let config = self.verify_yaml_structure(&mut issues);

        // Section A: Local file integrity (only possible when YAML parsed successfully)
        if let Some(ref cfg) = config
        {
            self.verify_local_integrity(cfg, &self.config_dir, &mut issues);
        }

        // Section L: Template layers, each checked against its own cache
        self.verify_layers(config.as_ref().map(|c| c.version), strict, &mut issues);

        // Section D: Agent catalogs, including user overlays
        self.verify_agent_catalogs(config.as_ref(), &mut issues);

        // Section B: Source freshness
        let manifest = SourceManifest::read(&self.config_dir).ok().flatten();
        let source = verification_source(&self.ui, from, manifest.as_ref().map(SourceManifest::source), configured);
        self.verify_source_freshness(&source, strict, &mut issues);

        self.ui.blank();
        if issues.is_empty() == true
        {
            self.ui.ok("All checks passed");
            Ok(())
        }
        else
        {
            Err(anyhow::anyhow!("Verification found {} issue{}", issues.len(), plural(issues.len(), "", "s")))
        }
    }

    /// Section C: parse `templates.yml` and validate its structure
    ///
    /// Returns `Some(config)` on success so later sections can reuse the parsed config,
    /// or `None` when parsing fails (further checks are skipped).
    fn verify_yaml_structure(&self, issues: &mut Vec<String>) -> Option<TemplateConfig>
    {
        self.ui.info("YAML structure");

        let config = match TemplateConfig::load(&self.config_dir)
        {
            | Ok(c) => c,
            | Err(e) =>
            {
                self.ui.item(Mark::Fail, &format!("templates.yml: {}", e));
                issues.push(format!("templates.yml parse error: {}", e));
                return None;
            }
        };

        // Version range
        if bom::SUPPORTED_VERSIONS.contains(&config.version) == true
        {
            self.ui.item(Mark::Ok, &format!("version: {}", config.version));
        }
        else
        {
            fail(&self.ui, issues, format!("unsupported version: {}", config.version));
        }

        // Main source present
        match &config.main
        {
            | Some(main) if main.source.is_empty() == false =>
            {
                self.ui.item(Mark::Ok, "main source present");
            }
            | _ =>
            {
                fail(&self.ui, issues, "main.source is missing or empty".to_string());
            }
        }

        // No duplicate targets: collect all (source, target) pairs and check
        report_section(&self.ui, "no duplicate targets", collect_duplicate_target_issues(&config, &self.config_dir), issues);

        report_skill_conflicts(&self.ui, &config, issues);
        report_section(&self.ui, "names unambiguous", bom::name_conflicts(&config), issues);

        Some(config)
    }

    /// Section A: verify that every non-URL source file/dir exists in the local template cache
    fn verify_local_integrity(&self, config: &TemplateConfig, dir: &Path, issues: &mut Vec<String>)
    {
        self.ui.info("Local file integrity");

        // Sections in a fixed order, groups sorted by name, so the report is stable
        let mut sources: Vec<&str> = config.main.iter().map(|main| main.source.as_str()).collect();
        for agent in sorted_keys(&config.agents).into_iter().map(|name| &config.agents[name])
        {
            sources.extend(agent.instructions.iter().chain(&agent.prompts).map(|mapping| mapping.source.as_str()));
            sources.extend(agent.skills.iter().map(|skill| skill.source.as_str()));
        }
        for lang in sorted_keys(&config.languages).into_iter().map(|name| &config.languages[name])
        {
            sources.extend(lang.files.iter().map(|mapping| mapping.source.as_str()));
            sources.extend(lang.skills.iter().map(|skill| skill.source.as_str()));
        }
        for group in sorted_keys(&config.shared).into_iter().map(|name| &config.shared[name])
        {
            sources.extend(group.files.iter().map(|mapping| mapping.source.as_str()));
            sources.extend(group.skills.iter().map(|skill| skill.source.as_str()));
        }
        for group in config.integration.values()
        {
            sources.extend(group.files.iter().map(|mapping| mapping.source.as_str()));
        }
        sources.extend(config.skills.iter().map(|skill| skill.source.as_str()));
        sources.extend(config.preamble.iter().chain(&config.principles).chain(&config.mission).map(|mapping| mapping.source.as_str()));

        let mut checked = 0u32;
        let mut local_issues: Vec<String> = Vec::new();
        for source in sources
        {
            check_source(dir, source, &mut checked, &mut local_issues);
        }

        if local_issues.is_empty() == true
        {
            self.ui.item(Mark::Ok, &format!("{} file{} present", checked, plural(checked as usize, "", "s")));
        }
        else
        {
            for msg in &local_issues
            {
                self.ui.item(Mark::Fail, msg);
            }
            self.ui.item(Mark::Warn, &format!("{} of {} file{} OK", checked - local_issues.len() as u32, checked, plural(checked as usize, "", "s")));
        }

        issues.extend(local_issues);
    }

    /// Section D: cross-check `templates.yml` against `agent-defaults.yml` and validate overlay agents
    fn verify_agent_catalogs(&self, shipped: Option<&TemplateConfig>, issues: &mut Vec<String>)
    {
        self.ui.info("Agent catalogs");

        let catalogs = self.catalogs();
        let catalogs = match catalogs
        {
            | Ok(c) => c,
            | Err(e) =>
            {
                fail(&self.ui, issues, format!("agent catalogs: {}", e));
                return;
            }
        };

        let shipped_duplicates = shipped.map(|config| collect_duplicate_target_issues(config, &self.config_dir)).unwrap_or_default();
        let catalog_issues = agent_catalog_issues(&catalogs, &self.config_dir, &shipped_duplicates);

        for overlay in &catalogs.overlays
        {
            self.ui.item(Mark::Info, &format!("overlay agent {} ({}): {}", overlay.name.green(), overlay.scope, overlay.dir.display()));
        }
        report_section(&self.ui, "agent catalogs consistent", catalog_issues, issues);
    }

    /// Section B: compare the cache with its source
    fn verify_source_freshness(&self, source: &CatalogSource, strict: bool, issues: &mut Vec<String>)
    {
        self.ui.info("Source freshness");
        check_freshness(&self.ui, &self.github, source, &self.config_dir, strict, issues);
    }

    /// Section L: verify every configured template layer and the merged result
    fn verify_layers(&self, baseline_version: Option<u32>, strict: bool, issues: &mut Vec<String>)
    {
        let layers = match EffectiveConfig::configured_layers(self.global_dir.as_deref(), &self.workspace)
        {
            | Ok(layers) => layers,
            | Err(e) =>
            {
                let msg = format!("template layer configuration: {}", e);
                self.ui.info(&format!("Template layers\n  {} {}", "✗".red(), msg));
                issues.push(msg);
                return;
            }
        };

        for (spec, scope) in &layers
        {
            self.ui.info(&format!("Template layer '{}' ({}, {})", spec.id.green(), scope, spec.uri));
            let dir = template_layer::layer_cache_dir(&self.config_dir, &spec.id);
            let unusable = match SourceManifest::read(&dir)
            {
                | Ok(Some(manifest)) if manifest.matches(spec) == true =>
                {
                    self.verify_layer_cache(spec, &dir, &manifest, baseline_version, strict, issues);
                    None
                }
                | Ok(Some(_)) => Some(format!("layer '{}' configuration changed since it was fetched - run: slopctl templates --update", spec.id)),
                | Ok(None) => Some(format!("layer '{}' has not been fetched - run: slopctl templates --update", spec.id)),
                | Err(e) => Some(format!("layer '{}': {}", spec.id, e))
            };
            if let Some(msg) = unusable
            {
                fail(&self.ui, issues, msg);
            }
        }

        if layers.is_empty() == false &&
            let Ok(catalogs) = self.catalogs()
        {
            self.ui.info("Template layer overrides");
            if catalogs.systems.overrides.is_empty() == true
            {
                self.ui.item(Mark::Ok, "no baseline items overridden");
            }
            for item in &catalogs.systems.overrides
            {
                self.ui.item(Mark::Info, &format!("{} from '{}' replaces '{}'", item.item, item.winner, item.shadowed));
            }
        }
    }

    /// Checks a fetched layer cache: catalog structure, file integrity and freshness
    fn verify_layer_cache(&self, spec: &LayerSpec, dir: &Path, manifest: &SourceManifest, baseline_version: Option<u32>, strict: bool, issues: &mut Vec<String>)
    {
        let config = match TemplateConfig::load(dir)
        {
            | Ok(config) => config,
            | Err(e) =>
            {
                fail(&self.ui, issues, format!("layer '{}' templates.yml: {}", spec.id, e));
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
            config
                .url_skill_sources()
                .into_iter()
                .filter(|source| manifest.url_skills.contains_key(*source) == false)
                .map(|source| format!("layer '{}' skill '{}' is not cached - run: slopctl templates --update", spec.id, source))
        );
        report_section(&self.ui, "id, version and targets valid", structure, issues);

        report_skill_conflicts(&self.ui, &config, issues);
        report_section(&self.ui, "names unambiguous", bom::name_conflicts(&config), issues);
        self.verify_local_integrity(&config, dir, issues);
        check_freshness(&self.ui, &self.github, &CatalogSource::layer(spec), dir, strict, issues);
    }
}

/// The source `--verify` compares a cache with: `from`, else the recorded one, else the configured one
///
/// When the cache was fetched from another source than the configured one, that is noted, since
/// the next plain `--update` will replace it (SPEC-08).
pub(super) fn verification_source<'a>(
    ui: &Ui, from: Option<&CatalogSource<'a>>, recorded: Option<CatalogSource<'a>>, configured: &CatalogSource<'a>
) -> CatalogSource<'a>
{
    match (from, recorded)
    {
        | (Some(from), _) => *from,
        | (None, Some(recorded)) =>
        {
            if recorded != *configured
            {
                ui.item(Mark::Info, &format!("fetched from {}; the configured source is {}", recorded.describe(), configured.describe()));
            }
            recorded
        }
        | (None, None) => *configured
    }
}

/// Compares a cached catalog with its source and records a stale cache as an issue
///
/// Git sources compare the cached commit with the remote ref (`git ls-remote`), GitHub tree URLs
/// the cached commit with the newest commit of the catalog directory, and local and archive
/// sources the recorded hash with a hash over every file of the source (SPEC-08), so a change to
/// any file is noticed; an archive is downloaded again for this. A cache without a recorded commit
/// or hash counts as stale. An unreachable source is a warning, or an issue with `strict`.
fn check_freshness(ui: &Ui, github: &GitHub, source: &CatalogSource, dir: &Path, strict: bool, issues: &mut Vec<String>)
{
    let manifest = SourceManifest::read(dir).ok().flatten().unwrap_or_default();
    let same_commit = |remote: String| manifest.commit.as_deref() == Some(remote.as_str());
    let same_hash = |root: &Path| {
        super::catalog_root(root, source.path)
            .and_then(|catalog| crate::utils::hash_tree(&catalog))
            .map(|hash| manifest.content_hash.as_deref() == Some(hash.as_str()))
    };
    let fresh = source.checked_kind().and_then(|kind| match kind
    {
        | SourceKind::Git => git::remote_commit(source.uri, source.git_ref).map(same_commit),
        | SourceKind::Archive => github.download_archive(source.uri).and_then(|(_archive, root)| same_hash(&root)),
        | SourceKind::GitHubTree => super::github_tree_url(source.uri).and_then(|parsed| github.latest_commit(&parsed)).map(same_commit),
        | SourceKind::Local => same_hash(Path::new(source.uri))
    });

    match fresh
    {
        | Ok(true) => ui.item(Mark::Ok, "local templates match source"),
        | Ok(false) =>
        {
            let msg = format!("local templates differ from source {}", source.describe());
            ui.item(Mark::Warn, &format!("{} — run: slopctl templates --update", msg));
            issues.push(msg);
        }
        | Err(e) if strict == false => ui.item(Mark::Warn, &format!("could not compare with source: {}", e)),
        | Err(e) => fail(ui, issues, format!("could not compare with source {}: {}", source.describe(), e))
    }
}

/// Prints `msg` as a failed check and records it as an issue
fn fail(ui: &Ui, issues: &mut Vec<String>, msg: String)
{
    ui.item(Mark::Fail, &msg);
    issues.push(msg);
}

/// Prints `ok` when a check found nothing, otherwise each message as a failure, and records the messages as issues
fn report_section(ui: &Ui, ok: &str, msgs: Vec<String>, issues: &mut Vec<String>)
{
    if msgs.is_empty() == true
    {
        ui.item(Mark::Ok, ok);
    }
    for msg in msgs
    {
        fail(ui, issues, msg);
    }
}

/// Reports skill names with several sources: conflicts in shared lists are issues, agent variants information
///
/// An agent-list skill named like a shared skill overrides it for that agent (SPEC-27), so a variant
/// is explained rather than flagged.
fn report_skill_conflicts(ui: &Ui, config: &TemplateConfig, issues: &mut Vec<String>)
{
    let conflicts = bom::skill_source_conflicts(config);
    if conflicts.is_empty() == true
    {
        ui.item(Mark::Ok, "no conflicting skill sources");
    }
    for conflict in &conflicts
    {
        let definitions: Vec<String> = conflict.definitions.iter().map(|(location, source)| format!("'{}' ({})", source, location)).collect();
        if conflict.agent_variants == true
        {
            ui.item(
                Mark::Info,
                &format!(
                    "skill '{}' has agent-specific variants: {}; an installed agent with its own variant gets it instead of the shared copy",
                    conflict.name,
                    definitions.join(", ")
                )
            );
        }
        else
        {
            fail(ui, issues, format!("skill '{}' has different sources: {}", conflict.name, definitions.join(", ")));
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
    // Loading the catalogs added every overlay agent to the templates.
    for agent_cfg in catalogs.overlays.iter().filter_map(|overlay| catalogs.templates.agents.get(&overlay.name))
    {
        let sources = agent_cfg.instructions.iter().chain(&agent_cfg.prompts).map(|mapping| &mapping.source).chain(agent_cfg.skills.iter().map(|skill| &skill.source));
        for source in sources
        {
            check_source(config_dir, source, &mut checked, &mut issues);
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
    let normalized = target.replace("$workspace/", "").replace("$workspace\\", "").replace("$instructions", "<instructions>");
    PathBuf::from(normalized)
}

/// Checks that a local file or skill source exists in the template cache `config_dir`
///
/// URL sources are downloaded at install time and skipped. Increments `checked` for each source inspected.
fn check_source(config_dir: &Path, source: &str, checked: &mut u32, issues: &mut Vec<String>)
{
    if is_url(source) == false
    {
        *checked += 1;
        if config_dir.join(source).exists() == false
        {
            issues.push(format!("{} (missing)", source));
        }
    }
}

#[cfg(test)] mod tests;
