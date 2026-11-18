use super::*;

#[test]
fn test_is_github_url()
{
    assert!(is_github_url("https://github.com/user/repo") == true);
    assert!(is_github_url("http://github.com/user/repo") == true);
    assert!(is_github_url("https://gitlab.com/user/repo") == false);
    assert!(is_github_url("user/repo") == false);
    assert!(is_github_url("local-path/file.md") == false);
}

#[test]
fn test_is_url()
{
    assert!(is_url("https://example.com") == true);
    assert!(is_url("http://example.com") == true);
    assert!(is_url("local-path") == false);
    assert!(is_url("user/repo") == false);
}

#[test]
fn test_parse_github_url_full() -> anyhow::Result<()>
{
    let parsed = parse_github_url("https://github.com/user/repo/tree/main/path/to/dir").ok_or_else(|| anyhow::anyhow!("expected parsed URL"))?;
    assert_eq!(parsed.owner, "user");
    assert_eq!(parsed.repo, "repo");
    assert_eq!(parsed.branch, "main");
    assert_eq!(parsed.path, "path/to/dir");
    Ok(())
}

#[test]
fn test_parse_github_url_bare_repo() -> anyhow::Result<()>
{
    let parsed = parse_github_url("https://github.com/user/repo").ok_or_else(|| anyhow::anyhow!("expected parsed URL"))?;
    assert_eq!(parsed.owner, "user");
    assert_eq!(parsed.repo, "repo");
    assert_eq!(parsed.branch, "main");
    assert_eq!(parsed.path, "");
    Ok(())
}

#[test]
fn test_parse_github_url_blob() -> anyhow::Result<()>
{
    let parsed = parse_github_url("https://github.com/user/repo/blob/develop/src/file.rs").ok_or_else(|| anyhow::anyhow!("expected parsed URL"))?;
    assert_eq!(parsed.owner, "user");
    assert_eq!(parsed.repo, "repo");
    assert_eq!(parsed.branch, "develop");
    assert_eq!(parsed.path, "src/file.rs");
    Ok(())
}

#[test]
fn test_parse_github_url_invalid()
{
    assert!(parse_github_url("https://gitlab.com/user/repo").is_none());
    assert!(parse_github_url("not-a-url").is_none());
}

thread_local! {
    /// Delays requested from the GitHub client's `sleep` on this test's thread (spy)
    static SLEEPS: std::cell::RefCell<Vec<Duration>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn record_sleep(delay: Duration)
{
    SLEEPS.with(|sleeps| sleeps.borrow_mut().push(delay));
}

fn take_sleeps() -> Vec<Duration>
{
    SLEEPS.with(|sleeps| std::mem::take(&mut *sleeps.borrow_mut()))
}

/// Mock-server client whose waits are recorded instead of slept
fn spying_github(server: &mockito::Server) -> GitHub
{
    GitHub { sleep: record_sleep, ..crate::test_support::mock_github(server) }
}

#[test]
fn test_default_targets_public_github_hosts()
{
    let github = GitHub::default();
    assert_eq!(github.api_base, GITHUB_API_BASE);
    assert_eq!(github.raw_base, GITHUB_RAW_BASE);
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "skills/my-skill".into() };
    assert_eq!(github.raw_file_url(&url, "SKILL.md"), "https://raw.githubusercontent.com/user/repo/main/skills/my-skill/SKILL.md");
    assert_eq!(github.repo_tarball_url("user", "repo", "main"), "https://api.github.com/repos/user/repo/tarball/main");
}

#[test]
fn test_raw_file_url_without_path_joins_repo_root()
{
    let github = crate::test_support::offline_github();
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: String::new() };
    assert_eq!(github.raw_file_url(&url, "templates.yml"), "http://127.0.0.1:1/user/repo/main/templates.yml");
}

