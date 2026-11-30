use super::*;

fn make_mapping(source: &str, target: &str) -> FileMapping
{
    FileMapping { source: source.to_string(), target: target.to_string() }
}

fn make_lang(includes: Vec<String>, files: Vec<FileMapping>) -> LanguageConfig
{
    LanguageConfig { includes, files, skills: vec![] }
}

fn make_shared(files: Vec<FileMapping>) -> SharedConfig
{
    SharedConfig { files, skills: vec![] }
}

fn minimal_config() -> TemplateConfig
{
    TemplateConfig {
        version:     5,
        id:          None,
        main:        None,
        agents:      HashMap::new(),
        languages:   HashMap::new(),
        shared:      HashMap::new(),
        integration: BTreeMap::new(),
        preamble:    vec![],
        principles:  vec![],
        mission:     vec![],
        skills:      vec![]
    }
}

// -- default_version --

#[test]
fn test_default_version_returns_5()
{
    assert_eq!(default_version(), 5);
}

// -- TemplateConfig serde --

#[test]
fn test_template_config_version_defaults_to_5() -> anyhow::Result<()>
{
    let yaml = "languages: {}";
    let config: TemplateConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.version, 5);
    Ok(())
}

#[test]
fn test_template_config_explicit_version() -> anyhow::Result<()>
{
    let yaml = "version: 2\nlanguages: {}";
    let config: TemplateConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.version, 2);
    Ok(())
}

#[test]
fn test_integration_groups_iterate_in_sorted_order() -> anyhow::Result<()>
{
    let yaml = r#"
languages: {}
integration:
  zeta:
    files:
      - source: z.md
        target: '$instructions'
  alpha:
    files:
      - source: a.md
        target: '$instructions'
  midway:
    files:
      - source: m.md
        target: '$instructions'
"#;
    let config: TemplateConfig = serde_yaml::from_str(yaml)?;
    let keys: Vec<&str> = config.integration.keys().map(String::as_str).collect();
    assert_eq!(keys, ["alpha", "midway", "zeta"], "integration groups must iterate in sorted key order");
    Ok(())
}

#[test]
fn test_template_config_optional_fields_absent() -> anyhow::Result<()>
{
    let yaml = "languages: {}";
    let config: TemplateConfig = serde_yaml::from_str(yaml)?;
    assert!(config.main.is_none() == true);
    assert!(config.agents.is_empty() == true);
    assert!(config.shared.is_empty() == true);
    assert!(config.integration.is_empty() == true);
    assert!(config.principles.is_empty() == true);
    assert!(config.mission.is_empty() == true);
    assert!(config.skills.is_empty() == true);
    Ok(())
}

// -- LanguageConfig serde --

#[test]
fn test_language_config_files_defaults_empty() -> anyhow::Result<()>
{
    let yaml = "includes: [foo]";
    let config: LanguageConfig = serde_yaml::from_str(yaml)?;
    assert!(config.files.is_empty() == true);
    assert_eq!(config.includes.len(), 1);
    Ok(())
}

#[test]
fn test_language_config_includes_absent() -> anyhow::Result<()>
{
    let yaml = "files:\n  - source: a.md\n    target: '$instructions'";
    let config: LanguageConfig = serde_yaml::from_str(yaml)?;
    assert!(config.includes.is_empty() == true);
    assert_eq!(config.files.len(), 1);
    Ok(())
}

// -- resolve_language_files: basic --

#[test]
fn test_resolve_simple_language_no_includes() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), make_lang(vec![], vec![make_mapping("rpp.md", "$instructions"), make_mapping("rpp.toml", "$workspace/.rpp.toml")]));

    let files = resolve_language_files("Rust++", &config)?;
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].source, "rpp.md");
    assert_eq!(files[1].source, "rpp.toml");
    Ok(())
}

#[test]
fn test_resolve_language_not_found()
{
    let config = minimal_config();
    let err = resolve_language_files("nonexistent", &config).unwrap_err();
    assert!(err.to_string().contains("not found in templates.yml") == true);
}

// -- resolve_language_files: shared includes --

