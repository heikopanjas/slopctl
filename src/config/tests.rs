use super::*;

#[test]
fn test_config_default()
{
    let config = Config::default();
    assert!(config.templates.uri.is_none() == true);
    assert!(config.templates.fallback_uri.is_none() == true);
    assert!(config.agents.uri.is_none() == true);
    assert!(config.agents.fallback_uri.is_none() == true);
}

#[test]
fn test_config_get_set_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.uri", "https://example.com")?;
    assert_eq!(config.get("templates.uri").ok_or_else(|| anyhow::anyhow!("templates.uri not set"))?, "https://example.com");
    Ok(())
}

#[test]
fn test_config_get_set_fallback_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.fallbackUri", "https://fallback.com")?;
    assert_eq!(config.get("templates.fallbackUri").ok_or_else(|| anyhow::anyhow!("templates.fallbackUri not set"))?, "https://fallback.com");
    Ok(())
}

#[test]
fn test_config_get_set_agents_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("agents.uri", "https://example.com/agents")?;
    assert_eq!(config.get("agents.uri").ok_or_else(|| anyhow::anyhow!("agents.uri not set"))?, "https://example.com/agents");
    Ok(())
}

#[test]
fn test_config_get_set_agents_fallback_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("agents.fallbackUri", "https://fallback.com/agents")?;
    assert_eq!(config.get("agents.fallbackUri").ok_or_else(|| anyhow::anyhow!("agents.fallbackUri not set"))?, "https://fallback.com/agents");
    Ok(())
}

#[test]
fn test_config_uri_accepts_local_path() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.uri", "/local/path/to/templates")?;
    assert_eq!(config.get("templates.uri").ok_or_else(|| anyhow::anyhow!("templates.uri not set"))?, "/local/path/to/templates");
    Ok(())
}

#[test]
fn test_config_get_unknown_key()
{
    let config = Config::default();
    assert!(config.get("unknown.key").is_none() == true);
}

#[test]
fn test_config_set_unknown_key()
{
    let mut config = Config::default();
    let err = config.set("unknown.key", "value").unwrap_err();
    assert!(err.to_string().contains("Unknown config key") == true);
}

#[test]
fn test_config_unset_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.uri", "https://example.com")?;
    config.unset("templates.uri")?;
    assert!(config.get("templates.uri").is_none() == true);
    Ok(())
}

#[test]
fn test_config_unset_fallback_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.fallbackUri", "https://fallback.com")?;
    config.unset("templates.fallbackUri")?;
    assert!(config.get("templates.fallbackUri").is_none() == true);
    Ok(())
}

#[test]
fn test_config_unset_agents_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("agents.uri", "https://example.com/agents")?;
    config.unset("agents.uri")?;
    assert!(config.get("agents.uri").is_none() == true);
    Ok(())
}

#[test]
fn test_config_unset_unknown_key()
{
    let mut config = Config::default();
    let err = config.unset("unknown.key").unwrap_err();
    assert!(err.to_string().contains("Unknown config key") == true);
}

#[test]
fn test_config_list_empty()
{
    let config = Config::default();
    assert!(config.list().is_empty() == true);
}

#[test]
fn test_config_list_populated() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.uri", "https://example.com")?;
    config.set("templates.fallbackUri", "https://fallback.com")?;

    let values = config.list();
    assert_eq!(values.len(), 2);
    assert_eq!(values.get("templates.uri").ok_or_else(|| anyhow::anyhow!("templates.uri not in list"))?, "https://example.com");
    assert_eq!(values.get("templates.fallbackUri").ok_or_else(|| anyhow::anyhow!("templates.fallbackUri not in list"))?, "https://fallback.com");
    Ok(())
}

#[test]
fn test_config_keys_list_every_scalar_then_each_layer_field() -> anyhow::Result<()>
{
    let mut config = Config::default();
    assert_eq!(config.keys(), SCALAR_KEYS.map(String::from).to_vec(), "no layer, no layer keys");
    config.set("templates.layers.fake-layer.uri", "/tmp/fake-layer")?;
    let keys = config.keys();
    assert_eq!(keys[SCALAR_KEYS.len()..], ["templates.layers.fake-layer.uri", "templates.layers.fake-layer.ref", "templates.layers.fake-layer.path"]);

    let mut workspace = Config::default();
    workspace.set("templates.layers.bogus-layer.uri", "/tmp/bogus-layer")?;
    let effective = EffectiveConfig { workspace, global: config };
    let all = effective.keys();
    assert_eq!(all.len(), SCALAR_KEYS.len() + 6, "scalar keys once, the fields of both layers");
    assert!(all.contains("templates.layers.bogus-layer.path") == true && all.contains("templates.layers.fake-layer.ref") == true);
    Ok(())
}

