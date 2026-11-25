use tempfile::TempDir;

use super::*;

const SHIPPED_TEMPLATES: &str = "version: 5\nagents:\n  bogus: {}\nlanguages: {}\n";
const SHIPPED_DEFAULTS: &str = "version: 1\nagents:\n  - name: bogus\n    markers: [.bogus]\n    prompt_dir: $workspace/.bogus/prompts\n    skill_dir: \
                                $workspace/.bogus/skills\n    reads_cross_client_skills: true\n";
const FAKE_OVERLAY: &str = "markers: [.fake]\nprompt_dir: $workspace/.fake/prompts\nskill_dir: $workspace/.fake/skills\nreads_cross_client_skills: \
                            false\ninstructions:\n  - source: instructions.md\n    target: $workspace/FAKE.md\nskills:\n  - source: skills/helper/\n";

fn shipped_cache() -> TempDir
{
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("templates.yml"), SHIPPED_TEMPLATES).unwrap();
    fs::write(dir.path().join("agent-defaults.yml"), SHIPPED_DEFAULTS).unwrap();
    dir
}

fn write_overlay(root: &Path, name: &str, content: &str)
{
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(AGENT_OVERLAY_FILE), content).unwrap();
}

fn parse(content: &str, scope: ConfigScope) -> Result<(AgentDefaultsEntry, AgentConfig)>
{
    parse_overlay(content, "fake", Path::new("/tmp/overlay/fake"), scope)
}

#[test]
fn test_load_effective_catalogs_no_overlays_returns_shipped()
{
    let cache = shipped_cache();
    let ws = TempDir::new().unwrap();
    let catalogs = load_effective_catalogs_from(cache.path(), None, &ws.path().join(".slopctl/agents"), &[], false, Vec::new()).unwrap();
    assert_eq!(catalogs.agents.agents.len(), 1);
    assert_eq!(catalogs.templates.agents.len(), 1);
    assert!(catalogs.overlays.is_empty() == true);
}

#[test]
fn test_load_effective_catalogs_global_overlay_adds_agent()
{
    let cache = shipped_cache();
    let global = TempDir::new().unwrap();
    let ws = TempDir::new().unwrap();
    write_overlay(global.path(), "fake", FAKE_OVERLAY);
    let catalogs = load_effective_catalogs_from(cache.path(), Some(global.path()), &ws.path().join("agents"), &[], false, Vec::new()).unwrap();
    assert!(catalogs.templates.agents.contains_key("fake") == true);
    assert!(catalogs.in_defaults("fake") == true);
    assert_eq!(catalogs.overlay("fake").unwrap().scope, ConfigScope::Global);
}

#[test]
fn test_load_effective_catalogs_workspace_overlay_adds_agent()
{
    let cache = shipped_cache();
    let ws = TempDir::new().unwrap();
    let root = ws.path().join("agents");
    write_overlay(&root, "fake", FAKE_OVERLAY);
    let catalogs = load_effective_catalogs_from(cache.path(), None, &root, &[], false, Vec::new()).unwrap();
    assert_eq!(catalogs.overlay("fake").unwrap().scope, ConfigScope::Workspace);
    assert!(catalogs.require_known_agent("fake").is_ok() == true);
}

#[test]
fn test_load_effective_catalogs_workspace_overlay_shadows_global()
{
    let cache = shipped_cache();
    let global = TempDir::new().unwrap();
    let ws = TempDir::new().unwrap();
    write_overlay(global.path(), "fake", FAKE_OVERLAY);
    write_overlay(ws.path(), "fake", &FAKE_OVERLAY.replace("FAKE.md", "WS.md"));
    let catalogs = load_effective_catalogs_from(cache.path(), Some(global.path()), ws.path(), &[], false, Vec::new()).unwrap();
    assert_eq!(catalogs.overlays.len(), 1);
    assert_eq!(catalogs.overlays[0].scope, ConfigScope::Workspace);
    assert!(catalogs.templates.agents["fake"].instructions[0].target.ends_with("WS.md") == true);
}

