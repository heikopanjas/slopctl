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

    let manager = TemplateManager::new(crate::test_support::silent_ui());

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

    let result = TemplateManager::new(crate::test_support::silent_ui());
    assert!(path.exists() == false);
    assert!(result.is_err() == true, "a deleted working directory cannot be the workspace");
    Ok(())
}

/// Writes a minimal catalog into `dir`, with `extra` appended to `templates.yml`
fn write_catalog(dir: &Path, extra: &str) -> anyhow::Result<()>
{
    fs::create_dir_all(dir)?;
    fs::write(dir.join("templates.yml"), format!("version: 5\nlanguages: {{}}\n{}", extra))?;
    fs::write(dir.join("AGENTS.md"), "# Template\n")?;
    Ok(())
}

#[test]
fn test_fetch_layers_skips_cached_layers_previews_dry_runs_and_reports_failures() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    write_catalog(source.path(), "id: fake-layer\n")?;
    let config_dir = tempfile::TempDir::new()?;
    let manager = crate::test_support::manager(config_dir.path().join("templates"));
    let mut config = crate::Config::load_workspace(&manager.workspace)?;
    config.templates.layers = vec![crate::config::LayerSpec { id: "fake-layer".into(), uri: source.path().to_string_lossy().into_owned(), ..Default::default() }];
    config.save_workspace(&manager.workspace)?;
    let layer_dir = template_layer::layer_cache_dir(&manager.config_dir, "fake-layer");

    manager.fetch_layers(true, true)?;
    assert!(layer_dir.exists() == false, "a dry run fetches nothing");
    manager.fetch_layers(true, false)?;
    assert!(layer_dir.join("templates.yml").is_file() == true);
    fs::remove_file(source.path().join("templates.yml"))?;
    manager.fetch_layers(true, false)?;
    assert!(manager.fetch_layers(false, false).is_err() == true, "a forced refetch of a broken source fails");

    fs::write(crate::Config::get_workspace_path(&manager.workspace), "templates: [broken")?;
    assert!(manager.fetch_layers(false, false).is_err() == true, "an unreadable layer configuration is reported");
    Ok(())
}

#[test]
fn test_try_migrate_tracker_counts_migrates_and_reports_broken_legacy_files() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let manager = crate::test_support::manager(config_dir.path().to_path_buf());
    let workspace = &manager.workspace;
    fs::create_dir_all(workspace)?;
    let canonical = fs::canonicalize(workspace)?;
    let legacy = file_tracker::legacy_tracker_path(&manager.config_dir);
    let entry = |workspace: &Path| {
        serde_json::json!({
            "original_sha": "sha", "template_version": 5, "installed_date": "2026-01-01T00:00:00+00:00",
            "lang": "Rust++", "category": "main", "workspace": workspace.to_string_lossy()
        })
    };

    fs::write(&legacy, serde_json::json!({ "/elsewhere/AGENTS.md": entry(Path::new("/elsewhere")) }).to_string())?;
    assert_eq!(manager.try_migrate_tracker(workspace, true)?, 0, "entries of other workspaces stay");

    fs::write(&legacy, serde_json::json!({ canonical.join("AGENTS.md").to_string_lossy(): entry(&canonical) }).to_string())?;
    assert_eq!(manager.try_migrate_tracker(workspace, false)?, 1, "a dry run only reports");
    assert!(TemplateManager::is_workspace_initialized(workspace) == false);
    assert_eq!(manager.try_migrate_tracker(workspace, true)?, 1);
    assert!(TemplateManager::is_workspace_initialized(workspace) == true);

    let other = crate::test_support::manager_in(config_dir.path().to_path_buf(), config_dir.path().join("other"));
    assert!(legacy.exists() == false, "the emptied legacy file is removed");
    fs::create_dir_all(&legacy)?;
    assert!(other.try_migrate_tracker(&other.workspace, true).is_err() == true, "an unreadable legacy file is reported");
    Ok(())
}

