use std::fs;

use super::*;

const BASELINE: &str = r#"version: 5
main:
  source: AGENTS.md
  target: '$workspace/AGENTS.md'
languages:
  Rust++:
    files:
      - source: rpp-hint.md
        target: '$instructions'
      - source: rpp.toml
        target: '$workspace/.rpp.toml'
    skills:
      - source: skills/review
  CppScript:
    skills:
      - source: skills/review
skills:
  - source: skills/review
agents:
  bogus:
    skills:
      - source: skills/init
"#;

struct Fixture
{
    root:       tempfile::TempDir,
    config_dir: PathBuf
}

impl Fixture
{
    fn new() -> Self
    {
        let root = tempfile::TempDir::new().unwrap();
        let config_dir = root.path().join("templates");
        fs::create_dir_all(&config_dir).unwrap();
        fs::write(config_dir.join("templates.yml"), BASELINE).unwrap();
        Self { root, config_dir }
    }

    /// Writes a fetched layer cache with a matching manifest
    fn layer(&self, id: &str, templates: &str) -> LayerSpec
    {
        let dir = layer_cache_dir(&self.config_dir, id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("templates.yml"), templates).unwrap();
        let spec = LayerSpec { id: id.to_string(), uri: format!("/src/{}", id), ..Default::default() };
        SourceManifest { uri: spec.uri.clone(), fetched: "now".to_string(), ..Default::default() }.write(&dir).unwrap();
        spec
    }

    fn apply(&self, specs: &[LayerSpec], lenient: bool) -> Result<(TemplateConfig, AgentCatalog, TemplateSystems)>
    {
        let mut templates = crate::bom::TemplateConfig::load(&self.config_dir)?;
        let mut agents = AgentCatalog::default();
        let layers: Vec<(LayerSpec, ConfigScope)> = specs.iter().map(|spec| (spec.clone(), ConfigScope::Global)).collect();
        let systems = apply_layers(&mut templates, &mut agents, &self.config_dir, &layers, lenient)?;
        Ok((templates, agents, systems))
    }
}

fn sources(skills: &[SkillDefinition]) -> Vec<String>
{
    skills.iter().map(|skill| skill.source.clone()).collect()
}

#[test]
fn test_apply_layers_none_keeps_baseline()
{
    let fixture = Fixture::new();
    let (templates, _, systems) = fixture.apply(&[], false).unwrap();
    assert_eq!(templates.languages.len(), 2);
    assert_eq!(systems.systems.len(), 1);
    assert_eq!(systems.systems[0].id, BASELINE_ID);
    assert!(systems.overrides.is_empty() == true);
}

#[test]
fn test_apply_layers_skill_override_applies_to_every_shared_list()
{
    let fixture = Fixture::new();
    let spec = fixture.layer("fake-layer", "version: 5\nid: fake-layer\nlanguages:\n  Rust++:\n    skills:\n      - source: skills/review\n");
    let (templates, _, systems) = fixture.apply(&[spec], false).unwrap();

    let layer_review = rebase_source("skills/review", &layer_cache_dir(&fixture.config_dir, "fake-layer")).unwrap();
    assert_eq!(sources(&templates.skills), vec![layer_review.clone()]);
    assert_eq!(sources(&templates.languages["Rust++"].skills), vec![layer_review.clone()]);
    assert_eq!(sources(&templates.languages["CppScript"].skills), vec![layer_review]);
    assert_eq!(sources(&templates.agents["bogus"].skills), vec!["skills/init".to_string()], "agent lists are not rewritten");
    assert_eq!(systems.overrides, vec![Override { item: "skill 'review'".to_string(), winner: "fake-layer".to_string(), shadowed: BASELINE_ID.to_string() }]);
    bom::require_unique_skill_sources(&templates).unwrap();
}

