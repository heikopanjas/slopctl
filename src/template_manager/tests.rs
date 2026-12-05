mod integration;

use super::*;
use crate::bom::{SkillDefinition, TemplateConfig};

/// Manager whose only role is to fetch with `github`: silent output and the fixed test clock
fn fetcher(github: &crate::github::GitHub) -> TemplateManager
{
    TemplateManager { github: github.clone(), ..crate::test_support::manager(std::env::temp_dir()) }
}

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
    fs::write(config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "version: 2\nagents: []\n")?;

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
fn test_new_reads_the_process_environment_and_clock() -> anyhow::Result<()>
{
    // new() reads the working directory, so hold the cwd lock to keep it stable
    let _cwd = crate::test_support::cwd_test_guard();
    let manager = TemplateManager::new(crate::test_support::silent_ui())?;

    // No test sets environment variables, so reading them here cannot race.
    let home = dirs::home_dir().unwrap_or_default();
    assert_eq!(manager.config_dir, crate::utils::global_cache_dir(&home, std::env::var("XDG_CACHE_HOME").ok()));
    assert_eq!(manager.global_dir, Some(crate::config::Config::get_global_dir(&home, std::env::var("XDG_CONFIG_HOME").ok())));
    assert_eq!(manager.workspace, std::env::current_dir()?);
    assert_eq!((manager.env)("PATH"), std::env::var("PATH").ok(), "the lookup reads the process environment");
    assert!(chrono::DateTime::parse_from_rfc3339(&(manager.now)()).is_ok() == true, "the clock reports RFC 3339 timestamps");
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

    manager.fetch_layers(false, true)?;
    assert!(layer_dir.exists() == false, "a dry run fetches nothing");
    // Regression (SPEC-29): init --dry-run went on with an unfetched layer and failed in the loader.
    let init_preview = manager.fetch_layers(true, true);
    assert!(init_preview.is_err_and(|e| e.to_string().contains("a dry run does not fetch it")) == true);
    manager.fetch_layers(true, false)?;
    manager.fetch_layers(true, true)?;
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
    assert_eq!(manager.try_migrate_tracker(true)?, 0, "entries of other workspaces stay");

    fs::write(&legacy, serde_json::json!({ canonical.join("AGENTS.md").to_string_lossy(): entry(&canonical) }).to_string())?;
    assert_eq!(manager.try_migrate_tracker(false)?, 1, "a dry run only reports");
    assert!(TemplateManager::is_workspace_initialized(workspace) == false);
    assert_eq!(manager.try_migrate_tracker(true)?, 1);
    assert!(TemplateManager::is_workspace_initialized(workspace) == true);

    let other = crate::test_support::manager_in(config_dir.path().to_path_buf(), config_dir.path().join("other"));
    assert!(legacy.exists() == false, "the emptied legacy file is removed");
    fs::create_dir_all(&legacy)?;
    assert!(other.try_migrate_tracker(true).is_err() == true, "an unreadable legacy file is reported");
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

    assert!(fetch_catalog(&fetcher(&github), &CatalogSource::uri(&uri), &blocker.join("templates")).is_err() == true, "the parent is a file");
    assert!(fetch_catalog(&fetcher(&github), &CatalogSource::uri(&uri), &blocker).is_err() == true, "the cache is a file");
    assert_eq!(fs::read_to_string(&blocker)?, "a file");
    Ok(())
}