#[test]
fn test_get_bytes_retries_rate_limits_after_the_requested_delay() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let too_many = server.mock("GET", "/file").with_status(429).with_header("retry-after", "7").expect(1).create();
    let unavailable = server.mock("GET", "/file").with_status(503).expect(1).create();
    let ok = server.mock("GET", "/file").match_header("accept", "text/plain").with_body("content").expect(1).create();

    let bytes = spying_github(&server).get_bytes_with_retry(&format!("{}/file", server.url()), Some("text/plain"))?;

    assert_eq!(bytes, b"content");
    assert_eq!(take_sleeps(), vec![Duration::from_secs(7), Duration::from_secs(2)], "Retry-After is honoured, 2s is the default");
    too_many.assert();
    unavailable.assert();
    ok.assert();
    Ok(())
}

#[test]
fn test_get_bytes_caps_and_defaults_unusable_retry_after() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let _long = server.mock("GET", "/file").with_status(429).with_header("retry-after", "600").expect(1).create();
    let _garbage = server.mock("GET", "/file").with_status(429).with_header("retry-after", "soon").expect(1).create();
    let _ok = server.mock("GET", "/file").with_body("content").create();

    spying_github(&server).get_bytes_with_retry(&format!("{}/file", server.url()), None)?;
    assert_eq!(take_sleeps(), vec![Duration::from_secs(60), Duration::from_secs(2)], "delays are capped at 60s; unparsable ones use 2s");
    Ok(())
}

#[test]
fn test_get_bytes_gives_up_after_the_last_attempt()
{
    let mut server = mockito::Server::new();
    let unavailable = server.mock("GET", "/file").with_status(503).expect(MAX_HTTP_RETRIES as usize).create();

    let result = spying_github(&server).get_bytes_with_retry(&format!("{}/file", server.url()), None);

    assert!(result.is_err_and(|e| e.to_string().contains("rate limit exceeded")) == true);
    assert_eq!(take_sleeps().len(), (MAX_HTTP_RETRIES - 1) as usize, "no wait after the final attempt");
    unavailable.assert();
}

#[test]
fn test_get_bytes_reports_http_and_connection_errors()
{
    let mut server = mockito::Server::new();
    let _missing = server.mock("GET", "/missing").with_status(404).create();

    let http_error = crate::test_support::mock_github(&server).get_bytes_with_retry(&format!("{}/missing", server.url()), None);
    assert!(http_error.is_err_and(|e| e.to_string().contains("HTTP 404")) == true);

    let connection_error = crate::test_support::offline_github().get_bytes_with_retry("http://127.0.0.1:1/file", None);
    assert!(connection_error.is_err() == true, "a refused connection is an error, not a retry");
}

#[test]
fn test_download_file_writes_into_new_parent_directories() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let _file = server.mock("GET", "/file").with_body("content").create();
    let dir = tempfile::TempDir::new()?;
    let dest = dir.path().join("nested/deeper/file.txt");

    crate::test_support::mock_github(&server).download_file(&format!("{}/file", server.url()), &dest)?;
    assert_eq!(fs::read_to_string(&dest)?, "content");
    Ok(())
}

#[test]
fn test_download_file_reports_unwritable_destinations() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let _file = server.mock("GET", "/file").with_body("content").create();
    let github = crate::test_support::mock_github(&server);
    let url = format!("{}/file", server.url());
    let dir = tempfile::TempDir::new()?;

    assert!(github.download_file(&url, dir.path()).is_err() == true, "the destination is a directory");
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "a file")?;
    assert!(github.download_file(&url, &blocker.join("file.txt")).is_err() == true, "the parent is a file");
    assert!(github.download_file("http://127.0.0.1:1/file", &dir.path().join("x")).is_err() == true, "download errors propagate");
    Ok(())
}

#[test]
fn test_download_file_throttles_back_to_back_downloads() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let _file = server.mock("GET", "/file").with_body("content").create();
    let github = spying_github(&server);
    let url = format!("{}/file", server.url());
    let dir = tempfile::TempDir::new()?;

    github.download_file(&url, &dir.path().join("a"))?;
    github.download_file(&url, &dir.path().join("b"))?;
    let sleeps = take_sleeps();
    assert!(sleeps.is_empty() == false, "the second download waits for the minimum gap");
    assert!(sleeps.iter().all(|delay| *delay <= RAW_DOWNLOAD_MIN_GAP) == true);
    Ok(())
}