#[test]
fn test_resolve_includes_shared_group() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    let mut shared = HashMap::new();
    shared.insert(
        "shared-build".to_string(),
        make_shared(vec![make_mapping("shared-build.md", "$instructions"), make_mapping("shared.gitignore", "$workspace/.gitignore")])
    );
    config.shared = shared;

    config.languages.insert("Rust++".to_string(), make_lang(vec!["shared-build".to_string()], vec![make_mapping("rpp.md", "$instructions")]));

    let files = resolve_language_files("Rust++", &config)?;
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].source, "shared-build.md");
    assert_eq!(files[1].source, "shared.gitignore");
    assert_eq!(files[2].source, "rpp.md");
    Ok(())
}

// -- resolve_language_files: language includes --

#[test]
fn test_resolve_includes_another_language() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config
        .languages
        .insert("Rust++".to_string(), make_lang(vec![], vec![make_mapping("rpp.md", "$instructions"), make_mapping("rpp.ini", "$workspace/.editorconfig")]));
    config.languages.insert("CppScript".to_string(), make_lang(vec!["Rust++".to_string()], vec![make_mapping("cppscript.md", "$instructions")]));

    let files = resolve_language_files("CppScript", &config)?;
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].source, "rpp.md");
    assert_eq!(files[1].source, "rpp.ini");
    assert_eq!(files[2].source, "cppscript.md");
    Ok(())
}

// -- resolve_language_files: transitive includes --

#[test]
fn test_resolve_transitive_includes() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    let mut shared = HashMap::new();
    shared.insert("base".to_string(), make_shared(vec![make_mapping("base.gitignore", "$workspace/.gitignore")]));
    config.shared = shared;

    config.languages.insert("a".to_string(), make_lang(vec!["base".to_string()], vec![make_mapping("a.md", "$instructions")]));
    config.languages.insert("b".to_string(), make_lang(vec!["a".to_string()], vec![make_mapping("b.md", "$instructions")]));

    let files = resolve_language_files("b", &config)?;
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].source, "base.gitignore");
    assert_eq!(files[1].source, "a.md");
    assert_eq!(files[2].source, "b.md");
    Ok(())
}

// -- resolve_language_files: mixed shared + language includes --

#[test]
fn test_resolve_mixed_shared_and_language_includes() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    let mut shared = HashMap::new();
    shared.insert("shared-build".to_string(), make_shared(vec![make_mapping("shared-build.md", "$instructions")]));
    config.shared = shared;

    config.languages.insert("Rust++".to_string(), make_lang(vec![], vec![make_mapping("rpp.md", "$instructions")]));
    config
        .languages
        .insert("CppScript".to_string(), make_lang(vec!["shared-build".to_string(), "Rust++".to_string()], vec![make_mapping("extension.md", "$instructions")]));

    let files = resolve_language_files("CppScript", &config)?;
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].source, "shared-build.md");
    assert_eq!(files[1].source, "rpp.md");
    assert_eq!(files[2].source, "extension.md");
    Ok(())
}

// -- resolve_language_files: include-only language (empty files) --

#[test]
fn test_resolve_include_only_language() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), make_lang(vec![], vec![make_mapping("rpp.md", "$instructions")]));
    config.languages.insert("CppScript".to_string(), make_lang(vec!["Rust++".to_string()], vec![]));

    let files = resolve_language_files("CppScript", &config)?;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].source, "rpp.md");
    Ok(())
}

// -- resolve_language_files: error cases --

#[test]
fn test_resolve_circular_include()
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), make_lang(vec!["CppScript".to_string()], vec![]));
    config.languages.insert("CppScript".to_string(), make_lang(vec!["Rust++".to_string()], vec![]));

    let err = resolve_language_files("Rust++", &config).unwrap_err();
    assert!(err.to_string().contains("Circular include") == true);
}

#[test]
fn test_resolve_include_not_found()
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), make_lang(vec!["nonexistent".to_string()], vec![]));

    let err = resolve_language_files("Rust++", &config).unwrap_err();
    assert!(err.to_string().contains("not found in shared or languages") == true);
}

#[test]
fn test_resolve_include_not_found_no_shared_section()
{
    let mut config = minimal_config();
    config.shared = HashMap::new();
    config.languages.insert("Rust++".to_string(), make_lang(vec!["missing".to_string()], vec![]));

    let err = resolve_language_files("Rust++", &config).unwrap_err();
    assert!(err.to_string().contains("not found in shared or languages") == true);
}