#[test]
fn test_config_valid_keys()
{
    let keys = Config::valid_keys();
    assert_eq!(keys, vec![
        "templates.uri", "templates.fallbackUri", "templates.ref", "templates.path", "templates.layers.<id>.uri", "templates.layers.<id>.ref",
        "templates.layers.<id>.path", "agents.uri", "agents.fallbackUri", "agents.ref", "agents.path", "models.uri", "models.fallbackUri", "models.ref",
        "models.path", "merge.provider", "merge.model", "mission"
    ]);
}

#[test]
fn test_config_get_set_merge_provider() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("merge.provider", "openai")?;
    assert_eq!(config.get("merge.provider").ok_or_else(|| anyhow::anyhow!("merge.provider not set"))?, "openai");
    Ok(())
}

#[test]
fn test_config_get_set_merge_model() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("merge.model", "gpt-4o")?;
    assert_eq!(config.get("merge.model").ok_or_else(|| anyhow::anyhow!("merge.model not set"))?, "gpt-4o");
    Ok(())
}

#[test]
fn test_config_unset_merge_provider() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("merge.provider", "anthropic")?;
    config.unset("merge.provider")?;
    assert!(config.get("merge.provider").is_none() == true);
    Ok(())
}

#[test]
fn test_config_list_includes_merge() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("merge.provider", "openai")?;
    config.set("merge.model", "gpt-4o")?;

    let values = config.list();
    assert_eq!(values.get("merge.provider").ok_or_else(|| anyhow::anyhow!("merge.provider not in list"))?, "openai");
    assert_eq!(values.get("merge.model").ok_or_else(|| anyhow::anyhow!("merge.model not in list"))?, "gpt-4o");
    Ok(())
}

#[test]
fn test_config_serde_round_trip() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.uri", "https://example.com")?;

    let yaml = serde_yaml::to_string(&config)?;
    let loaded: Config = serde_yaml::from_str(&yaml)?;
    assert_eq!(loaded.get("templates.uri").ok_or_else(|| anyhow::anyhow!("templates.uri not set"))?, "https://example.com");
    assert!(loaded.get("templates.fallbackUri").is_none() == true);
    Ok(())
}

#[test]
fn test_config_serde_uses_camel_case_for_fallback_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.fallbackUri", "https://fallback.com")?;
    let yaml = serde_yaml::to_string(&config)?;
    assert!(yaml.contains("fallbackUri:") == true, "expected serialized YAML to use camelCase key, got: {}", yaml);
    Ok(())
}

#[test]
fn test_config_save_and_load_global() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;

    let mut config = Config::default();
    config.set("templates.uri", "https://test.com")?;
    config.save_global(dir.path())?;

    assert!(Config::global_path_in(dir.path()).exists() == true);
    let loaded = Config::load_global(dir.path())?;
    assert_eq!(loaded.get("templates.uri").ok_or_else(|| anyhow::anyhow!("templates.uri not set"))?, "https://test.com");
    Ok(())
}

#[test]
fn test_config_load_global_missing_file() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let loaded = Config::load_global(dir.path())?;
    assert!(loaded.templates.uri.is_none() == true);
    Ok(())
}

#[test]
fn test_config_global_path_follows_xdg() -> anyhow::Result<()>
{
    let home = PathBuf::from("/home/user");
    let with_xdg = Config::global_path_in(&Config::get_global_dir(&home, Some("/tmp/test-xdg".to_string())));
    let without_xdg = Config::get_global_dir(&home, None);
    assert_eq!(with_xdg, PathBuf::from("/tmp/test-xdg/slopctl/config.yml"));
    assert_eq!(without_xdg, PathBuf::from("/home/user/.config/slopctl"), "without XDG_CONFIG_HOME the home directory is used");
    Ok(())
}

// ── workspace-scoped and EffectiveConfig tests ────────────────

