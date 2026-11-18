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
        let mut templates = load_template_config(&self.config_dir)?;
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
    assert_eq!(fixture.apply(&[unfetched], true).unwrap().2.systems.len(), 1);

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
        "version: 1\nagents:\n  - name: fake\n    markers: [.fake]\n    prompt_dir: $workspace/.fake/prompts\n    skill_dir: $workspace/.fake/skills\n    \
         reads_cross_client_skills: true\n"
    )
    .unwrap();

    let (templates, agents, _) = fixture.apply(&[spec], false).unwrap();
    assert!(templates.agents.contains_key("fake") == true);
    assert_eq!(agents.agents.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), vec!["fake"]);
}
