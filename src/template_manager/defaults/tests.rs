use std::fs;

use super::*;

/// Catalog whose content is valid when it starts with `valid`; the rest is the summary
const FAKE_CATALOG: CatalogFile = CatalogFile {
    file_name: "fake-catalog.yml",
    manifest:  ".fake-catalog-source.yml",
    command:   "fake",
    validate:  |content| content.strip_prefix("valid").map(str::to_string).ok_or_else(|| anyhow::anyhow!("not a fake catalog"))
};

/// A silent manager whose config directory is `config_dir`
fn manager_at(config_dir: &Path) -> TemplateManager
{
    crate::test_support::manager(config_dir.to_path_buf())
}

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

    assert_eq!(FAKE_CATALOG.fetch(&github, &CatalogSource::uri(&source))?.0, "valid content");
    assert_eq!(FAKE_CATALOG.fetch(&github, &CatalogSource::uri(&dir.path().join(FAKE_CATALOG.file_name).to_string_lossy()))?.0, "valid content");
    let missing = FAKE_CATALOG.fetch(&github, &CatalogSource::uri(&dir.path().join("missing").to_string_lossy()));
    assert!(missing.is_err_and(|e| e.to_string().contains("Cannot read")) == true);
    Ok(())
}

#[test]
fn test_fetch_downloads_from_github_urls_only() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let raw = server.mock("GET", "/user/repo/main/defaults/fake-catalog.yml").with_body("valid remote").expect(1).create();
    let github = crate::test_support::mock_github(&server);

    assert_eq!(FAKE_CATALOG.fetch(&github, &CatalogSource::uri("https://github.com/user/repo/tree/main/defaults"))?, ("valid remote".to_string(), None));
    raw.assert();
    let not_github = FAKE_CATALOG.fetch(&github, &CatalogSource::uri("https://example.com/catalog"));
    assert!(not_github.is_err_and(|e| e.to_string().contains("Invalid GitHub URL")) == true);
    let offline = FAKE_CATALOG.fetch(&crate::test_support::offline_github(), &CatalogSource::uri("https://github.com/user/repo"));
    assert!(offline.is_err_and(|e| e.to_string().contains("Failed to download fake-catalog.yml")) == true);
    Ok(())
}

#[test]
fn test_install_writes_only_valid_catalogs() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    let config = tempfile::TempDir::new()?;
    let config_dir = config.path().join("new/config");
    let manager = manager_at(&config_dir);

    let v1 = write_catalog(source.path(), "valid v1");
    FAKE_CATALOG.install(&manager, &CatalogSource::uri(&v1))?;
    assert_eq!(fs::read_to_string(config_dir.join(FAKE_CATALOG.file_name))?, "valid v1");
    // Regression (SPEC-08): the source of a defaults catalog was not recorded.
    assert_eq!(FAKE_CATALOG.recorded_source(&config_dir).map(|manifest| manifest.uri), Some(v1));

    let broken = write_catalog(source.path(), "broken");
    assert!(FAKE_CATALOG.install(&manager, &CatalogSource::uri(&broken)).is_err() == true);
    assert_eq!(fs::read_to_string(config_dir.join(FAKE_CATALOG.file_name))?, "valid v1", "an invalid catalog is not installed");
    assert!(FAKE_CATALOG.install(&manager, &CatalogSource::uri(&config.path().join("missing").to_string_lossy())).is_err() == true);
    Ok(())
}

#[test]
fn test_install_reports_an_unwritable_config_dir() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_catalog(dir.path(), "valid");
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "a file")?;

    assert!(FAKE_CATALOG.install(&manager_at(&blocker), &CatalogSource::uri(&source)).is_err() == true);
    Ok(())
}

#[test]
fn test_verify_passes_when_the_installed_catalog_matches_its_source() -> anyhow::Result<()>
{
    let config = tempfile::TempDir::new()?;
    let source = write_catalog(config.path(), "valid");

    let source = CatalogSource::uri(&source);
    FAKE_CATALOG.verify(&manager_at(config.path()), Some(&source), &source, false)?;
    Ok(())
}