#[test]
fn test_config_workspace_path()
{
    let ws = PathBuf::from("/tmp/my-project");
    let path = Config::get_workspace_path(&ws);
    assert_eq!(path, PathBuf::from("/tmp/my-project/.slopctl/config.yml"));
}

#[test]
fn test_config_workspace_save_and_load() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let ws = dir.path();

    let mut config = Config::default();
    config.set("merge.provider", "anthropic")?;
    config.save_workspace(ws)?;

    let loaded = Config::load_workspace(ws)?;
    assert_eq!(loaded.get("merge.provider").ok_or_else(|| anyhow::anyhow!("not set"))?, "anthropic");
    Ok(())
}

#[test]
fn test_config_workspace_load_missing_returns_default() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let loaded = Config::load_workspace(dir.path())?;
    assert!(loaded.templates.uri.is_none() == true);
    Ok(())
}

#[test]
fn test_effective_config_workspace_wins() -> anyhow::Result<()>
{
    let global_dir = tempfile::TempDir::new()?;
    let ws_dir = tempfile::TempDir::new()?;
    let mut global = Config::default();
    global.set("templates.uri", "https://global.example.com")?;
    global.set("merge.provider", "openai")?;
    global.save_global(global_dir.path())?;

    let mut ws = Config::default();
    ws.set("templates.uri", "https://workspace.example.com")?;
    ws.save_workspace(ws_dir.path())?;

    let effective = EffectiveConfig::load(Some(global_dir.path()), ws_dir.path())?;
    assert_eq!(effective.get("templates.uri").ok_or_else(|| anyhow::anyhow!("not set"))?, "https://workspace.example.com");
    assert_eq!(effective.get("merge.provider").ok_or_else(|| anyhow::anyhow!("not set"))?, "openai");

    Ok(())
}

#[test]
fn test_effective_config_get_with_origin() -> anyhow::Result<()>
{
    let global_dir = tempfile::TempDir::new()?;
    let ws_dir = tempfile::TempDir::new()?;
    let mut global = Config::default();
    global.set("merge.provider", "openai")?;
    global.set("merge.model", "gpt-4o")?;
    global.save_global(global_dir.path())?;

    let mut ws = Config::default();
    ws.set("merge.model", "claude-opus-4-6")?;
    ws.save_workspace(ws_dir.path())?;

    let effective = EffectiveConfig::load(Some(global_dir.path()), ws_dir.path())?;
    let (val, scope) = effective.get_with_origin("merge.model").ok_or_else(|| anyhow::anyhow!("not set"))?;
    assert_eq!(val, "claude-opus-4-6");
    assert_eq!(scope, ConfigScope::Workspace);

    let (val, scope) = effective.get_with_origin("merge.provider").ok_or_else(|| anyhow::anyhow!("not set"))?;
    assert_eq!(val, "openai");
    assert_eq!(scope, ConfigScope::Global);

    assert!(effective.get_with_origin("templates.uri").is_none() == true);

    Ok(())
}

#[test]
fn test_effective_config_list_with_origin_deterministic_order() -> anyhow::Result<()>
{
    let global_dir = tempfile::TempDir::new()?;
    let ws_dir = tempfile::TempDir::new()?;
    let mut global = Config::default();
    global.set("merge.provider", "openai")?;
    global.set("templates.uri", "https://global.example.com")?;
    global.save_global(global_dir.path())?;

    let mut ws = Config::default();
    ws.set("templates.uri", "/local/path")?;
    ws.set("merge.model", "claude-opus-4-6")?;
    ws.save_workspace(ws_dir.path())?;

    let effective = EffectiveConfig::load(Some(global_dir.path()), ws_dir.path())?;
    let list = effective.list_with_origin();

    let keys: Vec<&String> = list.keys().collect();
    assert_eq!(keys, vec!["merge.model", "merge.provider", "templates.uri"]);

    let (val, scope) = list.get("templates.uri").ok_or_else(|| anyhow::anyhow!("missing"))?;
    assert_eq!(val, "/local/path");
    assert_eq!(*scope, ConfigScope::Workspace);

    let (val, scope) = list.get("merge.provider").ok_or_else(|| anyhow::anyhow!("missing"))?;
    assert_eq!(val, "openai");
    assert_eq!(*scope, ConfigScope::Global);

    Ok(())
}