#[test]
fn test_apply_layers_adds_skill_and_language_without_dropping_baseline()
{
    let fixture = Fixture::new();
    let spec = fixture.layer(
        "fake-layer",
        "version: 5\nid: fake-layer\nlanguages:\n  Rust++:\n    skills:\n      - source: skills/fake-review\n  Mojo++:\n    files:\n      - source: m.md\n        \
         target: '$instructions'\n"
    );
    let (templates, _, systems) = fixture.apply(&[spec], false).unwrap();

    let names: Vec<&str> = templates.languages["Rust++"].skills.iter().map(SkillDefinition::derive_name).collect();
    assert_eq!(names, vec!["review", "fake-review"]);
    assert!(templates.languages.contains_key("Mojo++") == true);
    assert_eq!(systems.contributors["languages.Rust++"], vec![BASELINE_ID.to_string(), "fake-layer".to_string()]);
    assert!(systems.overrides.is_empty() == true);
}

#[test]
fn test_apply_layers_fragments_append_or_replace_by_relative_source()
{
    let fixture = Fixture::new();
    let spec =
            fixture.layer(
                "fake-layer",
                "version: 5\nid: fake-layer\nlanguages:\n  Rust++:\n    files:\n      - source: rpp-hint.md\n        target: '$instructions'\n      - source: \
                 extra.md\n        target: '$instructions'\n      - source: other.toml\n        target: '$workspace/.rpp.toml'\n"
            );
    let (templates, _, systems) = fixture.apply(&[spec], false).unwrap();

    let dir = layer_cache_dir(&fixture.config_dir, "fake-layer");
    let files: Vec<(String, String)> = templates.languages["Rust++"].files.iter().map(|m| (m.source.clone(), m.target.clone())).collect();
    assert_eq!(files, vec![
        (rebase_source("rpp-hint.md", &dir).unwrap(), "$instructions".to_string()),
        (rebase_source("other.toml", &dir).unwrap(), "$workspace/.rpp.toml".to_string()),
        (rebase_source("extra.md", &dir).unwrap(), "$instructions".to_string()),
    ]);
    let items: Vec<&str> = systems.overrides.iter().map(|o| o.item.as_str()).collect();
    assert_eq!(items, vec!["fragment 'rpp-hint.md' (languages.Rust++)", "file '$workspace/.rpp.toml' (languages.Rust++)"]);
}

#[test]
fn test_apply_layers_later_layer_wins_and_attributes_shadowed_layer()
{
    let fixture = Fixture::new();
    let first = fixture.layer("bogus-layer", "version: 5\nid: bogus-layer\nskills:\n  - source: skills/review\n");
    let second = fixture.layer("fake-layer", "version: 5\nid: fake-layer\nskills:\n  - source: skills/review\n");
    let (templates, _, systems) = fixture.apply(&[first, second], false).unwrap();

    assert!(templates.skills[0].source.contains("fake-layer") == true);
    assert_eq!(systems.overrides.last().unwrap().shadowed, "bogus-layer");
    assert_eq!(systems.origin_of(Path::new(&templates.skills[0].source)), Some("fake-layer"));
    assert_eq!(systems.origin_of(Path::new("rpp.toml")), Some(BASELINE_ID));
}

#[test]
fn test_apply_layers_url_skill_expands_to_cached_names()
{
    let fixture = Fixture::new();
    let url = "https://github.com/bogus/skills/tree/main";
    let spec = fixture.layer("fake-layer", &format!("version: 5\nid: fake-layer\nskills:\n  - source: '{}'\n", url));
    let dir = layer_cache_dir(&fixture.config_dir, "fake-layer");
    let mut manifest = SourceManifest::read(&dir).unwrap().unwrap();
    manifest.url_skills.insert(url.to_string(), vec!["alpha".to_string(), "beta".to_string()]);
    manifest.write(&dir).unwrap();

    let (templates, ..) = fixture.apply(&[spec], false).unwrap();
    let names: Vec<&str> = templates.skills.iter().map(SkillDefinition::derive_name).collect();
    assert_eq!(names, vec!["review", "alpha", "beta"]);
}