#[test]
fn test_verify_reports_the_first_issue() -> anyhow::Result<()>
{
    let verify = |installed: Option<&str>, remote: Option<&str>, strict: bool| -> anyhow::Result<String> {
        let config = tempfile::TempDir::new()?;
        let source = tempfile::TempDir::new()?;
        installed.map(|content| write_catalog(config.path(), content));
        remote.map(|content| write_catalog(source.path(), content));
        let uri = source.path().to_string_lossy().into_owned();
        let source = CatalogSource::uri(&uri);
        let result = FAKE_CATALOG.verify(&manager_at(config.path()), Some(&source), &source, strict);
        Ok(result.err().map(|e| e.to_string()).unwrap_or_default())
    };

    assert!(verify(None, Some("valid"), false)?.contains("cannot read local fake-catalog.yml") == true);
    assert!(verify(Some("broken"), Some("valid"), false)?.contains("local fake-catalog.yml is invalid") == true);
    // Regression (SPEC-08): an unreachable source failed agents and models --verify, but only warned in templates --verify.
    assert_eq!(verify(Some("valid"), None, false)?, "", "an unreachable source only warns");
    assert!(verify(Some("valid"), None, true)?.contains("cannot fetch source fake-catalog.yml") == true, "--strict fails on it");
    assert!(verify(Some("valid"), Some("broken"), false)?.contains("source fake-catalog.yml is invalid") == true);
    assert!(verify(Some("valid v1"), Some("valid v2"), false)?.contains("run slopctl fake --update") == true);
    Ok(())
}

// -- agent defaults --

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
    AGENT_CATALOG.verify(&manager, Some(&CatalogSource::uri(&source)), &CatalogSource::uri(&source), false)?;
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
    let result = AGENT_CATALOG.verify(&manager, Some(&CatalogSource::uri(&source)), &CatalogSource::uri(&source), false);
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
    AGENT_CATALOG.install(&manager, &CatalogSource::uri(&source))?;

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

    AGENT_CATALOG.install(&manager, &CatalogSource::uri("https://github.com/test/repo/tree/main/templates/v5"))?;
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
     default_model: llama3.2\n    api: ollama\n    max_tokens: 1024\n";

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
    MODEL_CATALOG.verify(&manager, Some(&CatalogSource::uri(&source)), &CatalogSource::uri(&source), false)?;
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
         default_model: llama4\n    api: ollama\n    max_tokens: 1024\n";
    std::fs::write(source_dir.path().join(MODEL_DEFAULTS_FILE), different)?;

    let source = source_dir.path().to_string_lossy().to_string();
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let result = MODEL_CATALOG.verify(&manager, Some(&CatalogSource::uri(&source)), &CatalogSource::uri(&source), false);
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
    MODEL_CATALOG.install(&manager, &CatalogSource::uri(&source))?;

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

    MODEL_CATALOG.install(&manager, &CatalogSource::uri("https://github.com/test/repo/tree/main/templates/v5"))?;
    raw.assert();
    assert_eq!(std::fs::read_to_string(config_dir.path().join(MODEL_DEFAULTS_FILE))?, TEST_MODEL_YAML);
    Ok(())
}

#[test]
fn test_list_models_catalog_shows_every_provider_setting_and_needs_a_catalog() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let mut manager = crate::test_support::manager(config_dir.path().to_path_buf());
    assert!(manager.list_models_catalog().is_err() == true, "a missing catalog is reported");

    let full = format!("{}    api_key_env: FAKE_API_KEY\n    headers:\n      fake-version: '7'\n", TEST_MODEL_YAML);
    std::fs::write(config_dir.path().join(MODEL_DEFAULTS_FILE), full)?;
    let captured = crate::test_support::capture(&mut manager);
    manager.list_models_catalog()?;

    let out = captured.out.text();
    for line in ["api: ollama", "max tokens: 1024", "api key env: FAKE_API_KEY", "header fake-version: 7"]
    {
        assert!(out.contains(line) == true, "{}: {}", line, out);
    }
    Ok(())
}

#[test]
fn test_fetch_takes_git_sources_with_ref_and_path() -> anyhow::Result<()>
{
    // Regression (SPEC-07): a git URL was read as a local path.
    let repo = tempfile::TempDir::new()?;
    let uri = crate::test_support::make_repo(repo.path(), &[("defaults/fake-catalog.yml", "valid from git")]);
    let github = crate::test_support::offline_github();

    let source = CatalogSource { path: Some("defaults"), ..CatalogSource::uri(&uri) };
    let (content, commit) = FAKE_CATALOG.fetch(&github, &source)?;
    assert_eq!(content, "valid from git");
    assert!(commit.is_some() == true, "a git source records its commit");
    let elsewhere = CatalogSource { path: Some("elsewhere"), ..CatalogSource::uri(&uri) };
    assert!(FAKE_CATALOG.fetch(&github, &elsewhere).is_err_and(|e| e.to_string().contains("Cannot read") && e.to_string().contains("fake-catalog.yml")) == true);
    let escaping = CatalogSource { path: Some("../outside"), ..CatalogSource::uri(&uri) };
    assert!(FAKE_CATALOG.fetch(&github, &escaping).is_err() == true);
    let missing_repo = format!("{}-missing", uri);
    assert!(FAKE_CATALOG.fetch(&github, &CatalogSource::uri(&missing_repo)).is_err() == true);
    Ok(())
}

