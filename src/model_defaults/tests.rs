use super::*;

#[test]
fn test_load_model_catalog_from_dir_valid() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    std::fs::write(
        temp_dir.path().join(MODEL_DEFAULTS_FILE),
        r#"
version: 1
providers:
  - name: bogus-llm
    api_key_env: BOGUS_API_KEY
    endpoint: https://bogus.example.com/v1/chat
    models_endpoint: https://bogus.example.com/v1/models
    default_model: bogus-large
    api: openai
    max_tokens: 1024
"#
    )?;

    let catalog = load_model_catalog_from_dir(temp_dir.path())?;
    assert_eq!(catalog.providers.len(), 1);
    assert_eq!(catalog.providers[0].name, "bogus-llm");
    Ok(())
}

#[test]
fn test_load_model_catalog_from_dir_missing_errors() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let err = load_model_catalog_from_dir(temp_dir.path()).unwrap_err();
    assert!(err.to_string().contains(MODEL_DEFAULTS_FILE) == true);
    Ok(())
}

#[test]
fn test_parse_model_catalog_rejects_duplicate_names()
{
    let err = parse_model_catalog(
        r#"
version: 1
providers:
  - name: fake-llm
    endpoint: https://fake.example.com/v1/chat
    models_endpoint: https://fake.example.com/v1/models
    default_model: fake-large
    api: openai
    max_tokens: 1024
  - name: fake-llm
    endpoint: https://fake2.example.com/v1/chat
    models_endpoint: https://fake2.example.com/v1/models
    default_model: fake-small
    api: openai
    max_tokens: 1024
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("duplicate provider entry") == true);
}

#[test]
fn test_parse_model_catalog_rejects_empty_endpoint()
{
    let err = parse_model_catalog(
        r#"
version: 1
providers:
  - name: bogus-llm
    endpoint: ''
    models_endpoint: https://bogus.example.com/v1/models
    default_model: bogus-large
    api: openai
    max_tokens: 1024
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("endpoint cannot be empty") == true);
}

#[test]
fn test_parse_model_catalog_rejects_empty_default_model()
{
    let err = parse_model_catalog(
        r#"
version: 1
providers:
  - name: bogus-llm
    endpoint: https://bogus.example.com/v1/chat
    models_endpoint: https://bogus.example.com/v1/models
    default_model: ''
    api: openai
    max_tokens: 1024
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("default_model cannot be empty") == true);
}

#[test]
fn test_parse_model_catalog_rejects_unsupported_version()
{
    let err = parse_model_catalog(
        r#"
version: 99
providers:
  - name: bogus-llm
    endpoint: https://bogus.example.com/v1/chat
    models_endpoint: https://bogus.example.com/v1/models
    default_model: bogus-large
    api: openai
    max_tokens: 1024
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("unsupported model defaults version") == true);
}

#[test]
fn test_parse_model_catalog_provider_without_api_key() -> anyhow::Result<()>
{
    let catalog = parse_model_catalog(
        r#"
version: 1
providers:
  - name: bogus-local
    endpoint: http://localhost:9999/api/chat
    models_endpoint: http://localhost:9999/api/tags
    default_model: bogus-7b
    api: openai
    max_tokens: 1024
"#
    )?;
    assert_eq!(catalog.providers[0].api_key_env, None);
    Ok(())
}

#[test]
fn test_catalog_lookup_present_provider() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    std::fs::write(
        temp_dir.path().join(MODEL_DEFAULTS_FILE),
        r#"
version: 1
providers:
  - name: bogus-llm
    api_key_env: BOGUS_API_KEY
    endpoint: https://bogus.example.com/v1/chat
    models_endpoint: https://bogus.example.com/v1/models
    default_model: bogus-large
    api: openai
    max_tokens: 1024
"#
    )?;
    let catalog = load_model_catalog_from_dir(temp_dir.path())?;
    let entry = catalog.providers.iter().find(|p| p.name == "bogus-llm");
    assert!(entry.is_some() == true);
    assert_eq!(entry.expect("should exist").default_model, "bogus-large");
    Ok(())
}

#[test]
fn test_catalog_lookup_absent_provider() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    std::fs::write(
        temp_dir.path().join(MODEL_DEFAULTS_FILE),
        r#"
version: 1
providers:
  - name: bogus-llm
    endpoint: https://bogus.example.com/v1/chat
    models_endpoint: https://bogus.example.com/v1/models
    default_model: bogus-large
    api: openai
    max_tokens: 1024
"#
    )?;
    let catalog = load_model_catalog_from_dir(temp_dir.path())?;
    let entry = catalog.providers.iter().find(|p| p.name == "fake-provider");
    assert!(entry.is_none() == true);
    Ok(())
}

#[test]
fn test_parse_model_catalog_defaults_version_and_rejects_invalid_yaml() -> anyhow::Result<()>
{
    let catalog = parse_model_catalog(
        "providers:\n  - name: bogus\n    endpoint: http://x\n    models_endpoint: http://x/m\n    default_model: m\n    api: openai\n    max_tokens: 1024\n"
    )?;
    assert_eq!(catalog.version, 1, "a missing version defaults to 1");
    assert!(parse_model_catalog("providers: [unclosed").is_err() == true);
    Ok(())
}

