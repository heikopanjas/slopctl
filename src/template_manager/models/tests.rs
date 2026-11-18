use super::*;

static TEST_MODEL_YAML: &str =
    "version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
     default_model: llama3.2\n";

#[test]
fn test_has_model_defaults_true_when_file_exists() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    std::fs::write(config_dir.path().join(MODEL_DEFAULTS_FILE), TEST_MODEL_YAML)?;
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    assert!(manager.has_model_defaults() == true);
    Ok(())
}

#[test]
fn test_has_model_defaults_false_when_missing()
{
    let config_dir = tempfile::TempDir::new().unwrap();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    assert!(manager.has_model_defaults() == false);
}

#[test]
fn test_list_models_catalog_succeeds() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    std::fs::write(config_dir.path().join(MODEL_DEFAULTS_FILE), TEST_MODEL_YAML)?;
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.list_models_catalog()?;
    Ok(())
}

#[test]
fn test_verify_models_passes_with_matching_source() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    std::fs::write(config_dir.path().join(MODEL_DEFAULTS_FILE), TEST_MODEL_YAML)?;

    let source = config_dir.path().to_string_lossy().to_string();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.verify_models(&source)?;
    Ok(())
}

#[test]
fn test_verify_models_detects_stale_local() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let source_dir = tempfile::TempDir::new()?;

    std::fs::write(config_dir.path().join(MODEL_DEFAULTS_FILE), TEST_MODEL_YAML)?;
    let different =
        "version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
         default_model: llama4\n";
    std::fs::write(source_dir.path().join(MODEL_DEFAULTS_FILE), different)?;

    let source = source_dir.path().to_string_lossy().to_string();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let result = manager.verify_models(&source);
    assert!(result.is_err() == true, "verify must fail when local differs from source");
    Ok(())
}

#[test]
fn test_download_or_copy_model_defaults_from_local_path() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let source_dir = tempfile::TempDir::new()?;
    std::fs::write(source_dir.path().join(MODEL_DEFAULTS_FILE), TEST_MODEL_YAML)?;

    let source = source_dir.path().to_string_lossy().to_string();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.download_or_copy_model_defaults(&source)?;

    assert!(config_dir.path().join(MODEL_DEFAULTS_FILE).exists() == true);
    Ok(())
}

#[test]
fn test_download_or_copy_model_defaults_from_github_url() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let mut server = mockito::Server::new();
    let raw = server.mock("GET", "/test/repo/main/templates/v5/model-defaults.yml").with_body(TEST_MODEL_YAML).expect(1).create();
    let mut manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.github = crate::test_support::mock_github(&server);

    manager.download_or_copy_model_defaults("https://github.com/test/repo/tree/main/templates/v5")?;
    raw.assert();
    assert_eq!(std::fs::read_to_string(config_dir.path().join(MODEL_DEFAULTS_FILE))?, TEST_MODEL_YAML);
    Ok(())
}

#[test]
fn test_list_models_catalog_shows_api_key_variables_and_needs_a_catalog() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    assert!(manager.list_models_catalog().is_err() == true, "a missing catalog is reported");

    let with_key = format!("{}    api_key_env: FAKE_API_KEY\n", TEST_MODEL_YAML);
    std::fs::write(config_dir.path().join(MODEL_DEFAULTS_FILE), with_key)?;
    manager.list_models_catalog()?;
    Ok(())
}