#[test]
fn test_config_scope_display()
{
    assert_eq!(format!("{}", ConfigScope::Global), "global");
    assert_eq!(format!("{}", ConfigScope::Workspace), "workspace");
}

#[test]
fn test_config_get_set_models_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("models.uri", "https://example.com/models")?;
    assert_eq!(config.get("models.uri").ok_or_else(|| anyhow::anyhow!("models.uri not set"))?, "https://example.com/models");
    Ok(())
}

#[test]
fn test_config_get_set_models_fallback_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("models.fallbackUri", "https://fallback.com/models")?;
    assert_eq!(config.get("models.fallbackUri").ok_or_else(|| anyhow::anyhow!("not set"))?, "https://fallback.com/models");
    Ok(())
}

#[test]
fn test_config_unset_models_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("models.uri", "https://example.com/models")?;
    config.unset("models.uri")?;
    assert!(config.get("models.uri").is_none() == true);
    Ok(())
}

#[test]
fn test_config_unset_models_fallback_uri() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("models.fallbackUri", "https://fallback.com/models")?;
    config.unset("models.fallbackUri")?;
    assert!(config.get("models.fallbackUri").is_none() == true);
    Ok(())
}

#[test]
fn test_config_unset_merge_model() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("merge.model", "gpt-4o")?;
    config.unset("merge.model")?;
    assert!(config.get("merge.model").is_none() == true);
    Ok(())
}

#[test]
fn test_get_global_dir_is_parent_of_global_path() -> Result<()>
{
    let global_dir = Config::get_global_dir(&PathBuf::from("/home/user"), None);
    assert_eq!(Config::global_path_in(&global_dir).parent(), Some(global_dir.as_path()));
    Ok(())
}

// -- template layers --

#[test]
fn test_config_layers_set_appends_in_order_and_updates_in_place() -> Result<()>
{
    let mut config = Config::default();
    config.set("templates.layers.fake-layer.uri", "/tmp/fake")?;
    config.set("templates.layers.bogus_layer.uri", "git@example.com:bogus.git")?;
    config.set("templates.layers.bogus_layer.ref", "main")?;
    config.set("templates.layers.fake-layer.uri", "/tmp/fake2")?;

    let ids: Vec<&str> = config.templates.layers.iter().map(|layer| layer.id.as_str()).collect();
    assert_eq!(ids, vec!["fake-layer", "bogus_layer"]);
    assert_eq!(config.get("templates.layers.fake-layer.uri"), Some("/tmp/fake2".to_string()));
    assert_eq!(config.get("templates.layers.bogus_layer.ref"), Some("main".to_string()));
    assert_eq!(config.list().get("templates.layers.bogus_layer.ref"), Some(&"main".to_string()));

    let yaml = serde_yaml::to_string(&config)?;
    let reloaded: Config = serde_yaml::from_str(&yaml)?;
    assert_eq!(reloaded.templates.layers, config.templates.layers);
    assert!(yaml.contains("ref: main") == true);
    Ok(())
}

#[test]
fn test_config_layers_field_before_uri_errors()
{
    let mut config = Config::default();
    let err = config.set("templates.layers.fake-layer.ref", "main").unwrap_err().to_string();
    assert!(err.contains("set templates.layers.fake-layer.uri first") == true);
}

#[test]
fn test_config_layers_invalid_id_and_field_error()
{
    let mut config = Config::default();
    assert!(config.set("templates.layers.Bad.Id.uri", "/tmp").is_err() == true);
    assert!(config.set("templates.layers.UPPER.uri", "/tmp").is_err() == true);
    assert!(config.set("templates.layers.fake.branch", "main").is_err() == true);
    assert!(config.set("templates.layers.fake", "/tmp").is_err() == true);
}

#[test]
fn test_config_layers_unset_field_and_layer() -> Result<()>
{
    let mut config = Config::default();
    config.set("templates.layers.fake.uri", "/tmp/fake")?;
    config.set("templates.layers.fake.path", "templates")?;
    config.unset("templates.layers.fake.path")?;
    assert_eq!(config.get("templates.layers.fake.path"), None);
    assert_eq!(config.get("templates.layers.fake"), Some("/tmp/fake".to_string()));
    config.unset("templates.layers.fake")?;
    assert!(config.templates.layers.is_empty() == true);
    assert!(config.unset("templates.layers.fake").is_err() == true);
    Ok(())
}