#[test]
fn test_parse_model_catalog_rejects_empty_lists_names_and_model_endpoints()
{
    let no_providers = parse_model_catalog("version: 1\nproviders: []\n");
    assert!(no_providers.is_err_and(|e| e.to_string().contains("at least one provider")) == true);

    let no_name = parse_model_catalog(
        "version: 1\nproviders:\n  - name: ' '\n    endpoint: http://x\n    models_endpoint: http://x/m\n    default_model: m\n    api: openai\n    max_tokens: \
         1024\n"
    );
    assert!(no_name.is_err_and(|e| e.to_string().contains("provider name cannot be empty")) == true);

    let no_models_endpoint = parse_model_catalog(
        "version: 1\nproviders:\n  - name: bogus\n    endpoint: http://x\n    models_endpoint: ''\n    default_model: m\n    api: openai\n    max_tokens: 1024\n"
    );
    assert!(no_models_endpoint.is_err_and(|e| e.to_string().contains("models_endpoint cannot be empty")) == true);
}

#[test]
fn test_load_model_catalog_reports_an_unreadable_file() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    std::fs::create_dir(dir.path().join(MODEL_DEFAULTS_FILE))?;
    assert!(load_model_catalog_from_dir(dir.path()).is_err() == true, "the catalog path is a directory");
    Ok(())
}

/// Catalog with a keyless provider between two keyed ones, one per API format
fn ordered_catalog() -> ModelCatalog
{
    parse_model_catalog(
        "version: 1\nproviders:\n  - name: fake-local\n    api: ollama\n    endpoint: http://x/local\n    models_endpoint: http://x/m\n    default_model: m\n    \
         max_tokens: 1\n  - name: fake-messages\n    api: anthropic\n    api_key_env: FAKE_MESSAGES_KEY\n    endpoint: http://x/messages\n    models_endpoint: \
         http://x/m\n    default_model: m\n    max_tokens: 1\n  - name: bogus-chat\n    api: openai\n    api_key_env: BOGUS_CHAT_KEY\n    endpoint: http://x/chat\n    \
         models_endpoint: http://x/m\n    default_model: m\n    max_tokens: 1\n"
    )
    .expect("ordered catalog should parse")
}

#[test]
fn test_catalog_looks_up_providers_by_name_and_lists_them_in_order() -> anyhow::Result<()>
{
    let catalog = ordered_catalog();
    assert_eq!(catalog.provider("fake-messages")?.api, ApiFormat::Anthropic);
    assert_eq!(catalog.names(), ["fake-local", "fake-messages", "bogus-chat"]);
    assert_eq!(catalog.api_key_envs(), ["FAKE_MESSAGES_KEY", "BOGUS_CHAT_KEY"], "providers without a key variable are left out");
    let unknown = catalog.provider("nope");
    assert!(unknown.is_err_and(|e| e.to_string() == "Unknown provider 'nope'. Providers in model-defaults.yml: fake-local, fake-messages, bogus-chat") == true);
    Ok(())
}

#[test]
fn test_detect_from_env_takes_the_first_keyed_provider_in_catalog_order()
{
    let catalog = ordered_catalog();
    let detected = |env: fn(&str) -> Option<String>| catalog.detect_from_env(env).map(|provider| provider.name.clone());
    assert_eq!(detected(|_| Some("key".into())), Some("fake-messages".into()), "the keyless provider is never detected");
    assert_eq!(detected(|name| (name == "BOGUS_CHAT_KEY").then(|| "key".into())), Some("bogus-chat".into()));
    assert_eq!(detected(|_| None), None);
}

#[test]
fn test_api_formats_are_named_as_in_the_catalog()
{
    for (format, name) in [(ApiFormat::OpenAi, "openai"), (ApiFormat::Anthropic, "anthropic"), (ApiFormat::Ollama, "ollama")]
    {
        assert_eq!(format.name(), name);
        assert_eq!(serde_yaml::to_string(&format).ok().as_deref().map(str::trim), Some(name), "serde uses the same name");
    }
}

#[test]
fn test_parse_model_catalog_requires_a_known_api_and_positive_max_tokens()
{
    let entry =
        |extra: &str| format!("version: 1\nproviders:\n  - name: bogus\n    endpoint: http://x\n    models_endpoint: http://x/m\n    default_model: m\n{}", extra);
    assert!(parse_model_catalog(&entry("    max_tokens: 1\n")).is_err_and(|e| e.to_string().contains("missing field `api`")) == true);
    assert!(parse_model_catalog(&entry("    api: telepathy\n    max_tokens: 1\n")).is_err_and(|e| e.to_string().contains("unknown variant")) == true);
    assert!(parse_model_catalog(&entry("    api: openai\n")).is_err_and(|e| e.to_string().contains("missing field `max_tokens`")) == true);
    let zero = parse_model_catalog(&entry("    api: openai\n    max_tokens: 0\n"));
    assert!(zero.is_err_and(|e| e.to_string().contains("provider 'bogus' max_tokens must be greater than 0")) == true);
}
