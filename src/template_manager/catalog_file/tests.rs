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