// -- resolve_language_files: duplicate target detection --

#[test]
fn test_resolve_duplicate_disk_target_rejected()
{
    let mut config = minimal_config();
    let mut shared = HashMap::new();
    shared.insert("group".to_string(), make_shared(vec![make_mapping("a.ini", "$workspace/.editorconfig")]));
    config.shared = shared;

    config.languages.insert("Rust++".to_string(), make_lang(vec!["group".to_string()], vec![make_mapping("b.ini", "$workspace/.editorconfig")]));

    let err = resolve_language_files("Rust++", &config).unwrap_err();
    assert!(err.to_string().contains("Duplicate target") == true);
    assert!(err.to_string().contains(".editorconfig") == true);
}

#[test]
fn test_resolve_multiple_instructions_targets_allowed() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.languages.insert(
        "Rust++".to_string(),
        make_lang(vec![], vec![make_mapping("coding.md", "$instructions"), make_mapping("build.md", "$instructions"), make_mapping("extra.md", "$instructions")])
    );

    let files = resolve_language_files("Rust++", &config)?;
    assert_eq!(files.len(), 3);
    Ok(())
}

#[test]
fn test_resolve_duplicate_instructions_from_include_allowed() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    let mut shared = HashMap::new();
    shared.insert("group".to_string(), make_shared(vec![make_mapping("shared.md", "$instructions")]));
    config.shared = shared;

    config.languages.insert("Rust++".to_string(), make_lang(vec!["group".to_string()], vec![make_mapping("own.md", "$instructions")]));

    let files = resolve_language_files("Rust++", &config)?;
    assert_eq!(files.len(), 2);
    Ok(())
}

#[test]
fn test_resolve_diamond_include_dedupes_identical_entries() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.shared.insert("group".to_string(), SharedConfig {
        files:  vec![make_mapping("a.ini", "$workspace/.editorconfig"), make_mapping("shared.md", "$instructions")],
        skills: vec![SkillDefinition { source: "skills/group-skill".to_string(), target: None }]
    });
    config.languages.insert("Rust++".to_string(), make_lang(vec!["group".to_string()], vec![make_mapping("rpp.md", "$instructions")]));
    config.languages.insert("CppScript".to_string(), make_lang(vec!["group".to_string(), "Rust++".to_string()], vec![]));

    let files = resolve_language_files("CppScript", &config)?;
    let sources: Vec<&str> = files.iter().map(|f| f.source.as_str()).collect();
    assert_eq!(sources, vec!["a.ini", "shared.md", "rpp.md"]);

    let skills = resolve_language_skills("CppScript", &config)?;
    assert_eq!(skills.len(), 1);
    Ok(())
}

#[test]
fn test_resolve_language_included_twice_is_not_circular() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), LanguageConfig {
        includes: vec![],
        files:    vec![make_mapping("rpp.md", "$instructions")],
        skills:   vec![SkillDefinition { source: "skills/rpp-skill".to_string(), target: None }]
    });
    config.languages.insert("CppScript".to_string(), make_lang(vec!["Rust++".to_string(), "Rust++".to_string()], vec![]));

    assert_eq!(resolve_language_files("CppScript", &config)?.len(), 1);
    assert_eq!(resolve_language_skills("CppScript", &config)?.len(), 1);
    Ok(())
}

// -- skill source conflicts --

fn skill(source: &str) -> SkillDefinition
{
    SkillDefinition { source: source.to_string(), target: None }
}

#[test]
fn test_skill_source_conflicts_same_source_accepted() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.skills = vec![skill("skills/review")];
    config.languages.insert("Rust++".to_string(), LanguageConfig { includes: vec![], files: vec![], skills: vec![skill("skills/review")] });
    config.agents.insert("bogus".to_string(), AgentConfig { skills: vec![skill("skills/review")], ..Default::default() });

    assert!(skill_source_conflicts(&config).is_empty() == true);
    require_unique_skill_sources(&config)
}