#[test]
fn test_fetch_catalog_keeps_the_baselines_defaults_and_takes_a_layers_own() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    write_catalog(source.path(), "")?;
    fs::write(source.path().join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "shipped")?;
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    fs::create_dir_all(&dest)?;
    fs::write(dest.join(crate::agent_defaults::AGENT_DEFAULTS_FILE), "old")?;
    fs::write(dest.join(crate::model_defaults::MODEL_DEFAULTS_FILE), "kept")?;

    // Regression (SPEC-07): the baseline's own agent-defaults.yml replaced the one from agents.uri;
    // refreshing the defaults catalogs is refresh_defaults' job.
    let uri = source.path().to_string_lossy().into_owned();
    fetch_catalog(&fetcher(&crate::test_support::offline_github()), &CatalogSource::uri(&uri), &dest)?;
    assert_eq!(fs::read_to_string(dest.join(crate::agent_defaults::AGENT_DEFAULTS_FILE))?, "old");
    assert_eq!(fs::read_to_string(dest.join(crate::model_defaults::MODEL_DEFAULTS_FILE))?, "kept");
    let manifest = crate::template_layer::SourceManifest::read(&dest)?.ok_or_else(|| anyhow::anyhow!("no manifest"))?;
    assert_eq!(manifest.ships, [crate::agent_defaults::AGENT_DEFAULTS_FILE], "the baseline records what it ships");
    assert!(manifest.content_hash.is_some() == true, "a local source is hashed");

    // A layer's own agent-defaults.yml replaces its cached one.
    let templates = source.path().join("templates.yml");
    fs::write(&templates, format!("id: team\n{}", fs::read_to_string(&templates)?))?;
    let layer = CatalogSource { expected_id: Some("team"), ..CatalogSource::uri(&uri) };
    fetch_catalog(&fetcher(&crate::test_support::offline_github()), &layer, &dest)?;
    assert_eq!(fs::read_to_string(dest.join(crate::agent_defaults::AGENT_DEFAULTS_FILE))?, "shipped");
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
    let url = crate::test_support::make_repo(origin.path(), &[("catalog/templates.yml", "version: 5\nlanguages: {}\n"), ("catalog/AGENTS.md", "# Template\n")]);
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    let source = CatalogSource { uri: &url, git_ref: Some("main"), path: Some("catalog"), expected_id: None };

    fetch_catalog(&fetcher(&crate::test_support::offline_github()), &source, &dest)?;
    assert!(dest.join("AGENTS.md").is_file() == true);
    assert!(dest.join(".git").exists() == false, "git metadata stays out of the cache");
    let manifest = SourceManifest::read(&dest)?.ok_or_else(|| anyhow::anyhow!("no manifest"))?;
    assert_eq!(manifest.commit, Some(crate::git::remote_commit(&url, Some("main"))?));
    assert_eq!(manifest.fetched, crate::test_support::FIXED_NOW, "the manifest records the manager's clock");

    let missing_ref = CatalogSource { git_ref: Some("no-such-branch"), ..source };
    assert!(fetch_catalog(&fetcher(&crate::test_support::offline_github()), &missing_ref, &dest).is_err() == true);
    let missing_path = CatalogSource { path: Some("missing"), ..source };
    assert!(fetch_catalog(&fetcher(&crate::test_support::offline_github()), &missing_path, &dest).is_err() == true);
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

    fetch_catalog(&fetcher(&github), &CatalogSource::uri("https://github.com/user/repo/tree/main/templates/v5"), &dest)?;
    tarball.assert();
    assert_eq!(fs::read_to_string(dest.join("templates.yml"))?, "version: 5\nlanguages: {}\n");

    let with_ref = CatalogSource { git_ref: Some("main"), ..CatalogSource::uri("https://github.com/user/repo") };
    assert!(fetch_catalog(&fetcher(&github), &with_ref, &dest).is_err_and(|e| e.to_string().contains("'ref' only applies to git sources")) == true);
    let with_path = CatalogSource { path: Some("templates"), ..CatalogSource::uri("https://github.com/user/repo") };
    assert!(fetch_catalog(&fetcher(&github), &with_path, &dest).is_err_and(|e| e.to_string().contains("'path' does not apply")) == true);
    let not_github = fetch_catalog(&fetcher(&github), &CatalogSource::uri("https://example.com/catalog"), &dest);
    assert!(not_github.is_err_and(|e| e.to_string().contains("Invalid GitHub URL")) == true);
    assert!(fetch_catalog(&fetcher(&crate::test_support::offline_github()), &CatalogSource::uri("http://github.com/user/repo"), &dest).is_err() == true);
    let no_catalog = fetch_catalog(&fetcher(&github), &CatalogSource::uri("https://github.com/user/repo/tree/main/elsewhere"), &dest);
    assert!(no_catalog.is_err_and(|e| e.to_string().contains("does not exist")) == true);
    Ok(())
}

#[test]
fn test_source_kind_classifies_catalog_uris()
{
    let cases = [
        ("git@github.com:user/repo.git", SourceKind::Git),
        ("https://example.com/user/repo.git", SourceKind::Git),
        ("https://example.com/starter/catalog.tar.gz", SourceKind::Archive),
        ("http://127.0.0.1:1/catalog.tgz", SourceKind::Archive),
        ("https://github.com/user/repo/tree/main/templates", SourceKind::GitHubTree),
        ("/some/local/catalog.tar.gz", SourceKind::Local)
    ];
    for (uri, kind) in cases
    {
        assert_eq!(SourceKind::of(uri), kind, "{}", uri);
    }
}