#[test]
fn test_fetch_reads_the_catalog_from_an_archive() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let archive = crate::test_support::tarball(&[("starter/defaults/fake-catalog.yml", b"valid from archive")]);
    server.mock("GET", "/starter.tar.gz").with_body(archive).create();
    let github = crate::test_support::mock_github(&server);
    let uri = format!("{}/starter.tar.gz", server.url());

    let source = CatalogSource { path: Some("defaults"), ..CatalogSource::uri(&uri) };
    assert_eq!(FAKE_CATALOG.fetch(&github, &source)?, ("valid from archive".to_string(), None));
    let file = CatalogSource { path: Some("defaults/fake-catalog.yml"), ..CatalogSource::uri(&uri) };
    assert_eq!(FAKE_CATALOG.fetch(&github, &file)?.0, "valid from archive", "'path' may name the file itself");
    assert!(FAKE_CATALOG.fetch(&github, &CatalogSource::uri(&uri)).is_err_and(|e| e.to_string().contains("Cannot read")) == true);
    let offline = crate::test_support::offline_github();
    assert!(FAKE_CATALOG.fetch(&offline, &CatalogSource::uri("http://127.0.0.1:1/starter.tar.gz")).is_err() == true);
    Ok(())
}

#[test]
fn test_fetch_rejects_ref_and_path_where_they_do_not_apply() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let local = write_catalog(dir.path(), "valid");
    let github = crate::test_support::offline_github();

    let with_ref = CatalogSource { git_ref: Some("main"), ..CatalogSource::uri(&local) };
    assert!(FAKE_CATALOG.fetch(&github, &with_ref).is_err_and(|e| e.to_string().contains("'ref' only applies to git sources")) == true);
    let github_path = CatalogSource { path: Some("sub"), ..CatalogSource::uri("https://github.com/user/repo/tree/main/defaults") };
    assert!(FAKE_CATALOG.fetch(&github, &github_path).is_err_and(|e| e.to_string().contains("'path' does not apply")) == true);
    let escaping = CatalogSource { path: Some("../outside"), ..CatalogSource::uri(&local) };
    assert!(FAKE_CATALOG.fetch(&github, &escaping).is_err() == true);
    let below = tempfile::TempDir::new()?;
    fs::create_dir_all(below.path().join("sub"))?;
    write_catalog(&below.path().join("sub"), "valid below");
    let below_uri = below.path().to_string_lossy().into_owned();
    assert_eq!(FAKE_CATALOG.fetch(&github, &CatalogSource { path: Some("sub"), ..CatalogSource::uri(&below_uri) })?.0, "valid below");
    Ok(())
}

#[test]
fn test_verify_without_from_uses_the_recorded_source_and_notes_another_configured_one() -> anyhow::Result<()>
{
    // Regression (SPEC-08): --from was not remembered, so a later --verify compared with the configured source.
    let config = tempfile::TempDir::new()?;
    let fetched = tempfile::TempDir::new()?;
    let fetched_uri = write_catalog(fetched.path(), "valid fetched");
    let mut manager = manager_at(config.path());
    let captured = crate::test_support::capture(&mut manager);
    FAKE_CATALOG.install(&manager, &CatalogSource::uri(&fetched_uri))?;

    let configured = tempfile::TempDir::new()?;
    let configured_uri = write_catalog(configured.path(), "valid other");
    FAKE_CATALOG.verify(&manager, None, &CatalogSource::uri(&configured_uri), false)?;
    let out = captured.out.take();
    assert!(out.contains(&format!("fetched from {}; the configured source is {}", fetched_uri, configured_uri)) == true, "{}", out);
    FAKE_CATALOG.verify(&manager, None, &CatalogSource::uri(&fetched_uri), false)?;
    assert!(captured.out.take().contains("the configured source is") == false, "the recorded source is the configured one");

    fs::remove_file(config.path().join(FAKE_CATALOG.manifest))?;
    assert!(FAKE_CATALOG.verify(&manager, None, &CatalogSource::uri(&configured_uri), false).is_err() == true, "without a record the configured source is used");

    Ok(())
}
