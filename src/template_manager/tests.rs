mod integration;

use super::*;

#[test]
fn test_download_or_copy_templates_local_missing_templates_yml_errors() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    fs::write(source.path().join("stray.md"), "# not a catalog\n")?;

    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let result = manager.download_or_copy_templates(&source.path().to_string_lossy());

    assert!(result.is_err() == true);
    assert!(result.unwrap_err().to_string().contains("templates.yml") == true);
    assert!(config_dir.path().join("stray.md").exists() == false, "nothing must be copied when validation fails");
    Ok(())
}

#[test]
fn test_download_or_copy_templates_local_invalid_yaml_errors() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    fs::write(source.path().join("templates.yml"), "languages: [not, a, map\n")?;

    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let result = manager.download_or_copy_templates(&source.path().to_string_lossy());

    assert!(result.is_err() == true);
    assert!(result.unwrap_err().to_string().contains("Invalid templates.yml") == true);
    Ok(())
}

#[test]
fn test_download_or_copy_templates_local_valid_source_copies() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    fs::write(source.path().join("templates.yml"), "version: 5\nlanguages: {}\n")?;
    fs::write(source.path().join("AGENTS.md"), "# Template\n")?;

    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    manager.download_or_copy_templates(&source.path().to_string_lossy())?;

    assert!(config_dir.path().join("templates.yml").exists() == true);
    assert!(config_dir.path().join("AGENTS.md").exists() == true);
    Ok(())
}

#[test]
fn test_download_or_copy_templates_local_refetch_drops_stale_files() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    let cache_root = tempfile::TempDir::new()?;
    let config_dir = cache_root.path().join("templates");
    fs::write(source.path().join("templates.yml"), "version: 5\nlanguages: {}\n")?;
    fs::create_dir_all(source.path().join("skills/review"))?;
    fs::write(source.path().join("skills/review/SKILL.md"), "# Review\n")?;
    fs::write(source.path().join("skills/review/old.md"), "# Dropped upstream\n")?;

    let manager = crate::test_support::manager(config_dir.clone());
    manager.download_or_copy_templates(&source.path().to_string_lossy())?;
    fs::write(config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "version: 1\nagents: []\n")?;

    fs::remove_file(source.path().join("skills/review/old.md"))?;
    manager.download_or_copy_templates(&source.path().to_string_lossy())?;

    assert!(config_dir.join("skills/review/SKILL.md").exists() == true);
    assert!(config_dir.join("skills/review/old.md").exists() == false, "files dropped upstream must leave the cache");
    assert!(config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE).exists() == true, "agent defaults have their own update path");
    assert_eq!(fs::read_dir(cache_root.path())?.count(), 1, "no staging leftovers next to the cache");
    Ok(())
}

#[test]
fn test_download_or_copy_templates_failed_fetch_keeps_existing_cache() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    let cache_root = tempfile::TempDir::new()?;
    let config_dir = cache_root.path().join("templates");
    fs::write(source.path().join("templates.yml"), "version: 5\nlanguages: {}\n")?;

    let manager = crate::test_support::manager(config_dir.clone());
    manager.download_or_copy_templates(&source.path().to_string_lossy())?;
    fs::write(source.path().join("templates.yml"), "languages: [broken\n")?;

    assert!(manager.download_or_copy_templates(&source.path().to_string_lossy()).is_err() == true);
    assert_eq!(fs::read_to_string(config_dir.join("templates.yml"))?, "version: 5\nlanguages: {}\n");
    Ok(())
}

#[test]
fn test_extract_skill_name_from_bogus_path()
{
    let path = PathBuf::from("/home/user/project/.bogus/skills/my-skill/SKILL.md");
    assert_eq!(TemplateManager::extract_skill_name_from_path(&path), Some("my-skill".to_string()));
}

#[test]
fn test_extract_skill_name_from_fake_path()
{
    let path = PathBuf::from("/home/user/project/.fake/skills/code-review/SKILL.md");
    assert_eq!(TemplateManager::extract_skill_name_from_path(&path), Some("code-review".to_string()));
}

#[test]
fn test_extract_skill_name_nested_file()
{
    let path = PathBuf::from("/project/.bogus/skills/my-skill/scripts/setup.sh");
    assert_eq!(TemplateManager::extract_skill_name_from_path(&path), Some("my-skill".to_string()));
}

#[test]
fn test_extract_skill_name_no_skills_segment()
{
    let path = PathBuf::from("/project/.bogus/commands/my-prompt.md");
    assert_eq!(TemplateManager::extract_skill_name_from_path(&path), None);
}

#[test]
fn test_extract_skill_name_skills_as_last_component()
{
    let path = PathBuf::from("/project/.bogus/skills");
    assert_eq!(TemplateManager::extract_skill_name_from_path(&path), None);
}

#[test]
fn test_skill_root_from_nested_path()
{
    let path = PathBuf::from("/project/.bogus/skills/my-skill/references/topic.md");
    assert_eq!(TemplateManager::skill_root_from_path(&path), Some(PathBuf::from("/project/.bogus/skills/my-skill")));
}

#[test]
fn test_skill_root_from_non_skill_path()
{
    let path = PathBuf::from("/project/.bogus/commands/my-prompt.md");
    assert_eq!(TemplateManager::skill_root_from_path(&path), None);
}

#[test]
fn test_new_resolves_cache_and_global_config_dirs_from_environment() -> anyhow::Result<()>
{
    let _lock = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // new() reads the working directory, so hold the cwd lock to keep it stable
    let _cwd = crate::test_support::cwd_test_guard();
    let cache = tempfile::TempDir::new()?;
    let config = tempfile::TempDir::new()?;
    unsafe { std::env::set_var("XDG_CACHE_HOME", cache.path()) };
    unsafe { std::env::set_var("XDG_CONFIG_HOME", config.path()) };

    let manager = TemplateManager::new();

    unsafe { std::env::remove_var("XDG_CACHE_HOME") };
    unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
    let manager = manager?;
    assert_eq!(manager.config_dir, cache.path().join("slopctl").join("templates"));
    assert_eq!(manager.global_dir, Some(config.path().join("slopctl")));
    assert_eq!(manager.workspace, std::env::current_dir()?);
    assert_eq!(manager.home, dirs::home_dir().unwrap_or_default());
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_new_fails_when_the_working_directory_is_gone() -> anyhow::Result<()>
{
    let _guard = crate::test_support::cwd_test_guard();
    let doomed = tempfile::TempDir::new()?;
    std::env::set_current_dir(doomed.path())?;
    let path = doomed.path().to_path_buf();
    drop(doomed);

    let result = TemplateManager::new();
    assert!(path.exists() == false);
    assert!(result.is_err() == true, "a deleted working directory cannot be the workspace");
    Ok(())
}