#[test]
fn test_download_github_file_requests_the_raw_url() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let raw = server.mock("GET", "/user/repo/main/dir/file.yml").with_body("yaml").expect(1).create();
    let dir = tempfile::TempDir::new()?;
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "dir/file.yml".into() };

    crate::test_support::mock_github(&server).download_github_file(&url, &dir.path().join("file.yml"))?;
    assert_eq!(fs::read_to_string(dir.path().join("file.yml"))?, "yaml");
    raw.assert();
    Ok(())
}

#[test]
fn test_fetch_repo_extracted_into_downloads_and_extracts_the_tarball() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let tarball = server
        .mock("GET", "/repos/user/repo/tarball/main")
        .match_header("accept", "application/vnd.github+json")
        .with_body(crate::test_support::github_tarball_with_skill("fake-skill", b"# Fake skill\n"))
        .expect(1)
        .create();
    let staging = tempfile::TempDir::new()?;

    let root = crate::test_support::mock_github(&server).fetch_repo_extracted_into("user", "repo", "main", staging.path())?;
    assert_eq!(fs::read_to_string(root.join("fake-skill/SKILL.md"))?, "# Fake skill\n");
    tarball.assert();
    assert!(crate::test_support::offline_github().fetch_repo_extracted_into("user", "repo", "main", staging.path()).is_err() == true);
    Ok(())
}

#[test]
fn test_repo_tarball_cache_downloads_each_repository_once() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let tarball =
        server.mock("GET", "/repos/user/repo/tarball/main").with_body(crate::test_support::github_tarball_with_skill("fake-skill", b"skill")).expect(1).create();
    let github = crate::test_support::mock_github(&server);
    let key = RepoTarballKey { owner: "user".into(), repo: "repo".into(), branch: "main".into() };
    let mut cache = RepoTarballCache::default();

    let first = cache.repo_root(&github, &key)?.to_path_buf();
    let second = cache.repo_root(&github, &key)?.to_path_buf();
    assert_eq!(first, second);
    tarball.assert();
    Ok(())
}

#[test]
fn test_extract_tarball_gz_strips_github_root() -> anyhow::Result<()>
{
    let tarball = build_test_github_tarball("fake-skill", b"# Fake skill\n");
    let dest = tempfile::TempDir::new()?;
    let root = extract_tarball_gz(&tarball, dest.path())?;

    assert!(root.ends_with("owner-repo-deadbeef") == true);
    assert!(root.join("fake-skill/SKILL.md").is_file() == true);
    Ok(())
}

#[test]
fn test_discover_skills_in_dir_finds_skill_md() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let skill_dir = dir.path().join("skills").join("fake-skill");
    fs::create_dir_all(&skill_dir)?;
    fs::write(skill_dir.join("SKILL.md"), "# Fake skill\n")?;

    let found = discover_skills_in_dir(&dir.path().join("skills"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "fake-skill");
    assert!(found[0].1.ends_with("fake-skill") == true);
    Ok(())
}

/// Builds a GitHub-style tarball with a single root directory prefix
fn build_test_github_tarball(skill_name: &str, skill_content: &[u8]) -> Vec<u8>
{
    use flate2::{Compression, write::GzEncoder};

    let gz = GzEncoder::new(Vec::new(), Compression::default());
    let mut builder = tar::Builder::new(gz);
    let path = format!("owner-repo-deadbeef/{}/SKILL.md", skill_name);
    let mut header = tar::Header::new_gnu();
    header.set_size(skill_content.len() as u64);
    header.set_mode(0o644);
    header.set_entry_type(tar::EntryType::Regular);
    header.set_cksum();
    builder.append_data(&mut header, &path, skill_content).expect("append skill to tarball");
    builder.finish().expect("finish tarball");
    builder.into_inner().expect("unwrap gzip encoder").finish().expect("finish gzip")
}
