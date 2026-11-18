use super::*;
use crate::bom::SkillDefinition;

fn make_skill(_name: &str, source: &str) -> SkillDefinition
{
    SkillDefinition { source: source.to_string(), target: None }
}

fn empty_config() -> TemplateConfig
{
    serde_yaml::from_str("version: 5\nlanguages: {}").unwrap()
}

#[test]
fn test_collect_local_skill_sources_empty()
{
    let config = empty_config();
    let sources = DownloadManager::collect_local_skill_sources(&config);
    assert!(sources.is_empty() == true);
}

#[test]
fn test_collect_local_skill_sources_top_level()
{
    let mut config = empty_config();
    config.skills = vec![make_skill("git-workflow", "skills/git-workflow"), make_skill("semver", "skills/semantic-versioning")];

    let sources = DownloadManager::collect_local_skill_sources(&config);
    assert_eq!(sources, vec!["skills/git-workflow", "skills/semantic-versioning"]);
}

#[test]
fn test_collect_local_skill_sources_skips_urls()
{
    let mut config = empty_config();
    config.skills = vec![make_skill("local", "skills/local-skill"), make_skill("remote", "https://github.com/user/repo")];

    let sources = DownloadManager::collect_local_skill_sources(&config);
    assert_eq!(sources, vec!["skills/local-skill"]);
}

#[test]
fn test_collect_local_skill_sources_deduplicates()
{
    let mut config = empty_config();
    config.skills = vec![make_skill("git-workflow", "skills/git-workflow")];
    config.agents.insert("bogus".to_string(), crate::bom::AgentConfig { skills: vec![make_skill("git-workflow-agent", "skills/git-workflow")], ..Default::default() });

    let sources = DownloadManager::collect_local_skill_sources(&config);
    assert_eq!(sources, vec!["skills/git-workflow"]);
}

#[test]
fn test_collect_local_skill_sources_all_sections()
{
    let mut config = empty_config();
    config.skills = vec![make_skill("top", "skills/top-skill")];
    config.agents.insert("bogus".to_string(), crate::bom::AgentConfig { skills: vec![make_skill("agent", "skills/agent-skill")], ..Default::default() });
    config.languages.insert("Rust++".to_string(), crate::bom::LanguageConfig { skills: vec![make_skill("lang", "skills/lang-skill")], ..Default::default() });
    config.shared.insert("CppScript".to_string(), crate::bom::SharedConfig { skills: vec![make_skill("shared", "skills/shared-skill")], ..Default::default() });

    let sources = DownloadManager::collect_local_skill_sources(&config);
    assert_eq!(sources.len(), 4);
    assert!(sources.contains(&"skills/top-skill".to_string()) == true);
    assert!(sources.contains(&"skills/agent-skill".to_string()) == true);
    assert!(sources.contains(&"skills/lang-skill".to_string()) == true);
    assert!(sources.contains(&"skills/shared-skill".to_string()) == true);
}

#[test]
fn test_download_agent_defaults_from_url_via_mock_server() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let agent_yaml = b"version: 1\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                           '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n";

    let mut server = mockito::Server::new();
    let raw = server.mock("GET", "/test/repo/main/templates/v5/agent-defaults.yml").with_body(agent_yaml).create();

    let dm = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server));
    dm.download_agent_defaults_from_url("https://github.com/test/repo/tree/main/templates/v5")?;
    raw.assert();

    assert!(config_dir.path().join(AGENT_DEFAULTS_FILE).exists() == true, "agent-defaults.yml must be written to config dir");
    Ok(())
}

#[test]
fn test_download_model_defaults_from_url_via_mock_server() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let model_yaml =
        b"version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
              default_model: llama3.2\n";

    let mut server = mockito::Server::new();
    let raw = server.mock("GET", "/test/repo/main/templates/v5/model-defaults.yml").with_body(model_yaml).create();

    let dm = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server));
    dm.download_model_defaults_from_url("https://github.com/test/repo/tree/main/templates/v5")?;
    raw.assert();

    assert!(config_dir.path().join(MODEL_DEFAULTS_FILE).exists() == true, "model-defaults.yml must be written to config dir");
    Ok(())
}

#[test]
fn test_collect_url_skill_sources_collects_urls()
{
    let mut config = empty_config();
    config.skills = vec![make_skill("local", "skills/local-skill"), make_skill("remote", "https://github.com/user/repo")];

    let sources = DownloadManager::collect_url_skill_sources(&config);
    assert_eq!(sources, vec!["https://github.com/user/repo"]);
}

#[test]
fn test_download_url_skill_to_cache_uses_no_list_hook() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let tarball = crate::test_support::github_tarball_with_skill("fake-skill", b"# Fake skill\n");

    let mut server = mockito::Server::new();
    let api = server.mock("GET", "/repos/user/repo/tarball/main").with_body(tarball).expect(1).create();

    let dm = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server));
    let mut cache = github::RepoTarballCache::new();
    dm.download_url_skill_to_cache(&mut cache, "https://github.com/user/repo/tree/main")?;
    api.assert();

    assert!(config_dir.path().join("skills/fake-skill/SKILL.md").exists() == true);
    Ok(())
}

#[test]
fn test_copy_template_skill_from_tarball_via_mock_server() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let tarball = crate::test_support::github_tarball_at("templates/v5/skills/fake-skill/SKILL.md", b"# Fake skill\n");

    let mut server = mockito::Server::new();
    let api = server.mock("GET", "/repos/user/repo/tarball/main").with_body(tarball).expect(1).create();

    let parsed = github::GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "templates/v5".into() };

    let dm = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server));
    let mut cache = github::RepoTarballCache::new();
    dm.copy_template_skill_from_tarball(&mut cache, &parsed, "skills/fake-skill")?;
    api.assert();

    assert!(config_dir.path().join("skills/fake-skill/SKILL.md").exists() == true);
    Ok(())
}
