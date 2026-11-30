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
  - name: fake-llm
    endpoint: https://fake2.example.com/v1/chat
    models_endpoint: https://fake2.example.com/v1/models
    default_model: fake-small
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
    let catalog = parse_model_catalog("providers:\n  - name: bogus\n    endpoint: http://x\n    models_endpoint: http://x/m\n    default_model: m\n")?;
    assert_eq!(catalog.version, 1, "a missing version defaults to 1");
    assert!(parse_model_catalog("providers: [unclosed").is_err() == true);
    Ok(())
}

#[test]
fn test_parse_model_catalog_rejects_empty_lists_names_and_model_endpoints()
{
    let no_providers = parse_model_catalog("version: 1\nproviders: []\n");
    assert!(no_providers.is_err_and(|e| e.to_string().contains("at least one provider")) == true);

    let no_name = parse_model_catalog("version: 1\nproviders:\n  - name: ' '\n    endpoint: http://x\n    models_endpoint: http://x/m\n    default_model: m\n");
    assert!(no_name.is_err_and(|e| e.to_string().contains("provider name cannot be empty")) == true);

    let no_models_endpoint = parse_model_catalog("version: 1\nproviders:\n  - name: bogus\n    endpoint: http://x\n    models_endpoint: ''\n    default_model: m\n");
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