#[test]
fn test_apply_layers_validation_errors()
{
    let fixture = Fixture::new();
    let missing_id = fixture.layer("fake-layer", "version: 5\n");
    assert!(fixture.apply(&[missing_id], false).unwrap_err().to_string().contains("must declare 'id: fake-layer'") == true);

    let wrong_version = fixture.layer("fake-layer", "version: 4\nid: fake-layer\n");
    assert!(fixture.apply(&[wrong_version], false).unwrap_err().to_string().contains("version 4") == true);

    let url_file =
        fixture.layer("fake-layer", "version: 5\nid: fake-layer\nmission:\n  - source: 'https://github.com/bogus/x/tree/main/m.md'\n    target: '$instructions'\n");
    assert!(fixture.apply(&[url_file], false).unwrap_err().to_string().contains("only supported for skills") == true);

    let escaping = fixture.layer("fake-layer", "version: 5\nid: fake-layer\nmission:\n  - source: '../secret.md'\n    target: '$instructions'\n");
    assert!(fixture.apply(&[escaping], false).is_err() == true);
}

#[test]
fn test_apply_layers_unfetched_or_changed_layer_strict_errors_lenient_skips()
{
    let fixture = Fixture::new();
    let unfetched = LayerSpec { id: "fake-layer".to_string(), uri: "/src/fake-layer".to_string(), ..Default::default() };
    assert!(fixture.apply(std::slice::from_ref(&unfetched), false).unwrap_err().to_string().contains("not been fetched") == true);
    let skipped = fixture.apply(&[unfetched], true).unwrap().2;
    assert_eq!(skipped.systems.len(), 1);
    assert_eq!(skipped.warnings.len(), 1);
    assert!(skipped.warnings[0].starts_with("Skipping template layer 'fake-layer': ") == true, "{:?}", skipped.warnings);

    let mut changed = fixture.layer("fake-layer", "version: 5\nid: fake-layer\n");
    changed.git_ref = Some("main".to_string());
    assert!(fixture.apply(&[changed], false).unwrap_err().to_string().contains("changed since it was fetched") == true);
    drop(fixture.root);
}

#[test]
fn test_apply_layers_merges_agent_defaults_by_name()
{
    let fixture = Fixture::new();
    let spec = fixture.layer("fake-layer", "version: 5\nid: fake-layer\nagents:\n  fake: {}\n");
    fs::write(
        layer_cache_dir(&fixture.config_dir, "fake-layer").join(AGENT_DEFAULTS_FILE),
        "version: 2\nagents:\n  - name: fake\n    markers: [.fake]\n    prompt_dir: $workspace/.fake/prompts\n    skill_dir: $workspace/.fake/skills\n    \
         reads_cross_client_skills: true\n"
    )
    .unwrap();

    let (templates, agents, _) = fixture.apply(&[spec], false).unwrap();
    assert!(templates.agents.contains_key("fake") == true);
    assert_eq!(agents.agents.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), vec!["fake"]);
}

/// Baseline with groups of every kind for the merge tests
const RICH_BASELINE: &str = r#"version: 5
languages:
  Rust++:
    includes: [rpp-shared]
    files:
      - source: rpp.toml
        target: '$workspace/.rpp.toml'
shared:
  rpp-shared:
    files:
      - source: shared.md
        target: '$workspace/SHARED.md'
integration:
  bogus-ci:
    files:
      - source: ci.yml
        target: '$workspace/.ci.yml'
agents:
  bogus:
    instructions:
      - source: bogus.md
        target: '$workspace/BOGUS.md'
    skills:
      - source: skills/init
    directories:
      - target: '$workspace/.bogus'
"#;

const RICH_LAYER: &str = r#"version: 5
id: fake-layer
main:
  source: AGENTS.md
  target: '$workspace/AGENTS.md'
languages:
  Rust++:
    includes: [rpp-shared, fake-shared]
shared:
  rpp-shared:
    files:
      - source: shared.md
        target: '$workspace/SHARED.md'
    skills:
      - source: skills/shared-review
  fake-shared:
    files:
      - source: fake.md
        target: '$workspace/FAKE.md'