#[test]
fn test_load_effective_catalogs_overlay_clashes_with_shipped_errors()
{
    let cache = shipped_cache();
    let ws = TempDir::new().unwrap();
    write_overlay(ws.path(), "bogus", FAKE_OVERLAY);
    let err = load_effective_catalogs_from(cache.path(), None, ws.path(), &[], false, Vec::new()).unwrap_err().to_string();
    assert!(err.contains("add-only") == true);
}

#[test]
fn test_load_effective_catalogs_conflicting_skill_sources_strict_only()
{
    let cache = shipped_cache();
    let ws = TempDir::new().unwrap();
    fs::write(
        cache.path().join("templates.yml"),
        "version: 5\nagents:\n  bogus: {}\nlanguages:\n  Rust++:\n    skills:\n      - source: skills/review\nskills:\n  - source: other/review\n"
    )
    .unwrap();
    let err = load_effective_catalogs_from(cache.path(), None, ws.path(), &[], false, Vec::new()).unwrap_err().to_string();
    assert!(err.contains("skill 'review'") == true);
    assert!(load_effective_catalogs_from(cache.path(), None, ws.path(), &[], true, Vec::new()).is_ok() == true);
}

#[test]
fn test_load_effective_catalogs_lenient_missing_files_yield_empty()
{
    let dir = TempDir::new().unwrap();
    let ws = TempDir::new().unwrap();
    assert!(load_effective_catalogs_from(dir.path(), None, ws.path(), &[], false, Vec::new()).is_err() == true);
    let catalogs = load_effective_catalogs_from(dir.path(), None, ws.path(), &[], true, Vec::new()).unwrap();
    assert!(catalogs.templates.agents.is_empty() == true);
    assert!(catalogs.agents.agents.is_empty() == true);
}

#[test]
fn test_load_overlay_root_absent_dir_returns_empty()
{
    let ws = TempDir::new().unwrap();
    assert!(load_overlay_root(&ws.path().join("missing"), ConfigScope::Workspace).unwrap().is_empty() == true);
}

#[test]
fn test_load_overlay_root_missing_agent_yml_errors()
{
    let ws = TempDir::new().unwrap();
    fs::create_dir_all(ws.path().join("fake")).unwrap();
    assert!(load_overlay_root(ws.path(), ConfigScope::Workspace).is_err() == true);
}

#[test]
fn test_parse_overlay_missing_name_uses_directory_name()
{
    let (defaults, _) = parse(FAKE_OVERLAY, ConfigScope::Workspace).unwrap();
    assert_eq!(defaults.name, "fake");
}

#[test]
fn test_parse_overlay_name_mismatch_errors()
{
    assert!(parse(&format!("name: other\n{}", FAKE_OVERLAY), ConfigScope::Workspace).is_err() == true);
}

#[test]
fn test_parse_overlay_unknown_key_errors()
{
    let err = parse(&format!("{}skils: []\n", FAKE_OVERLAY), ConfigScope::Workspace).unwrap_err().to_string();
    assert!(err.contains("skils") == true);
}

#[test]
fn test_parse_overlay_missing_markers_errors()
{
    let content = FAKE_OVERLAY.replace("markers: [.fake]\n", "");
    assert!(parse(&content, ConfigScope::Workspace).is_err() == true);
}

#[test]
fn test_parse_overlay_invalid_skill_dir_placeholder_errors()
{
    let content = FAKE_OVERLAY.replace("$workspace/.fake/skills", "/etc/skills");
    assert!(parse(&content, ConfigScope::Global).is_err() == true);
}

#[test]
fn test_parse_overlay_url_source_errors()
{
    let content = FAKE_OVERLAY.replace("skills/helper/", "https://example.com/skill");
    assert!(parse(&content, ConfigScope::Workspace).is_err() == true);
}