#[test]
fn test_skill_source_conflicts_different_shared_sources_rejected()
{
    let mut config = minimal_config();
    config.skills = vec![skill("skills/review")];
    config.languages.insert("Rust++".to_string(), LanguageConfig { includes: vec![], files: vec![], skills: vec![skill("other/review")] });

    let conflicts = skill_source_conflicts(&config);
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].name, "review");
    assert!(conflicts[0].agent_variants == false);
    let err = require_unique_skill_sources(&config).unwrap_err().to_string();
    assert!(err.contains("other/review") == true && err.contains("languages.Rust++") == true);
}

#[test]
fn test_skill_source_conflicts_agent_variant_is_not_an_error() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.skills = vec![skill("skills/init")];
    config.agents.insert("bogus".to_string(), AgentConfig { skills: vec![skill("bogus/init")], ..Default::default() });

    let conflicts = skill_source_conflicts(&config);
    assert_eq!(conflicts.len(), 1);
    assert!(conflicts[0].agent_variants == true);
    require_unique_skill_sources(&config)
}

// -- BillOfMaterials --

#[test]
fn test_bom_new_is_empty()
{
    let bom = BillOfMaterials::new();
    assert!(bom.get_agent_names().is_empty() == true);
}

#[test]
fn test_bom_default_is_empty()
{
    let bom = BillOfMaterials::default();
    assert!(bom.get_agent_names().is_empty() == true);
}

#[test]
fn test_bom_has_agent()
{
    let mut bom = BillOfMaterials::new();
    bom.agent_files.insert("bogus".to_string(), vec![PathBuf::from("./.bogus/instructions.md")]);

    assert!(bom.has_agent("bogus") == true);
    assert!(bom.has_agent("fake") == false);
}

#[test]
fn test_bom_get_agent_files() -> anyhow::Result<()>
{
    let mut bom = BillOfMaterials::new();
    bom.agent_files.insert("bogus".to_string(), vec![PathBuf::from("./.bogus/instructions.md")]);

    assert!(bom.get_agent_files("bogus").is_some() == true);
    assert_eq!(bom.get_agent_files("bogus").ok_or_else(|| anyhow::anyhow!("missing bogus agent files"))?.len(), 1);
    assert!(bom.get_agent_files("unknown").is_none() == true);
    Ok(())
}

#[test]
fn test_bom_get_agent_names()
{
    let mut bom = BillOfMaterials::new();
    bom.agent_files.insert("a".to_string(), vec![PathBuf::from("a")]);
    bom.agent_files.insert("b".to_string(), vec![PathBuf::from("b")]);

    let mut names = bom.get_agent_names();
    names.sort();
    assert_eq!(names, vec!["a", "b"]);
}

// -- BillOfMaterials::resolve_workspace_path --

#[test]
fn test_resolve_workspace_path_instructions()
{
    assert!(BillOfMaterials::resolve_workspace_path("$instructions").is_none() == true);
}

#[test]
fn test_resolve_workspace_path_workspace() -> anyhow::Result<()>
{
    let result = BillOfMaterials::resolve_workspace_path("$workspace/.bogus/instructions.md");
    assert_eq!(result.ok_or_else(|| anyhow::anyhow!("expected workspace path"))?, PathBuf::from("./.bogus/instructions.md"));
    Ok(())
}

#[test]
fn test_resolve_workspace_path_no_placeholder() -> anyhow::Result<()>
{
    let result = BillOfMaterials::resolve_workspace_path("relative/path.md");
    assert_eq!(result.ok_or_else(|| anyhow::anyhow!("expected relative path"))?, PathBuf::from("relative/path.md"));
    Ok(())
}

// -- BillOfMaterials::from_template_config --

#[test]
fn test_bom_from_template_config_collects_agent_targets()
{
    let config: TemplateConfig =
        serde_yaml::from_str("version: 5\nagents:\n  fake:\n    instructions:\n      - source: a.md\n        target: $workspace/FAKE.md\nlanguages: {}\n").unwrap();
    let bom = BillOfMaterials::from_template_config(&config);
    assert!(bom.has_agent("fake") == true);
    assert_eq!(bom.get_agent_files("fake").map(<[PathBuf]>::len), Some(1));
}

// -- BillOfMaterials::from_template_config --

#[test]
fn test_bom_from_template_config_with_agents() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let config_path = dir.path().join("templates.yml");

    let yaml = r#"