#[test]
fn test_fetch_catalog_reports_unusable_cache_locations() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    write_catalog(source.path(), "")?;
    let root = tempfile::TempDir::new()?;
    let blocker = root.path().join("blocker");
    fs::write(&blocker, "a file")?;
    let github = crate::test_support::offline_github();
    let uri = source.path().to_string_lossy().into_owned();

    assert!(fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri(&uri), &blocker.join("templates"), &github).is_err() == true, "the parent is a file");
    assert!(fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri(&uri), &blocker, &github).is_err() == true, "the cache is a file");
    assert_eq!(fs::read_to_string(&blocker)?, "a file");
    Ok(())
}

#[test]
fn test_fetch_catalog_keeps_shipped_defaults_and_carries_over_missing_ones() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    write_catalog(source.path(), "")?;
    fs::write(source.path().join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "shipped")?;
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    fs::create_dir_all(&dest)?;
    fs::write(dest.join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "old")?;
    fs::write(dest.join(crate::model_defaults::MODEL_DEFAULTS_FILE), "kept")?;

    fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri(&source.path().to_string_lossy()), &dest, &crate::test_support::offline_github())?;
    assert_eq!(fs::read_to_string(dest.join(crate::agent_defaults::AGENT_DEFAULTS_FILE))?, "shipped");
    assert_eq!(fs::read_to_string(dest.join(crate::model_defaults::MODEL_DEFAULTS_FILE))?, "kept");
    Ok(())
}

#[test]
fn test_swap_dirs_rolls_back_a_failed_swap() -> anyhow::Result<()>
{
    let root = tempfile::TempDir::new()?;
    let (staging, dest, retired) = (root.path().join("staging"), root.path().join("dest"), root.path().join("retired"));
    for (dir, content) in [(&staging, "new"), (&dest, "old")]
    {
        fs::create_dir_all(dir)?;
        fs::write(dir.join("file"), content)?;
    }
    fs::create_dir_all(&retired)?;

    let refuse_all: fn(&Path, &Path) -> std::io::Result<()> = |_, _| Err(std::io::Error::other("rename refused"));
    assert!(swap_dirs(&staging, &dest, &retired, refuse_all).is_err() == true);
    assert_eq!(fs::read_to_string(dest.join("file"))?, "old");

    let refuse_staging: fn(&Path, &Path) -> std::io::Result<()> = |from, to| {
        if from.ends_with("staging")
        {
            Err(std::io::Error::other("rename refused"))
        }
        else
        {
            fs::rename(from, to)
        }
    };
    let error = swap_dirs(&staging, &dest, &retired, refuse_staging).err().map(|e| e.to_string());
    assert_eq!(error.as_deref(), Some("rename refused"));
    assert_eq!(fs::read_to_string(dest.join("file"))?, "old", "the old cache is moved back");
    Ok(())
}

#[test]
fn test_fetch_catalog_clones_git_sources_and_records_the_commit() -> anyhow::Result<()>
{
    let origin = tempfile::TempDir::new()?;
    let url = crate::git::tests::make_repo(origin.path(), &[("catalog/templates.yml", "version: 5\nlanguages: {}\n"), ("catalog/AGENTS.md", "# Template\n")]);
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    let source = CatalogSource { uri: &url, git_ref: Some("main"), path: Some("catalog"), expected_id: None };

    fetch_catalog(&crate::test_support::silent_ui(), &source, &dest, &crate::test_support::offline_github())?;
    assert!(dest.join("AGENTS.md").is_file() == true);
    assert!(dest.join(".git").exists() == false, "git metadata stays out of the cache");
    let manifest = SourceManifest::read(&dest)?.ok_or_else(|| anyhow::anyhow!("no manifest"))?;
    assert_eq!(manifest.commit, Some(crate::git::remote_commit(&url, Some("main"))?));

    let missing_ref = CatalogSource { git_ref: Some("no-such-branch"), ..source };
    assert!(fetch_catalog(&crate::test_support::silent_ui(), &missing_ref, &dest, &crate::test_support::offline_github()).is_err() == true);
    let missing_path = CatalogSource { path: Some("missing"), ..source };
    assert!(fetch_catalog(&crate::test_support::silent_ui(), &missing_path, &dest, &crate::test_support::offline_github()).is_err() == true);
    Ok(())
}