#[test]
fn test_parse_overlay_parent_dir_source_errors()
{
    let content = FAKE_OVERLAY.replace("instructions.md", "../secret.md");
    assert!(parse(&content, ConfigScope::Workspace).is_err() == true);
}

#[test]
fn test_parse_overlay_absolute_source_errors()
{
    let content = FAKE_OVERLAY.replace("instructions.md", "/etc/passwd");
    assert!(parse(&content, ConfigScope::Workspace).is_err() == true);
}

#[test]
fn test_parse_overlay_relative_sources_rebased_absolute()
{
    let (_, config) = parse(FAKE_OVERLAY, ConfigScope::Workspace).unwrap();
    let source = Path::new(&config.instructions[0].source);
    assert!(source.is_absolute() == true);
    assert!(source.ends_with("fake/instructions.md") == true);
}

#[test]
fn test_parse_overlay_skill_trailing_separator_derives_name()
{
    let (_, config) = parse(FAKE_OVERLAY, ConfigScope::Workspace).unwrap();
    assert_eq!(config.skills[0].derive_name(), "helper");
}

#[test]
fn test_parse_workspace_overlay_userprofile_target_errors()
{
    let content = FAKE_OVERLAY.replace("$workspace/FAKE.md", "$userprofile/FAKE.md");
    assert!(parse(&content, ConfigScope::Workspace).is_err() == true);
    assert!(parse(&content, ConfigScope::Global).is_ok() == true);
}

#[test]
fn test_agent_label_marks_overlay_origin()
{
    let cache = shipped_cache();
    let ws = TempDir::new().unwrap();
    write_overlay(ws.path(), "fake", FAKE_OVERLAY);
    let catalogs = load_effective_catalogs_from(cache.path(), None, ws.path(), &[], false, Vec::new()).unwrap();
    assert_eq!(catalogs.agent_label("bogus"), "bogus");
    assert_eq!(catalogs.agent_label("fake"), "fake (overlay: workspace)");
}

#[test]
fn test_require_known_agent_unknown_lists_overlay_names()
{
    let cache = shipped_cache();
    let ws = TempDir::new().unwrap();
    write_overlay(ws.path(), "fake", FAKE_OVERLAY);
    let catalogs = load_effective_catalogs_from(cache.path(), None, ws.path(), &[], false, Vec::new()).unwrap();
    let err = catalogs.require_known_agent("nope").unwrap_err().to_string();
    assert!(err.contains("bogus, fake") == true);
}

#[test]
fn test_require_agent_consistent_templates_only_errors()
{
    let cache = shipped_cache();
    let mut catalogs = load_effective_catalogs_from(cache.path(), None, Path::new("/nonexistent"), &[], false, Vec::new()).unwrap();
    catalogs.templates.agents.insert("fake".to_string(), AgentConfig::default());
    let err = catalogs.require_agent_consistent("fake").unwrap_err().to_string();
    assert!(err.contains("agents --update") == true);
    assert!(catalogs.require_known_agent("fake").is_err() == true);
}

#[test]
fn test_require_agent_consistent_defaults_only_errors()
{
    let cache = shipped_cache();
    let mut catalogs = load_effective_catalogs_from(cache.path(), None, Path::new("/nonexistent"), &[], false, Vec::new()).unwrap();
    catalogs.templates.agents.clear();
    assert!(catalogs.require_agent_consistent("bogus").is_err() == true);
}

#[test]
fn test_require_agent_consistent_unknown_ok()
{
    let cache = shipped_cache();
    let catalogs = load_effective_catalogs_from(cache.path(), None, Path::new("/nonexistent"), &[], false, Vec::new()).unwrap();
    assert!(catalogs.require_agent_consistent("nope").is_ok() == true);
}