integration:
  bogus-ci:
    files:
      - source: ci.yml
        target: '$workspace/.ci.yml'
      - source: ci.yml
        target: '$workspace/.ci.yml'
  fake-ci:
    files:
      - source: fake-ci.yml
        target: '$workspace/.fake-ci.yml'
agents:
  bogus:
    prompts:
      - source: prompt.md
        target: '$workspace/.bogus/prompts/prompt.md'
    skills:
      - source: skills/init
      - source: skills/init
      - source: skills/bogus-extra
    directories:
      - target: '$workspace/.bogus'
      - target: '$workspace/.bogus/cache'
"#;

impl Fixture
{
    /// A fixture whose baseline `templates.yml` is `baseline`
    fn with_baseline(baseline: &str) -> Self
    {
        let fixture = Self::new();
        fs::write(fixture.config_dir.join("templates.yml"), baseline).unwrap();
        fixture
    }
}

#[test]
fn test_apply_layers_merges_every_group_kind_and_records_overrides() -> anyhow::Result<()>
{
    let fixture = Fixture::with_baseline(RICH_BASELINE);
    let spec = fixture.layer("fake-layer", RICH_LAYER);
    let (templates, _, systems) = fixture.apply(&[spec], false)?;

    assert!(templates.main.as_ref().is_some_and(|main| main.source.contains("fake-layer")) == true, "the layer adds a main template");
    assert_eq!(templates.languages["Rust++"].includes, vec!["rpp-shared", "fake-shared"]);
    assert_eq!(templates.shared["rpp-shared"].skills.len(), 1);
    assert!(templates.shared.contains_key("fake-shared") == true);
    assert_eq!(templates.integration["bogus-ci"].files.len(), 1, "one target keeps one mapping");
    assert!(templates.integration.contains_key("fake-ci") == true);
    let bogus = &templates.agents["bogus"];
    assert_eq!(bogus.instructions.len(), 1);
    assert_eq!(bogus.prompts.len(), 1);
    assert_eq!(bogus.skills.iter().map(SkillDefinition::derive_name).collect::<Vec<_>>(), vec!["init", "bogus-extra"]);
    assert_eq!(bogus.directories.len(), 2);

    let items: Vec<&str> = systems.overrides.iter().map(|o| o.item.as_str()).collect();
    assert!(items.contains(&"file '$workspace/SHARED.md' (shared.rpp-shared)") == true, "{:?}", items);
    assert!(items.contains(&"file '$workspace/.ci.yml' (integration.bogus-ci)") == true, "{:?}", items);
    assert!(items.contains(&"skill 'init' (agents.bogus)") == true, "{:?}", items);
    assert_eq!(items.iter().filter(|item| item.contains(".ci.yml") == true).count(), 1, "a repeated mapping is no new override");
    Ok(())
}

#[test]
fn test_apply_layers_records_a_replaced_main_template_and_agent_defaults() -> anyhow::Result<()>
{
    let fixture = Fixture::new();
    let spec = fixture.layer("fake-layer", "version: 5\nid: fake-layer\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\n");
    let defaults = "version: 2\nagents:\n  - name: bogus\n    markers: [.bogus]\n    prompt_dir: $workspace/.bogus/prompts\n    skill_dir: \
                    $workspace/.bogus/skills\n    reads_cross_client_skills: true\n";
    fs::write(layer_cache_dir(&fixture.config_dir, "fake-layer").join(AGENT_DEFAULTS_FILE), defaults)?;

    let mut templates = crate::bom::TemplateConfig::load(&fixture.config_dir)?;
    let mut agents = agent_defaults::parse_agent_catalog(&defaults.replace("true", "false"))?;
    let systems = apply_layers(&mut templates, &mut agents, &fixture.config_dir, &[(spec, ConfigScope::Workspace)], false)?;

    assert!(agents.agents[0].reads_cross_client_skills == true, "the layer's agent defaults win");
    let overrides: Vec<(&str, &str)> = systems.overrides.iter().map(|o| (o.item.as_str(), o.shadowed.as_str())).collect();
    assert!(overrides.contains(&("main template", BASELINE_ID)) == true, "{:?}", overrides);
    assert!(overrides.contains(&("agent defaults 'bogus'", BASELINE_ID)) == true, "{:?}", overrides);
    Ok(())
}