#[test]
fn test_fetch_catalog_downloads_archives_and_records_their_hash() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let catalog: &[u8] = b"version: 5\nlanguages: {}\n";
    let archive = crate::test_support::tarball(&[("catalog/templates/templates.yml", catalog), ("catalog/templates/AGENTS.md", b"# Template\n")]);
    server.mock("GET", "/catalog.tar.gz").with_body(archive).create();
    server.mock("GET", "/missing.tar.gz").with_status(404).create();
    server.mock("GET", "/corrupt.tgz").with_body("not gzip").create();
    let two_roots = crate::test_support::tarball(&[("one/templates.yml", catalog), ("two/templates.yml", catalog)]);
    server.mock("GET", "/two-roots.tar.gz").with_body(two_roots).create();
    let cache = tempfile::TempDir::new()?;
    let dest = cache.path().join("templates");
    let github = crate::test_support::mock_github(&server);
    let url = |name: &str| format!("{}/{}", server.url(), name);
    let archive_url = url("catalog.tar.gz");
    let source = CatalogSource { path: Some("templates"), ..CatalogSource::uri(&archive_url) };

    fetch_catalog(&fetcher(&github), &source, &dest)?;
    assert_eq!(fs::read(dest.join("templates.yml"))?, catalog);
    let manifest = SourceManifest::read(&dest)?.ok_or_else(|| anyhow::anyhow!("no manifest"))?;
    assert_eq!(manifest.commit, None, "an archive has no commit");
    assert!(manifest.content_hash.is_some() == true, "an archive is identified by a hash over its files");
    assert_eq!(manifest.path.as_deref(), Some("templates"));

    let fetch = |source: CatalogSource| fetch_catalog(&fetcher(&github), &source, &dest).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(fetch(CatalogSource { git_ref: Some("main"), ..source }).contains("'ref' only applies to git sources"));
    assert!(fetch(CatalogSource::uri(&archive_url)).contains("has no templates.yml"), "without 'path' the archive root is the catalog");
    assert!(fetch(CatalogSource::uri(&url("missing.tar.gz"))).contains("HTTP 404"));
    assert!(fetch(CatalogSource::uri(&url("corrupt.tgz"))).is_empty() == false);
    assert!(fetch(CatalogSource::uri(&url("two-roots.tar.gz"))).contains("one root directory"));
    assert_eq!(fs::read(dest.join("templates.yml"))?, catalog, "a failed fetch keeps the previous cache");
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
    let fetch = |source: CatalogSource| fetch_catalog(&fetcher(&github), &source, &dest).err().map(|e| e.to_string()).unwrap_or_default();

    assert!(fetch(CatalogSource { git_ref: Some("main"), ..CatalogSource::uri(&uri) }).contains("'ref' only applies to git sources"));
    assert!(fetch(CatalogSource { path: Some("../outside"), ..CatalogSource::uri(&uri) }).contains("must stay inside"));
    assert!(fetch(CatalogSource { path: Some("missing"), ..CatalogSource::uri(&uri) }).contains("does not exist"));
    fetch_catalog(&fetcher(&github), &CatalogSource { path: Some("."), ..CatalogSource::uri(&uri) }, &dest)?;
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
    assert!(fetch_catalog(&fetcher(&github), &CatalogSource::uri(&unreadable.path().to_string_lossy()), &dest).is_err() == true, "templates.yml is a directory");

    let manifest_blocker = tempfile::TempDir::new()?;
    write_catalog(manifest_blocker.path(), "")?;
    fs::create_dir_all(manifest_blocker.path().join(template_layer::SOURCE_MANIFEST_FILE))?;
    assert!(
        fetch_catalog(&fetcher(&github), &CatalogSource::uri(&manifest_blocker.path().to_string_lossy()), &dest).is_err() == true,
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

    let result =
        fetch_catalog(&fetcher(&crate::test_support::offline_github()), &CatalogSource::uri(&source.path().to_string_lossy()), &cache.path().join("templates"));
    assert!(result.is_err() == true, "a dangling symlink cannot be copied");
    Ok(())
}