languages: {}
agents:
  bogus:
    instructions:
      - source: bogus/instructions.md
        target: '$workspace/.bogus/instructions.md'
    prompts:
      - source: bogus/commands/init.md
        target: '$workspace/.bogus/commands/init.md'
  fake:
    instructions:
      - source: fake/hint.md
        target: '$instructions'
"#;
    std::fs::write(&config_path, yaml)?;

    let bom = BillOfMaterials::from_template_config(&serde_yaml::from_str(&std::fs::read_to_string(&config_path)?)?);
    assert!(bom.has_agent("bogus") == true);
    assert_eq!(bom.get_agent_files("bogus").ok_or_else(|| anyhow::anyhow!("missing bogus agent files"))?.len(), 2);
    assert!(bom.has_agent("fake") == false, "an agent whose only instruction is an AGENTS.md fragment has no files");
    Ok(())
}

#[test]
fn test_bom_from_template_config_no_agents() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let config_path = dir.path().join("templates.yml");

    let yaml = "languages: {}";
    std::fs::write(&config_path, yaml)?;

    let bom = BillOfMaterials::from_template_config(&serde_yaml::from_str(&std::fs::read_to_string(&config_path)?)?);
    assert!(bom.get_agent_names().is_empty() == true);
    Ok(())
}

#[test]
fn test_bom_from_template_config_agent_with_skills() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let config_path = dir.path().join("templates.yml");

    let yaml = r#"
languages: {}
agents:
  bogus:
    instructions:
      - source: bogus/instructions.md
        target: '$workspace/.bogus/instructions.md'
    skills:
      - source: 'https://github.com/user/bogus-skills/tree/main/create-rule'
"#;
    std::fs::write(&config_path, yaml)?;

    let bom = BillOfMaterials::from_template_config(&serde_yaml::from_str(&std::fs::read_to_string(&config_path)?)?);
    assert!(bom.has_agent("bogus") == true);
    // Skills are SkillDefinition (no target), so only instructions contribute to BoM
    assert_eq!(bom.get_agent_files("bogus").ok_or_else(|| anyhow::anyhow!("missing bogus agent files"))?.len(), 1);
    Ok(())
}

#[test]
fn test_full_template_config_parse() -> anyhow::Result<()>
{
    let yaml = r#"
version: 5
main:
  source: AGENTS.md
  target: '$workspace/AGENTS.md'
agents:
  bogus:
    instructions:
      - source: bogus/instructions.md
        target: '$workspace/.bogus/instructions.md'
    skills:
      - source: 'https://github.com/user/bogus-skills/tree/main/skill-a'
    directories:
      - target: '$workspace/.bogus/plans'
shared:
  shared-build:
    files:
      - source: shared-build.md
        target: '$instructions'
    skills:
      - source: 'https://github.com/user/shared-skills/tree/main/shared-skill'
languages:
  CppScript:
    includes: [shared-build]
    files:
      - source: cppscript.md
        target: '$instructions'
  Rust++:
    files:
      - source: rpp.md
        target: '$instructions'
    skills:
      - source: 'https://github.com/user/rpp-skills/tree/main/rpp-analyzer'
integration:
  git:
    files:
      - source: git.md
        target: '$instructions'
principles:
  - source: core.md
    target: '$instructions'
mission:
  - source: mission.md
    target: '$instructions'
skills:
  - source: 'https://github.com/user/repo/tree/main/skills/my-skill'
"#;
    let config: TemplateConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.version, 5);
    assert!(config.main.is_some() == true);
    assert_eq!(config.main.as_ref().ok_or_else(|| anyhow::anyhow!("missing main config"))?.source, "AGENTS.md");
    assert!(config.agents.is_empty() == false);
    let bogus_config = config.agents.get("bogus").ok_or_else(|| anyhow::anyhow!("missing bogus config"))?;
    assert_eq!(bogus_config.skills.len(), 1);
    assert_eq!(bogus_config.directories.len(), 1);
    assert!(config.shared.is_empty() == false);
    let shared_build = config.shared.get("shared-build").ok_or_else(|| anyhow::anyhow!("missing shared group"))?;
    assert_eq!(shared_build.files.len(), 1);
    assert_eq!(shared_build.skills.len(), 1);
    assert_eq!(shared_build.skills[0].derive_name(), "shared-skill");
    assert_eq!(config.languages.len(), 2);
    assert!(config.languages.get("CppScript").ok_or_else(|| anyhow::anyhow!("missing CppScript language"))?.includes.is_empty() == false);
    assert!(config.languages.get("CppScript").ok_or_else(|| anyhow::anyhow!("missing CppScript language"))?.skills.is_empty() == true);
    assert!(config.languages.get("Rust++").ok_or_else(|| anyhow::anyhow!("missing Rust++ language"))?.includes.is_empty() == true);
    assert_eq!(config.languages.get("Rust++").ok_or_else(|| anyhow::anyhow!("missing Rust++ language"))?.skills.len(), 1);
    assert!(config.integration.is_empty() == false);
    assert!(config.principles.is_empty() == false);
    assert!(config.mission.is_empty() == false);
    assert!(config.skills.is_empty() == false);
    assert_eq!(config.skills[0].derive_name(), "my-skill");
    Ok(())
}