#[test]
fn test_effective_config_layers_concatenates_global_then_workspace() -> Result<()>
{
    let mut global = Config::default();
    global.set("templates.layers.bogus.uri", "/tmp/bogus")?;
    let mut workspace = Config::default();
    workspace.set("templates.layers.fake.uri", "/tmp/fake")?;
    let effective = EffectiveConfig { workspace, global };

    let layers = effective.layers()?;
    assert_eq!(layers.len(), 2);
    assert_eq!((layers[0].0.id.as_str(), layers[0].1), ("bogus", ConfigScope::Global));
    assert_eq!((layers[1].0.id.as_str(), layers[1].1), ("fake", ConfigScope::Workspace));
    Ok(())
}

#[test]
fn test_effective_config_layers_same_id_in_both_scopes_errors() -> Result<()>
{
    let mut global = Config::default();
    global.set("templates.layers.fake.uri", "/tmp/a")?;
    let mut workspace = Config::default();
    workspace.set("templates.layers.fake.uri", "/tmp/b")?;
    let err = EffectiveConfig { workspace, global }.layers().unwrap_err().to_string();
    assert!(err.contains("more than once") == true);
    Ok(())
}

#[test]
fn test_baseline_source_takes_ref_and_path_from_the_uri_scope() -> Result<()>
{
    let mut global = Config::default();
    global.set("templates.uri", "git@example.com:bogus/templates.git")?;
    global.set("templates.path", "templates")?;
    global.set("templates.ref", "develop")?;
    let effective = EffectiveConfig { workspace: Config::default(), global };
    assert_eq!(
        effective.configured_source("templates"),
        Some(ConfiguredSource {
            uri:     "git@example.com:bogus/templates.git".to_string(),
            git_ref: Some("develop".to_string()),
            path:    Some("templates".to_string())
        })
    );

    let mut workspace = Config::default();
    workspace.set("templates.uri", "/tmp/fake")?;
    let effective = EffectiveConfig { workspace, global: effective.global };
    assert_eq!(effective.configured_source("templates"), Some(ConfiguredSource { uri: "/tmp/fake".to_string(), git_ref: None, path: None }));
    Ok(())
}

#[test]
fn test_every_plain_key_round_trips_through_set_get_list_and_unset() -> anyhow::Result<()>
{
    let mut config = Config::default();
    let keys: Vec<&str> = Config::valid_keys().into_iter().filter(|key| key.contains("<id>") == false).collect();
    for key in &keys
    {
        config.set(key, &format!("value-of-{}", key))?;
    }
    let listed = config.list();
    for key in &keys
    {
        assert_eq!(config.get(key), Some(format!("value-of-{}", key)), "get {}", key);
        assert_eq!(listed.get(*key), Some(&format!("value-of-{}", key)), "list {}", key);
    }
    for key in &keys
    {
        config.unset(key)?;
        assert!(config.get(key).is_none() == true, "unset {}", key);
    }
    assert!(config.list().is_empty() == true);
    Ok(())
}

#[test]
fn test_layer_keys_round_trip_and_reject_unknown_fields() -> anyhow::Result<()>
{
    let mut config = Config::default();
    config.set("templates.layers.fake-layer.uri", "/tmp/fake-layer")?;
    config.set("templates.layers.fake-layer.ref", "main")?;
    config.set("templates.layers.fake-layer.path", "templates")?;

    assert_eq!(config.get("templates.layers.fake-layer"), Some("/tmp/fake-layer".to_string()), "the bare key reads the uri");
    assert_eq!(config.get("templates.layers.fake-layer.path"), Some("templates".to_string()));
    assert!(config.get("templates.layers.fake-layer.bogus").is_none() == true);
    assert!(config.get("templates.layers.bogus-layer.uri").is_none() == true);
    assert_eq!(config.list().get("templates.layers.fake-layer.path"), Some(&"templates".to_string()));

    assert!(config.unset("templates.layers.fake-layer.bogus").is_err_and(|e| e.to_string().contains("Unknown config key")) == true);
    config.unset("templates.layers.fake-layer.ref")?;
    config.unset("templates.layers.fake-layer.path")?;
    assert!(config.get("templates.layers.fake-layer.ref").is_none() == true && config.get("templates.layers.fake-layer.path").is_none() == true);
    config.unset("templates.layers.fake-layer")?;
    assert!(config.templates.layers.is_empty() == true);
    Ok(())
}