#[test]
fn test_catalog_mismatches_reports_both_directions()
{
    let cache = shipped_cache();
    let mut catalogs = load_effective_catalogs_from(cache.path(), None, Path::new("/nonexistent"), &[], false, Vec::new()).unwrap();
    catalogs.templates.agents.insert("fake".to_string(), AgentConfig::default());
    catalogs.agents.agents.push(AgentDefaultsEntry {
        name:                      "extra".to_string(),
        markers:                   vec![".extra".to_string()],
        prompt_dir:                "$workspace/.extra".to_string(),
        skill_dir:                 "$workspace/.extra".to_string(),
        userprofile_skill_dir:     None,
        reads_cross_client_skills: true
    });
    let mismatches = catalogs.catalog_mismatches();
    assert_eq!(mismatches.len(), 2);
    assert!(mismatches[0].contains("'fake'") == true);
    assert!(mismatches[1].contains("'extra'") == true);
}

#[test]
fn test_load_effective_catalogs_reads_overlays_from_the_global_config_dir() -> Result<()>
{
    let cache = shipped_cache();
    let global = TempDir::new()?;
    let ws = TempDir::new()?;
    write_overlay(&global.path().join(AGENT_OVERLAY_DIR), "fake", FAKE_OVERLAY);

    let with_global = load_effective_catalogs(cache.path(), Some(global.path()), ws.path())?;
    assert_eq!(with_global.overlay("fake").map(|overlay| overlay.scope), Some(ConfigScope::Global));

    let lenient = load_effective_catalogs_lenient(cache.path(), Some(global.path()), ws.path())?;
    assert!(lenient.overlay("fake").is_some() == true, "the lenient loader reads the same global overlays");

    let without_global = load_effective_catalogs(cache.path(), None, ws.path())?;
    assert!(without_global.overlay("fake").is_none() == true, "no global config dir means no global overlays");
    Ok(())
}

#[test]
fn test_configured_layers_reads_global_and_workspace_config() -> Result<()>
{
    let global = TempDir::new()?;
    let ws = TempDir::new()?;
    let mut global_config = crate::config::Config::default();
    global_config.set("templates.layers.fake-layer.uri", "/tmp/fake-layer")?;
    global_config.save_global(global.path())?;
    let mut workspace_config = crate::config::Config::default();
    workspace_config.set("templates.layers.bogus-layer.uri", "/tmp/bogus-layer")?;
    workspace_config.save_workspace(ws.path())?;

    let layers = configured_layers(Some(global.path()), ws.path())?;
    let ids: Vec<(&str, ConfigScope)> = layers.iter().map(|(spec, scope)| (spec.id.as_str(), *scope)).collect();
    assert_eq!(ids, vec![("fake-layer", ConfigScope::Global), ("bogus-layer", ConfigScope::Workspace)], "global layers come first");

    let workspace_only = configured_layers(None, ws.path())?;
    assert_eq!(workspace_only.len(), 1, "without a global config dir only workspace layers apply");
    Ok(())
}

#[test]
fn test_loaders_handle_an_invalid_workspace_config() -> Result<()>
{
    let cache = shipped_cache();
    let ws = TempDir::new()?;
    fs::create_dir_all(ws.path().join(".slopctl"))?;
    fs::write(ws.path().join(".slopctl/config.yml"), "templates: [broken")?;

    assert!(load_effective_catalogs(cache.path(), None, ws.path()).is_err() == true, "the strict loader reports the config error");
    let lenient = load_effective_catalogs_lenient(cache.path(), None, ws.path())?;
    assert_eq!(lenient.systems.systems.len(), 1, "the lenient loader ignores layers it cannot read and keeps the baseline");
    assert_eq!(lenient.warnings.len(), 1);
    assert!(lenient.warnings[0].starts_with("Ignoring template layers: ") == true, "the skipped configuration is reported: {:?}", lenient.warnings);
    Ok(())
}