#[test]
fn test_apply_layers_rejects_broken_layers() -> anyhow::Result<()>
{
    let fixture = Fixture::new();
    let error = |spec: LayerSpec| fixture.apply(&[spec], false).err().map(|e| e.to_string()).unwrap_or_default();
    let dir = layer_cache_dir(&fixture.config_dir, "fake-layer");

    assert!(error(fixture.layer("fake-layer", "version: 5\nid: bogus-layer\n")).contains("declares id 'bogus-layer'") == true);
    assert!(error(fixture.layer("fake-layer", "version: [broken")).contains("template layer 'fake-layer'") == true);
    let conflicting = "version: 5\nid: fake-layer\nskills:\n  - source: skills/review\nlanguages:\n  Rust++:\n    skills:\n      - source: other/review\n";
    assert!(error(fixture.layer("fake-layer", conflicting)).contains("conflicting skills") == true);
    assert!(error(fixture.layer("fake-layer", "version: 5\nid: fake-layer\nskills:\n  - source: ../escape\n")).contains("inside its base") == true);
    let url_main = "version: 5\nid: fake-layer\nmain:\n  source: 'https://github.com/bogus/x/tree/main/AGENTS.md'\n  target: '$workspace/AGENTS.md'\n";
    assert!(error(fixture.layer("fake-layer", url_main)).contains("only supported for skills") == true);

    let url = "https://github.com/bogus/skills";
    let url_skill = fixture.layer("fake-layer", &format!("version: 5\nid: fake-layer\nskills:\n  - source: '{}'\n", url));
    assert!(error(url_skill.clone()).contains("is not cached") == true);
    let mut manifest = SourceManifest::read(&dir)?.ok_or_else(|| anyhow::anyhow!("no manifest"))?;
    manifest.url_skills.insert(url.to_string(), vec!["../escape".to_string()]);
    manifest.write(&dir)?;
    assert!(error(url_skill).contains("inside its base") == true);

    let spec = fixture.layer("fake-layer", "version: 5\nid: fake-layer\n");
    fs::write(dir.join(AGENT_DEFAULTS_FILE), "agents: [broken")?;
    assert!(error(spec.clone()).contains("template layer 'fake-layer'") == true);
    fs::remove_file(dir.join(AGENT_DEFAULTS_FILE))?;
    fs::write(dir.join(SOURCE_MANIFEST_FILE), "uri: [broken")?;
    assert!(error(spec).contains("Invalid") == true);
    Ok(())
}

#[test]
fn test_apply_layers_rejects_duplicate_ids_and_an_invalid_baseline_id() -> anyhow::Result<()>
{
    let fixture = Fixture::new();
    let spec = fixture.layer("fake-layer", "version: 5\nid: fake-layer\n");
    let duplicate = fixture.apply(&[spec.clone(), spec], false);
    assert!(duplicate.is_err_and(|e| e.to_string().contains("used by more than one system")) == true);

    let invalid = Fixture::with_baseline("version: 5\nid: Not Valid\n");
    assert!(invalid.apply(&[], false).is_err_and(|e| e.to_string().contains("Invalid template system id")) == true);
    Ok(())
}

#[test]
fn test_source_manifest_matches_only_the_same_source() -> anyhow::Result<()>
{
    let spec = LayerSpec { id: "fake-layer".into(), uri: "/src/fake".into(), git_ref: Some("main".into()), path: Some("catalog".into()) };
    let manifest = SourceManifest { uri: spec.uri.clone(), git_ref: spec.git_ref.clone(), path: spec.path.clone(), ..Default::default() };
    assert!(manifest.matches(&spec) == true);
    assert!(SourceManifest { uri: "/src/other".into(), ..manifest.clone() }.matches(&spec) == false);
    assert!(SourceManifest { path: None, ..manifest }.matches(&spec) == false);
    Ok(())
}

