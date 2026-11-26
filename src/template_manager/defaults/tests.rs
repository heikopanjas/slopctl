use std::fs;

use super::*;

/// Catalog whose content is valid when it starts with `valid`; the rest is the summary
const FAKE_CATALOG: CatalogFile = CatalogFile {
    file_name: "fake-catalog.yml",
    command:   "fake",
    validate:  |content| content.strip_prefix("valid").map(str::to_string).ok_or_else(|| anyhow::anyhow!("not a fake catalog"))
};

/// Writes `content` as the fake catalog into `dir` and returns `dir` as a source string
fn write_catalog(dir: &Path, content: &str) -> String
{
    fs::write(dir.join(FAKE_CATALOG.file_name), content).expect("write fake catalog");
    dir.to_string_lossy().into_owned()
}

#[test]
fn test_fetch_reads_a_catalog_file_or_a_directory_containing_one() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_catalog(dir.path(), "valid content");
    let github = crate::test_support::offline_github();

    assert_eq!(FAKE_CATALOG.fetch(&github, &source)?, "valid content");
    assert_eq!(FAKE_CATALOG.fetch(&github, &dir.path().join(FAKE_CATALOG.file_name).to_string_lossy())?, "valid content");
    let missing = FAKE_CATALOG.fetch(&github, &dir.path().join("missing").to_string_lossy());
    assert!(missing.is_err_and(|e| e.to_string().contains("Cannot read")) == true);
    Ok(())
}

#[test]
fn test_fetch_downloads_from_github_urls_only() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let raw = server.mock("GET", "/user/repo/main/defaults/fake-catalog.yml").with_body("valid remote").expect(1).create();
    let github = crate::test_support::mock_github(&server);

    assert_eq!(FAKE_CATALOG.fetch(&github, "https://github.com/user/repo/tree/main/defaults")?, "valid remote");
    raw.assert();
    let not_github = FAKE_CATALOG.fetch(&github, "https://example.com/catalog");
    assert!(not_github.is_err_and(|e| e.to_string().contains("Invalid GitHub URL")) == true);
    let offline = FAKE_CATALOG.fetch(&crate::test_support::offline_github(), "https://github.com/user/repo");
    assert!(offline.is_err_and(|e| e.to_string().contains("Failed to download fake-catalog.yml")) == true);
    Ok(())
}

#[test]
fn test_install_writes_only_valid_catalogs() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    let config = tempfile::TempDir::new()?;
    let config_dir = config.path().join("new/config");
    let github = crate::test_support::offline_github();

    FAKE_CATALOG.install(&crate::test_support::silent_ui(), &github, &config_dir, &write_catalog(source.path(), "valid v1"))?;
    assert_eq!(fs::read_to_string(config_dir.join(FAKE_CATALOG.file_name))?, "valid v1");

    assert!(FAKE_CATALOG.install(&crate::test_support::silent_ui(), &github, &config_dir, &write_catalog(source.path(), "broken")).is_err() == true);
    assert_eq!(fs::read_to_string(config_dir.join(FAKE_CATALOG.file_name))?, "valid v1", "an invalid catalog is not installed");
    assert!(FAKE_CATALOG.install(&crate::test_support::silent_ui(), &github, &config_dir, &config.path().join("missing").to_string_lossy()).is_err() == true);
    Ok(())
}

#[test]
fn test_install_reports_an_unwritable_config_dir() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_catalog(dir.path(), "valid");
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "a file")?;

    assert!(FAKE_CATALOG.install(&crate::test_support::silent_ui(), &crate::test_support::offline_github(), &blocker, &source).is_err() == true);
    Ok(())
}

#[test]
fn test_verify_passes_when_the_installed_catalog_matches_its_source() -> anyhow::Result<()>
{
    let config = tempfile::TempDir::new()?;
    let source = write_catalog(config.path(), "valid");

    FAKE_CATALOG.verify(&crate::test_support::silent_ui(), &crate::test_support::offline_github(), config.path(), &source)?;
    Ok(())
}

#[test]
fn test_verify_reports_the_first_issue() -> anyhow::Result<()>
{
    let github = crate::test_support::offline_github();
    let verify = |installed: Option<&str>, remote: Option<&str>| -> anyhow::Result<String> {
        let config = tempfile::TempDir::new()?;
        let source = tempfile::TempDir::new()?;
        installed.map(|content| write_catalog(config.path(), content));
        remote.map(|content| write_catalog(source.path(), content));
        let result = FAKE_CATALOG.verify(&crate::test_support::silent_ui(), &github, config.path(), &source.path().to_string_lossy());
        Ok(result.err().map(|e| e.to_string()).unwrap_or_default())
    };

    assert!(verify(None, Some("valid"))?.contains("cannot read local fake-catalog.yml") == true);
    assert!(verify(Some("broken"), Some("valid"))?.contains("local fake-catalog.yml is invalid") == true);
    assert!(verify(Some("valid"), None)?.contains("cannot fetch source fake-catalog.yml") == true);
    assert!(verify(Some("valid"), Some("broken"))?.contains("source fake-catalog.yml is invalid") == true);
    assert!(verify(Some("valid v1"), Some("valid v2"))?.contains("run slopctl fake --update") == true);
    Ok(())
}