// -- LanguageConfig skills serde --

#[test]
fn test_language_config_skills_defaults_empty() -> anyhow::Result<()>
{
    let yaml = "files:\n  - source: a.md\n    target: '$instructions'";
    let config: LanguageConfig = serde_yaml::from_str(yaml)?;
    assert!(config.skills.is_empty() == true);
    Ok(())
}

#[test]
fn test_language_config_with_skills() -> anyhow::Result<()>
{
    let yaml = r#"
files:
  - source: rpp.md
    target: '$instructions'
skills:
  - source: 'https://github.com/user/rpp-skills/tree/main/rpp-analyzer'
"#;
    let config: LanguageConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.skills.len(), 1);
    assert_eq!(config.skills[0].derive_name(), "rpp-analyzer");
    Ok(())
}

// -- AgentConfig skills serde --

#[test]
fn test_agent_config_skills_as_skill_definition() -> anyhow::Result<()>
{
    let yaml = r#"
instructions:
  - source: bogus/instructions.md
    target: '$workspace/.bogus/instructions.md'
skills:
  - source: 'https://github.com/user/bogus-skills/tree/main/create-rule'
"#;
    let config: AgentConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.skills.len(), 1);
    assert_eq!(config.skills[0].derive_name(), "create-rule");
    assert_eq!(config.instructions.len(), 1);
    Ok(())
}

// -- DirectoryEntry serde --

#[test]
fn test_directory_entry_basic() -> anyhow::Result<()>
{
    let yaml = "target: '$workspace/.bogus/plans'";
    let entry: DirectoryEntry = serde_yaml::from_str(yaml)?;
    assert_eq!(entry.target, "$workspace/.bogus/plans");
    Ok(())
}

// -- AgentConfig directories serde --

#[test]
fn test_agent_config_directories_defaults_empty() -> anyhow::Result<()>
{
    let yaml = "instructions:\n  - source: bogus/instructions.md\n    target: '$workspace/.bogus/instructions.md'";
    let config: AgentConfig = serde_yaml::from_str(yaml)?;
    assert!(config.directories.is_empty() == true);
    Ok(())
}

#[test]
fn test_agent_config_with_directories() -> anyhow::Result<()>
{
    let yaml = r#"
instructions:
  - source: bogus/instructions.md
    target: '$workspace/.bogus/instructions.md'
directories:
  - target: '$workspace/.bogus/plans'
"#;
    let config: AgentConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.directories.len(), 1);
    assert_eq!(config.directories[0].target, "$workspace/.bogus/plans");
    Ok(())
}

// -- SharedConfig serde --

#[test]
fn test_shared_config_files_only() -> anyhow::Result<()>
{
    let yaml = r#"
files:
  - source: shared-build.md
    target: '$instructions'
"#;
    let config: SharedConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.files.len(), 1);
    assert!(config.skills.is_empty() == true);
    Ok(())
}