#[test]
fn test_effective_layers_reject_invalid_ids_and_missing_uris() -> anyhow::Result<()>
{
    let ws_dir = tempfile::TempDir::new()?;
    let slopctl = ws_dir.path().join(".slopctl");
    fs::create_dir_all(&slopctl)?;

    fs::write(slopctl.join("config.yml"), "templates:\n  layers:\n    - id: ''\n      uri: /tmp/x\n")?;
    let empty_id = EffectiveConfig::load(None, ws_dir.path())?.layers();
    assert!(empty_id.is_err_and(|e| e.to_string().contains("Invalid template layer id")) == true);

    fs::write(slopctl.join("config.yml"), "templates:\n  layers:\n    - id: fake-layer\n      uri: ''\n")?;
    let no_uri = EffectiveConfig::load(None, ws_dir.path())?.layers();
    assert!(no_uri.is_err_and(|e| e.to_string().contains("has no uri")) == true);
    Ok(())
}

#[test]
fn test_config_files_report_read_and_write_failures() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    fs::create_dir_all(Config::get_workspace_path(dir.path()))?;
    assert!(Config::load_workspace(dir.path()).is_err() == true, "a config path that is a directory cannot be read");
    assert!(Config::default().save_workspace(dir.path()).is_err() == true, "nor written");

    let blocked = dir.path().join("blocked");
    fs::write(&blocked, "a file where the global dir belongs")?;
    assert!(Config::default().save_global(&blocked).is_err() == true, "the directory cannot be created");

    let global = tempfile::TempDir::new()?;
    fs::write(Config::global_path_in(global.path()), "templates: [broken")?;
    assert!(EffectiveConfig::load(Some(global.path()), dir.path().join("elsewhere").as_path()).is_err() == true, "an invalid global config is reported");
    Ok(())
}

#[test]
fn test_system_ids_allow_only_lowercase_letters_digits_hyphens_and_underscores()
{
    assert!(is_valid_system_id("fake_layer-2") == true);
    assert!(is_valid_system_id("") == false, "an id names something");
    assert!(is_valid_system_id("Fake") == false, "uppercase is rejected");
    assert!(is_valid_system_id("fake.layer") == false, "a dot would split the config key");
}

#[test]
fn test_configured_layers_reads_global_and_workspace_config() -> Result<()>
{
    let global = tempfile::TempDir::new()?;
    let ws = tempfile::TempDir::new()?;
    let mut global_config = Config::default();
    global_config.set("templates.layers.fake-layer.uri", "/tmp/fake-layer")?;
    global_config.save_global(global.path())?;
    let mut workspace_config = Config::default();
    workspace_config.set("templates.layers.bogus-layer.uri", "/tmp/bogus-layer")?;
    workspace_config.save_workspace(ws.path())?;

    let layers = EffectiveConfig::configured_layers(Some(global.path()), ws.path())?;
    let ids: Vec<(&str, ConfigScope)> = layers.iter().map(|(spec, scope)| (spec.id.as_str(), *scope)).collect();
    assert_eq!(ids, vec![("fake-layer", ConfigScope::Global), ("bogus-layer", ConfigScope::Workspace)], "global layers come first");

    let workspace_only = EffectiveConfig::configured_layers(None, ws.path())?;
    assert_eq!(workspace_only.len(), 1, "without a global config dir only workspace layers apply");
    Ok(())
}

#[test]
fn test_config_files_reject_unknown_keys() -> anyhow::Result<()>
{
    // SPEC-02: a typo used to be ignored silently.
    let dir = tempfile::TempDir::new()?;
    std::fs::create_dir_all(dir.path().join(".slopctl"))?;
    std::fs::write(dir.path().join(".slopctl/config.yml"), "templates:\n  urii: https://example.invalid\n")?;
    let error = Config::load_workspace(dir.path()).unwrap_err().to_string();
    assert!(error.contains("unknown field `urii`") == true && error.contains("config.yml") == true, "{}", error);
    Ok(())
}