#[test]
fn test_fetch_catalog_downloads_github_tree_urls_as_one_tarball() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let tarball = server
        .mock("GET", "/repos/user/repo/tarball/main")
        .with_body(crate::test_support::github_tarball_at("templates/v5/templates.yml", b"version: 5\nlanguages: {}\n"))
        .expect(1)
        .create();
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    let github = crate::test_support::mock_github(&server);

    fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri("https://github.com/user/repo/tree/main/templates/v5"), &dest, &github)?;
    tarball.assert();
    assert_eq!(fs::read_to_string(dest.join("templates.yml"))?, "version: 5\nlanguages: {}\n");

    let with_ref = CatalogSource { git_ref: Some("main"), ..CatalogSource::uri("https://github.com/user/repo") };
    assert!(fetch_catalog(&crate::test_support::silent_ui(), &with_ref, &dest, &github).is_err_and(|e| e.to_string().contains("only apply to git sources")) == true);
    let not_github = fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri("https://example.com/catalog"), &dest, &github);
    assert!(not_github.is_err_and(|e| e.to_string().contains("Invalid GitHub URL")) == true);
    assert!(
        fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri("http://github.com/user/repo"), &dest, &crate::test_support::offline_github()).is_err() ==
            true
    );
    let no_catalog = fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri("https://github.com/user/repo/tree/main/elsewhere"), &dest, &github);
    assert!(no_catalog.is_err_and(|e| e.to_string().contains("does not exist")) == true);
    Ok(())
}

#[test]
fn test_fetch_catalog_rejects_invalid_local_sources() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    write_catalog(source.path(), "")?;
    let uri = source.path().to_string_lossy().into_owned();
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    let github = crate::test_support::offline_github();
    let fetch = |source: CatalogSource| fetch_catalog(&crate::test_support::silent_ui(), &source, &dest, &github).err().map(|e| e.to_string()).unwrap_or_default();

    assert!(fetch(CatalogSource { git_ref: Some("main"), ..CatalogSource::uri(&uri) }).contains("'ref' only applies to git sources"));
    assert!(fetch(CatalogSource { path: Some("../outside"), ..CatalogSource::uri(&uri) }).contains("must stay inside"));
    assert!(fetch(CatalogSource { path: Some("missing"), ..CatalogSource::uri(&uri) }).contains("does not exist"));
    fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource { path: Some("."), ..CatalogSource::uri(&uri) }, &dest, &github)?;
    assert!(dest.join("AGENTS.md").is_file() == true, "'.' names the source root");

    fs::write(source.path().join("templates.yml"), "version: 5\nlanguages: {}\nskills:\n  - source: https://github.com/user/skills\n")?;
    assert!(fetch(CatalogSource::uri(&uri)).is_empty() == false, "a URL skill that cannot be downloaded fails the fetch");
    assert!(fs::read_to_string(dest.join("templates.yml"))?.contains("skills:") == false, "the previous cache stays");
    Ok(())
}

#[test]
fn test_fetch_catalog_reports_unreadable_catalogs_and_manifests() -> anyhow::Result<()>
{
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    let github = crate::test_support::offline_github();

    let unreadable = tempfile::TempDir::new()?;
    fs::create_dir_all(unreadable.path().join("templates.yml"))?;
    assert!(
        fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri(&unreadable.path().to_string_lossy()), &dest, &github).is_err() == true,
        "templates.yml is a directory"
    );

    let manifest_blocker = tempfile::TempDir::new()?;
    write_catalog(manifest_blocker.path(), "")?;
    fs::create_dir_all(manifest_blocker.path().join(template_layer::SOURCE_MANIFEST_FILE))?;
    assert!(
        fetch_catalog(&crate::test_support::silent_ui(), &CatalogSource::uri(&manifest_blocker.path().to_string_lossy()), &dest, &github).is_err() == true,
        "the manifest cannot be written"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_fetch_catalog_reports_files_it_cannot_copy() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    write_catalog(source.path(), "")?;
    std::os::unix::fs::symlink(source.path().join("missing.md"), source.path().join("dangling.md"))?;
    let cache = tempfile::TempDir::new()?;

    let result = fetch_catalog(
        &crate::test_support::silent_ui(),
        &CatalogSource::uri(&source.path().to_string_lossy()),
        &cache.path().join("templates"),
        &crate::test_support::offline_github()
    );
    assert!(result.is_err() == true, "a dangling symlink cannot be copied");
    Ok(())
}