#[test]
fn test_shared_config_with_skills() -> anyhow::Result<()>
{
    let yaml = r#"
files:
  - source: shared-build.md
    target: '$instructions'
skills:
  - source: 'https://github.com/user/shared-skills/tree/main/shared-skill'
"#;
    let config: SharedConfig = serde_yaml::from_str(yaml)?;
    assert_eq!(config.files.len(), 1);
    assert_eq!(config.skills.len(), 1);
    assert_eq!(config.skills[0].derive_name(), "shared-skill");
    Ok(())
}

#[test]
fn test_shared_config_empty_files() -> anyhow::Result<()>
{
    let yaml = r#"
files: []
skills:
  - source: 'https://github.com/user/repo/tree/main/only-skill'
"#;
    let config: SharedConfig = serde_yaml::from_str(yaml)?;
    assert!(config.files.is_empty() == true);
    assert_eq!(config.skills.len(), 1);
    Ok(())
}

// -- resolve_language_skills --

#[test]
fn test_resolve_language_skills_own_only() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), LanguageConfig {
        includes: vec![],
        files:    vec![make_mapping("rpp.md", "$instructions")],
        skills:   vec![SkillDefinition { source: "https://example.com/rpp-skill".to_string(), target: None }]
    });

    let skills = resolve_language_skills("Rust++", &config)?;
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].derive_name(), "rpp-skill");
    Ok(())
}

#[test]
fn test_resolve_language_skills_from_shared() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.shared.insert("shared-build".to_string(), SharedConfig {
        files:  vec![make_mapping("shared-build.md", "$instructions")],
        skills: vec![SkillDefinition { source: "https://example.com/shared-skill".to_string(), target: None }]
    });
    config.languages.insert("Rust++".to_string(), make_lang(vec!["shared-build".to_string()], vec![make_mapping("rpp.md", "$instructions")]));

    let skills = resolve_language_skills("Rust++", &config)?;
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].derive_name(), "shared-skill");
    Ok(())
}

#[test]
fn test_resolve_language_skills_shared_plus_own() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.shared.insert("shared-build".to_string(), SharedConfig {
        files:  vec![make_mapping("shared-build.md", "$instructions")],
        skills: vec![SkillDefinition { source: "https://example.com/shared-skill".to_string(), target: None }]
    });
    config.languages.insert("Rust++".to_string(), LanguageConfig {
        includes: vec!["shared-build".to_string()],
        files:    vec![make_mapping("rpp.md", "$instructions")],
        skills:   vec![SkillDefinition { source: "https://example.com/rpp-skill".to_string(), target: None }]
    });

    let skills = resolve_language_skills("Rust++", &config)?;
    assert_eq!(skills.len(), 2);
    assert_eq!(skills[0].derive_name(), "shared-skill");
    assert_eq!(skills[1].derive_name(), "rpp-skill");
    Ok(())
}

#[test]
fn test_resolve_language_skills_inherit_from_language() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), LanguageConfig {
        includes: vec![],
        files:    vec![make_mapping("rpp.md", "$instructions")],
        skills:   vec![SkillDefinition { source: "https://example.com/rpp-skill".to_string(), target: None }]
    });
    config.languages.insert("CppScript".to_string(), LanguageConfig {
        includes: vec!["Rust++".to_string()],
        files:    vec![make_mapping("cppscript.md", "$instructions")],
        skills:   vec![SkillDefinition { source: "https://example.com/cppscript-skill".to_string(), target: None }]
    });

    let skills = resolve_language_skills("CppScript", &config)?;
    assert_eq!(skills.len(), 2);
    assert_eq!(skills[0].derive_name(), "rpp-skill");
    assert_eq!(skills[1].derive_name(), "cppscript-skill");
    Ok(())
}

#[test]
fn test_resolve_language_skills_language_inherit_preserves_order() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), LanguageConfig {
        includes: vec![],
        files:    vec![],
        skills:   vec![SkillDefinition { source: "https://example.com/rpp-skill".to_string(), target: None }]
    });
    config.languages.insert("CppScript".to_string(), LanguageConfig {
        includes: vec!["Rust++".to_string()],
        files:    vec![],
        skills:   vec![SkillDefinition { source: "https://example.com/cppscript-skill".to_string(), target: None }]
    });

    let skills = resolve_language_skills("CppScript", &config)?;
    assert_eq!(skills.len(), 2);
    assert_eq!(skills[0].derive_name(), "rpp-skill");
    assert_eq!(skills[1].derive_name(), "cppscript-skill");
    Ok(())
}

