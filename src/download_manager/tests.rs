use std::fs;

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
fn test_collect_url_skill_sources_collects_urls()
{
    let mut config = empty_config();
    config.skills = vec![make_skill("local", "skills/local-skill"), make_skill("remote", "https://github.com/user/repo")];

    let sources: Vec<&str> = config.url_skill_sources().into_iter().collect();
    assert_eq!(sources, vec!["https://github.com/user/repo"]);
}

#[test]
fn test_download_url_skill_to_cache_uses_no_list_hook() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let tarball = crate::test_support::github_tarball_with_skill("fake-skill", b"# Fake skill\n");

    let mut server = mockito::Server::new();
    let api = server.mock("GET", "/repos/user/repo/tarball/main").with_body(tarball).expect(1).create();

    let dm = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server), crate::test_support::silent_ui());
    let mut cache = github::RepoTarballCache::new();
    dm.download_url_skill_to_cache(&mut cache, "https://github.com/user/repo/tree/main")?;
    api.assert();

    assert!(config_dir.path().join("skills/fake-skill/SKILL.md").exists() == true);
    Ok(())
}

/// Catalog whose top-level skills come from `urls`
fn config_with_url_skills(urls: &[&str]) -> TemplateConfig
{
    let mut config = empty_config();
    config.skills = urls.iter().map(|url| make_skill("remote", url)).collect();
    config
}

#[test]
fn test_cache_url_skills_downloads_each_url_once_and_records_its_skills() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let mut server = mockito::Server::new();
    let tarball = server
        .mock("GET", "/repos/user/repo/tarball/main")
        .with_body(crate::test_support::github_tarball_at("skills/fake-skill/SKILL.md", b"# Fake skill\n"))
        .expect(1)
        .create();
    let dm = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server), crate::test_support::silent_ui());
    let url = "https://github.com/user/repo/tree/main/skills";

    let names = dm.cache_url_skills(&mut github::RepoTarballCache::new(), &config_with_url_skills(&[url, url]))?;
    tarball.assert();
    assert_eq!(names.get(url), Some(&vec!["fake-skill".to_string()]));
    assert!(config_dir.path().join("skills/fake-skill/SKILL.md").is_file() == true);
    Ok(())
}

#[test]
fn test_cache_url_skills_records_urls_without_skills() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let mut server = mockito::Server::new();
    let _tarball = server.mock("GET", "/repos/user/repo/tarball/main").with_body(crate::test_support::github_tarball_at("README.md", b"# Repo\n")).create();
    let dm = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server), crate::test_support::silent_ui());

    let names = dm.cache_url_skills(&mut github::RepoTarballCache::new(), &config_with_url_skills(&["https://github.com/user/repo"]))?;
    assert_eq!(names.get("https://github.com/user/repo"), Some(&Vec::new()));
    Ok(())
}

#[test]
fn test_cache_url_skills_reports_invalid_urls_and_failed_downloads_and_copies() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let offline = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::offline_github(), crate::test_support::silent_ui());
    let cache = |dm: &DownloadManager, url: &str| dm.cache_url_skills(&mut github::RepoTarballCache::new(), &config_with_url_skills(&[url]));

    assert!(cache(&offline, "https://example.com/skills").is_err_and(|e| e.to_string().contains("Invalid GitHub URL")) == true);
    assert!(cache(&offline, "https://github.com/user/repo").is_err() == true, "the tarball cannot be downloaded");

    let mut server = mockito::Server::new();
    let _tarball =
        server.mock("GET", "/repos/user/repo/tarball/main").with_body(crate::test_support::github_tarball_with_skill("fake-skill", b"# Fake skill\n")).create();
    fs::write(config_dir.path().join("skills"), "a file where the skills directory belongs")?;
    let online = DownloadManager::new(config_dir.path().to_path_buf(), crate::test_support::mock_github(&server), crate::test_support::silent_ui());
    assert!(cache(&online, "https://github.com/user/repo").is_err() == true, "the skill cannot be copied");
    Ok(())
}