// -- agent defaults --

#[test]
fn test_has_agent_defaults_true_when_file_exists() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    std::fs::write(config_dir.path().join(AGENT_DEFAULTS_FILE), "version: 2\nagents: []\n")?;
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    assert!(manager.has_agent_defaults() == true);
    Ok(())
}

#[test]
fn test_has_agent_defaults_false_when_missing()
{
    let config_dir = tempfile::TempDir::new().unwrap();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    assert!(manager.has_agent_defaults() == false);
}

#[test]
fn test_list_agents_succeeds_with_valid_catalog() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    std::fs::write(
        config_dir.path().join(AGENT_DEFAULTS_FILE),
        "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
         '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n"
    )?;
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.list_agents()?;
    Ok(())
}

#[test]
fn test_verify_agents_passes_with_matching_source() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let yaml = "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n";
    std::fs::write(config_dir.path().join(AGENT_DEFAULTS_FILE), yaml)?;

    // Use the config dir itself as source (local path); freshness check compares identical bytes
    let source = config_dir.path().to_string_lossy().to_string();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.verify_agents(&source)?;
    Ok(())
}

#[test]
fn test_verify_agents_detects_stale_local() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let source_dir = tempfile::TempDir::new()?;

    let local_yaml = "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                      '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n";
    let remote_yaml = "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                       '$workspace/.bogus/skills'\n    reads_cross_client_skills: true\n";

    std::fs::write(config_dir.path().join(AGENT_DEFAULTS_FILE), local_yaml)?;
    std::fs::write(source_dir.path().join(AGENT_DEFAULTS_FILE), remote_yaml)?;

    let source = source_dir.path().to_string_lossy().to_string();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let result = manager.verify_agents(&source);
    assert!(result.is_err() == true, "verify must fail when local differs from source");
    Ok(())
}

#[test]
fn test_download_or_copy_agent_defaults_from_local_path() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let source_dir = tempfile::TempDir::new()?;

    let yaml = "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n";
    std::fs::write(source_dir.path().join(AGENT_DEFAULTS_FILE), yaml)?;

    let source = source_dir.path().to_string_lossy().to_string();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.download_or_copy_agent_defaults(&source)?;

    assert!(config_dir.path().join(AGENT_DEFAULTS_FILE).exists() == true, "agent defaults must be copied to config dir");
    Ok(())
}

#[test]
fn test_download_or_copy_agent_defaults_from_github_url() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let yaml = "version: 2\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n";
    let mut server = mockito::Server::new();
    let raw = server.mock("GET", "/test/repo/main/templates/v5/agent-defaults.yml").with_body(yaml).expect(1).create();
    let mut manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.github = crate::test_support::mock_github(&server);

    manager.download_or_copy_agent_defaults("https://github.com/test/repo/tree/main/templates/v5")?;
    raw.assert();
    assert_eq!(std::fs::read_to_string(config_dir.path().join(AGENT_DEFAULTS_FILE))?, yaml);
    Ok(())
}

#[test]
fn test_list_agents_shows_overlay_origins_and_optional_prompt_dirs() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    std::fs::write(config_dir.path().join("templates.yml"), "version: 5\nagents:\n  bogus: {}\nlanguages: {}\n")?;
    std::fs::write(
        config_dir.path().join(AGENT_DEFAULTS_FILE),
        "version: 2\nagents:\n  - name: bogus\n    markers: [.bogus]\n    skill_dir: $workspace/.bogus/skills\n    reads_cross_client_skills: false\n"
    )?;
    let mut manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let captured = crate::test_support::capture(&mut manager);
    let overlay = manager.workspace.join(".slopctl/agents/fake");
    std::fs::create_dir_all(&overlay)?;
    std::fs::write(
        overlay.join(crate::agent_overlay::AGENT_OVERLAY_FILE),
        "markers: [.fake]\nprompt_dir: $workspace/.fake/prompts\nskill_dir: $workspace/.fake/skills\nreads_cross_client_skills: false\n"
    )?;

    manager.list_agents()?;
    let output = captured.out.text();
    assert!(output.contains("prompts: $workspace/.fake/prompts") == true, "{}", output);
    assert_eq!(output.matches("prompts:").count(), 1, "an agent without a workspace prompt directory shows none");
    Ok(())
}

#[test]
fn test_list_agents_reports_an_invalid_agent_catalog() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    std::fs::write(config_dir.path().join(AGENT_DEFAULTS_FILE), "agents: [broken")?;
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    assert!(manager.list_agents().is_err() == true);
    Ok(())
}

// -- model defaults --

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