// -- URL skill cache --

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

    let manager = fetcher(&crate::test_support::mock_github(&server));
    cache_url_skill(&manager, config_dir.path(), &mut RepoTarballCache::new(), "https://github.com/user/repo/tree/main")?;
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
    let manager = fetcher(&crate::test_support::mock_github(&server));
    let url = "https://github.com/user/repo/tree/main/skills";

    let names = cache_url_skills(&manager, config_dir.path(), &mut RepoTarballCache::new(), &config_with_url_skills(&[url, url]))?;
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
    let manager = fetcher(&crate::test_support::mock_github(&server));

    let names = cache_url_skills(&manager, config_dir.path(), &mut RepoTarballCache::new(), &config_with_url_skills(&["https://github.com/user/repo"]))?;
    assert_eq!(names.get("https://github.com/user/repo"), Some(&Vec::new()));
    Ok(())
}

#[test]
fn test_cache_url_skills_reports_invalid_urls_and_failed_downloads_and_copies() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let offline = fetcher(&crate::test_support::offline_github());
    let cache = |manager: &TemplateManager, url: &str| cache_url_skills(manager, config_dir.path(), &mut RepoTarballCache::new(), &config_with_url_skills(&[url]));

    assert!(cache(&offline, "https://example.com/skills").is_err_and(|e| e.to_string().contains("Invalid GitHub URL")) == true);
    assert!(cache(&offline, "https://github.com/user/repo").is_err() == true, "the tarball cannot be downloaded");

    let mut server = mockito::Server::new();
    let _tarball =
        server.mock("GET", "/repos/user/repo/tarball/main").with_body(crate::test_support::github_tarball_with_skill("fake-skill", b"# Fake skill\n")).create();
    fs::write(config_dir.path().join("skills"), "a file where the skills directory belongs")?;
    let online = fetcher(&crate::test_support::mock_github(&server));
    assert!(cache(&online, "https://github.com/user/repo").is_err() == true, "the skill cannot be copied");
    Ok(())
}

#[test]
fn test_cache_url_skills_refuses_a_name_the_catalog_already_has() -> anyhow::Result<()>
{
    // SPEC-06: the URL skill would overwrite the bundled skill of the same name.
    let config_dir = tempfile::TempDir::new()?;
    fs::create_dir_all(config_dir.path().join("skills/fake-skill"))?;
    let mut server = mockito::Server::new();
    let _tarball =
        server.mock("GET", "/repos/user/repo/tarball/main").with_body(crate::test_support::github_tarball_with_skill("fake-skill", b"# Fake skill\n")).create();
    let manager = fetcher(&crate::test_support::mock_github(&server));

    let result = cache_url_skills(&manager, config_dir.path(), &mut RepoTarballCache::new(), &config_with_url_skills(&["https://github.com/user/repo"]));
    assert!(result.is_err_and(|e| e.to_string().contains("skill 'fake-skill' from https://github.com/user/repo has the same name as another skill")) == true);
    Ok(())
}

#[test]
fn test_find_workspace_root_searches_upward_to_the_git_root_or_home() -> anyhow::Result<()>
{
    // Regression (SPEC-50): a command run in a subdirectory made that subdirectory a second workspace.
    let dir = tempfile::TempDir::new()?;
    let root = dir.path().join("home/repo");
    let deep = root.join("src/module");
    std::fs::create_dir_all(&deep)?;
    let home = dir.path().join("home");

    assert_eq!(find_workspace_root(&deep, &home), deep, "no workspace anywhere: the start directory");
    std::fs::create_dir_all(root.join(".slopctl"))?;
    assert_eq!(find_workspace_root(&deep, &home), root, "the nearest .slopctl/ above");
    assert_eq!(find_workspace_root(&root, &home), root);

    std::fs::create_dir_all(root.join("src/.git"))?;
    assert_eq!(find_workspace_root(&deep, &home), deep, "the search stops at the git root");

    let outside = dir.path().join("home/other");
    std::fs::create_dir_all(&outside)?;
    std::fs::create_dir_all(dir.path().join(".slopctl"))?;
    assert_eq!(find_workspace_root(&outside, &home), outside, "the search stops at home");
    assert_eq!(find_workspace_root(&outside, Path::new("/nonexistent-home")), dir.path(), "without a stop it reaches the workspace above");
    Ok(())
}
