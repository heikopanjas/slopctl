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
fn test_download_agent_defaults_from_url_via_hook() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let agent_yaml = b"version: 1\nagents:\n  - name: bogus\n    markers:\n      - .bogus\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: \
                           '$workspace/.bogus/skills'\n    reads_cross_client_skills: false\n";

    let _hook = github::set_test_hooks(Box::new(|_url| Ok(vec![])), Box::new(move |_url| Ok(agent_yaml.to_vec())));

    let dm = DownloadManager::new(config_dir.path().to_path_buf());
    dm.download_agent_defaults_from_url("https://github.com/test/repo/tree/main/templates/v5")?;

    assert!(config_dir.path().join(AGENT_DEFAULTS_FILE).exists() == true, "agent-defaults.yml must be written to config dir");
    Ok(())
}

#[test]
fn test_download_model_defaults_from_url_via_hook() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let model_yaml =
        b"version: 1\nproviders:\n  - name: ollama\n    endpoint: http://localhost:11434/api/chat\n    models_endpoint: http://localhost:11434/api/tags\n    \
              default_model: llama3.2\n";

    let _hook = github::set_test_hooks(Box::new(|_url| Ok(vec![])), Box::new(move |_url| Ok(model_yaml.to_vec())));

    let dm = DownloadManager::new(config_dir.path().to_path_buf());
    dm.download_model_defaults_from_url("https://github.com/test/repo/tree/main/templates/v5")?;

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
    let tarball = build_test_github_tarball("fake-skill", b"# Fake skill\n");

    let _tarball_hook = github::set_tarball_test_hook(Box::new(move |_owner, _repo, _branch| Ok(tarball.clone())));
    let _hooks = github::set_test_hooks(Box::new(|_url| panic!("list_directory_contents must not be called during tarball skill cache")), Box::new(|_url| Ok(vec![])));

    let dm = DownloadManager::new(config_dir.path().to_path_buf());
    let mut cache = github::RepoTarballCache::new();
    dm.download_url_skill_to_cache(&mut cache, "https://github.com/user/repo/tree/main")?;

    assert!(config_dir.path().join("skills/fake-skill/SKILL.md").exists() == true);
    Ok(())
}

#[test]
fn test_copy_template_skill_from_tarball_via_hook() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let tarball = build_test_github_tarball_at("templates/v5/skills/fake-skill/SKILL.md", b"# Fake skill\n");

    let _tarball_hook = github::set_tarball_test_hook(Box::new(move |_owner, _repo, _branch| Ok(tarball.clone())));

    let parsed = github::GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "templates/v5".into() };

    let dm = DownloadManager::new(config_dir.path().to_path_buf());
    let mut cache = github::RepoTarballCache::new();
    dm.copy_template_skill_from_tarball(&mut cache, &parsed, "skills/fake-skill")?;

    assert!(config_dir.path().join("skills/fake-skill/SKILL.md").exists() == true);
    Ok(())
}

/// Builds a GitHub-style tarball containing a file at `repo_relative_path`
fn build_test_github_tarball_at(repo_relative_path: &str, content: &[u8]) -> Vec<u8>
{
    use flate2::{Compression, write::GzEncoder};

    let gz = GzEncoder::new(Vec::new(), Compression::default());
    let mut builder = tar::Builder::new(gz);
    let path = format!("owner-repo-deadbeef/{}", repo_relative_path);
    let mut header = tar::Header::new_gnu();
    header.set_size(content.len() as u64);
    header.set_mode(0o644);
    header.set_entry_type(tar::EntryType::Regular);
    header.set_cksum();
    builder.append_data(&mut header, &path, content).expect("append file to tarball");
    builder.finish().expect("finish tarball");
    builder.into_inner().expect("unwrap gzip encoder").finish().expect("finish gzip")
}

/// Builds a GitHub-style tarball with a skill directory at the repository root
fn build_test_github_tarball(skill_name: &str, skill_content: &[u8]) -> Vec<u8>
{
    build_test_github_tarball_at(&format!("{}/SKILL.md", skill_name), skill_content)
}