#[test]
fn test_loaders_report_broken_global_and_workspace_overlays() -> Result<()>
{
    let cache = shipped_cache();
    let global = TempDir::new()?;
    let ws = TempDir::new()?;
    write_overlay(&global.path().join(AGENT_OVERLAY_DIR), "fake", "markers: [5, [nested]]\n");
    assert!(load_effective_catalogs(cache.path(), Some(global.path()), ws.path()).is_err() == true, "a broken global overlay is reported");

    write_overlay(&ws.path().join(".slopctl/agents"), "fake", "not: a: valid: overlay\n");
    assert!(load_effective_catalogs(cache.path(), None, ws.path()).is_err() == true, "a broken workspace overlay is reported");
    Ok(())
}

#[test]
fn test_load_overlay_root_skips_plain_files() -> Result<()>
{
    let root = TempDir::new()?;
    fs::write(root.path().join("README.md"), "not an overlay")?;
    write_overlay(root.path(), "fake", FAKE_OVERLAY);

    let loaded = load_overlay_root(root.path(), ConfigScope::Global)?;
    assert_eq!(loaded.keys().cloned().collect::<Vec<_>>(), vec!["fake".to_string()]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_load_overlay_root_reports_unreadable_roots_and_files() -> Result<()>
{
    use std::os::unix::fs::PermissionsExt;
    let root = TempDir::new()?;
    write_overlay(root.path(), "fake", FAKE_OVERLAY);
    let file = root.path().join("fake").join(AGENT_OVERLAY_FILE);

    fs::set_permissions(&file, fs::Permissions::from_mode(0o000))?;
    let unreadable_file = load_overlay_root(root.path(), ConfigScope::Global);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644))?;
    assert!(unreadable_file.is_err() == true, "an agent.yml that cannot be read is reported");

    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o000))?;
    let unreadable_root = load_overlay_root(root.path(), ConfigScope::Global);
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755))?;
    assert!(unreadable_root.is_err() == true, "an overlay root that cannot be listed is reported");
    Ok(())
}

#[test]
fn test_parse_overlay_rejects_malformed_documents()
{
    assert!(parse("[]", ConfigScope::Global).is_err() == true, "an overlay must be a mapping");
    assert!(parse("name: 5\nmarkers: [.fake]\n", ConfigScope::Global).is_err_and(|e| e.to_string().contains("name must be a string")) == true);
    assert!(
        parse("markers: 5\nprompt_dir: $workspace/p\nskill_dir: $workspace/s\nreads_cross_client_skills: true\n", ConfigScope::Global).is_err() == true,
        "field types are checked"
    );
}

#[test]
fn test_parse_workspace_overlay_rejects_targets_outside_the_workspace()
{
    let base = "markers: [.fake]\nprompt_dir: $workspace/.fake/prompts\nskill_dir: $workspace/.fake/skills\nreads_cross_client_skills: true\n";
    let cases = [
        (base.replace("prompt_dir: $workspace/.fake/prompts", "prompt_dir: $userprofile/.fake/prompts"), "prompt_dir"),
        (base.replace("skill_dir: $workspace/.fake/skills", "skill_dir: $userprofile/.fake/skills"), "skill_dir"),
        (format!("{}userprofile_skill_dir: $userprofile/.fake/skills\n", base), "userprofile_skill_dir"),
        (format!("{}skills:\n  - source: skills/helper\n    target: $userprofile\n", base), "skill target"),
        (format!("{}directories:\n  - target: $userprofile/.fake\n", base), "directory target"),
        (format!("{}instructions:\n  - source: a.md\n    target: FAKE.md\n", base), "target must start with")
    ];
    for (yaml, expected) in cases
    {
        let result = parse(&yaml, ConfigScope::Workspace);
        assert!(result.is_err_and(|e| e.to_string().contains(expected)) == true, "expected '{}' for:\n{}", expected, yaml);
    }
}

#[test]
fn test_parse_overlay_reports_an_unusable_agent_directory()
{
    let result = parse_overlay(FAKE_OVERLAY, "fake", Path::new(""), ConfigScope::Global);
    assert!(result.is_err() == true, "an empty agent directory cannot be made absolute");
}