#[test]
fn test_origin_of_needs_a_baseline()
{
    assert!(TemplateSystems::default().origin_of(Path::new("rpp.toml")).is_none() == true);
}

#[test]
fn test_apply_layers_settles_a_url_skill_by_its_discovered_name()
{
    // SPEC-06: the layer's URL yields 'review', which the baseline also ships; the layer wins by name.
    let fixture = Fixture::new();
    let url = "https://github.com/bogus/skills/tree/main";
    let spec = fixture.layer("fake-layer", &format!("version: 5\nid: fake-layer\nskills:\n  - source: '{}'\n", url));
    let dir = layer_cache_dir(&fixture.config_dir, "fake-layer");
    let mut manifest = SourceManifest::read(&dir).unwrap().unwrap();
    manifest.url_skills.insert(url.to_string(), vec!["review".to_string()]);
    manifest.write(&dir).unwrap();

    let (templates, _, systems) = fixture.apply(&[spec], false).unwrap();
    assert_eq!(templates.skills.len(), 1);
    assert_eq!(systems.origin_of(Path::new(&templates.skills[0].source)), Some("fake-layer"), "{:?}", templates.skills);
}

#[test]
fn test_apply_layers_loads_baseline_url_skills_as_their_cached_copies()
{
    let fixture = Fixture::new();
    let url = "https://github.com/bogus/skills/tree/main/remote";
    let catalog = BASELINE.replace("skills:\n  - source: skills/review\nagents:", &format!("skills:\n  - source: skills/review\n  - source: '{}'\nagents:", url));
    fs::write(fixture.config_dir.join("templates.yml"), catalog).unwrap();

    // Not fetched: a strict load fails, a lenient one skips the skill with a warning.
    let strict = fixture.apply(&[], false).unwrap_err().to_string();
    assert_eq!(strict, format!("skill '{}' is not cached; run 'slopctl templates --update'", url));
    let (templates, _, systems) = fixture.apply(&[], true).unwrap();
    assert_eq!(templates.skills.len(), 1);
    assert!(systems.warnings[0].starts_with(&format!("Skipping skill '{}'", url)) == true, "{:?}", systems.warnings);

    let mut manifest = SourceManifest { uri: "/src".to_string(), fetched: "now".to_string(), ..Default::default() };
    manifest.url_skills.insert(url.to_string(), vec!["remote".to_string()]);
    manifest.write(&fixture.config_dir).unwrap();
    let (templates, ..) = fixture.apply(&[], false).unwrap();
    let sources: Vec<&str> = templates.skills.iter().map(|skill| skill.source.as_str()).collect();
    assert_eq!(sources, vec!["skills/review", "skills/remote"], "the cache holds the URL skill under its discovered name (SPEC-05)");
}

#[test]
fn test_apply_layers_checks_layer_skill_names_after_resolving_urls()
{
    // Regression (SPEC-06): both URLs end in 'skills', which the uniqueness check took for one name
    // with two sources, although they yield the different skills 'alpha' and 'beta'.
    let fixture = Fixture::new();
    let (first, second) = ("https://github.com/bogus/x/tree/main/skills", "https://github.com/fake/y/tree/main/skills");
    let spec = fixture.layer("fake-layer", &format!("version: 5\nid: fake-layer\nskills:\n  - source: '{}'\n  - source: '{}'\n", first, second));
    let dir = layer_cache_dir(&fixture.config_dir, "fake-layer");
    let mut manifest = SourceManifest::read(&dir).unwrap().unwrap();
    manifest.url_skills.insert(first.to_string(), vec!["alpha".to_string()]);
    manifest.url_skills.insert(second.to_string(), vec!["beta".to_string()]);
    manifest.write(&dir).unwrap();

    let (templates, ..) = fixture.apply(&[spec], false).unwrap();
    let names: Vec<&str> = templates.skills.iter().map(SkillDefinition::derive_name).collect();
    assert_eq!(names, vec!["review", "alpha", "beta"]);
}