#[test]
fn test_resolve_language_skills_cycle_detection()
{
    let mut config = minimal_config();
    config.languages.insert("Rust++".to_string(), LanguageConfig { includes: vec!["CppScript".to_string()], files: vec![], skills: vec![] });
    config.languages.insert("CppScript".to_string(), LanguageConfig { includes: vec!["Rust++".to_string()], files: vec![], skills: vec![] });

    let err = resolve_language_skills("Rust++", &config).unwrap_err();
    assert!(err.to_string().contains("Circular include detected in skills") == true);
}

#[test]
fn test_resolve_language_skills_shared_no_skills() -> anyhow::Result<()>
{
    let mut config = minimal_config();
    config.shared.insert("shared-build".to_string(), make_shared(vec![make_mapping("shared-build.md", "$instructions")]));
    config.languages.insert("Rust++".to_string(), make_lang(vec!["shared-build".to_string()], vec![make_mapping("rpp.md", "$instructions")]));

    let skills = resolve_language_skills("Rust++", &config)?;
    assert!(skills.is_empty() == true);
    Ok(())
}

#[test]
fn test_resolve_language_skills_not_found()
{
    let config = minimal_config();
    let err = resolve_language_skills("nonexistent", &config).unwrap_err();
    assert!(err.to_string().contains("not found in templates.yml") == true);
}

#[test]
fn test_skill_source_conflicts_orders_shared_groups_by_name()
{
    let mut config = minimal_config();
    config.shared.insert("zeta".to_string(), SharedConfig { files: vec![], skills: vec![skill("zeta/review")] });
    config.shared.insert("alpha".to_string(), SharedConfig { files: vec![], skills: vec![skill("alpha/review")] });

    let conflicts = skill_source_conflicts(&config);
    assert_eq!(conflicts.len(), 1);
    let err = require_unique_skill_sources(&config).unwrap_err().to_string();
    let alpha = err.find("shared.alpha").expect("alpha is listed");
    let zeta = err.find("shared.zeta").expect("zeta is listed");
    assert!(alpha < zeta, "shared groups are reported in name order: {}", err);
}

#[test]
fn test_templates_yml_rejects_unknown_keys_everywhere()
{
    // SPEC-04: `skill:` for `skills:` used to drop the skills silently.
    let parse = |yaml: &str| serde_yaml::from_str::<TemplateConfig>(yaml).map_err(|e| e.to_string());
    assert!(parse("version: 5\nskill:\n  - source: skills/x\n").is_err_and(|e| e.contains("unknown field `skill`")) == true);
    assert!(parse("version: 5\nlanguages:\n  Rust++:\n    skill: []\n").is_err() == true);
    assert!(parse("version: 5\nagents:\n  bogus:\n    prompt:\n      - source: a\n        target: b\n").is_err_and(|e| e.contains("unknown field `prompt`")) == true);
    assert!(parse("version: 5\nagents:\n  bogus:\n    skills:\n      - source: a\n        name: x\n").is_err() == true);
    assert!(parse("version: 5\nagents:\n  bogus:\n    prompts:\n      - source: a\n        target: b\n").is_ok() == true);
}

#[test]
fn test_name_conflicts_reports_ambiguous_and_reserved_names() -> anyhow::Result<()>
{
    let config: TemplateConfig =
        serde_yaml::from_str("version: 5\nshared:\n  cmake: {}\nlanguages:\n  cmake: {}\n  none: {}\n  Rust++: {}\nagents:\n  all: {}\n  bogus: {}\n")?;
    assert_eq!(name_conflicts(&config), vec![
        "'all' is reserved and cannot name a language or agent".to_string(),
        "'cmake' is both a shared group and a language; an include cannot tell them apart".to_string(),
        "'none' is reserved and cannot name a language or agent".to_string()
    ]);
    assert!(require_unambiguous_names(&config).is_err_and(|e| e.to_string().starts_with("templates.yml has ambiguous names:")) == true);
    assert!(require_unambiguous_names(&TemplateConfig::default()).is_ok() == true);
    Ok(())
}
