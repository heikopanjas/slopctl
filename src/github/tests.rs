use super::*;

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
    assert!(parse_github_url("https://github.com/user").is_none(), "a repository needs an owner and a name");
}

#[test]
fn test_parse_github_url_falls_back_to_main_for_other_pages() -> anyhow::Result<()>
{
    let parsed = parse_github_url("http://github.com/user/repo/pulls/1").ok_or_else(|| anyhow::anyhow!("parse failed"))?;
    assert_eq!((parsed.owner.as_str(), parsed.repo.as_str(), parsed.branch.as_str(), parsed.path.as_str()), ("user", "repo", "main", ""));

    let branch_only = parse_github_url("https://github.com/user/repo/tree/develop").ok_or_else(|| anyhow::anyhow!("parse failed"))?;
    assert_eq!((branch_only.branch.as_str(), branch_only.path.as_str()), ("develop", ""));
    Ok(())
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
fn test_get_bytes_reports_a_truncated_body() -> anyhow::Result<()>
{
    // A stub server announces more bytes than it sends, then closes the connection.
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/file", listener.local_addr()?);
    let server = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        let mut request = [0u8; 4096];
        let _ = std::io::Read::read(&mut stream, &mut request)?;
        std::io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial")
    });

    let result = crate::test_support::offline_github().get_bytes_with_retry(&url, None);
    server.join().map_err(|_| anyhow::anyhow!("stub server panicked"))??;
    assert!(result.is_err() == true, "a body shorter than its Content-Length is an error");
    Ok(())
}

#[test]
fn test_download_text_requires_utf8() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let _text = server.mock("GET", "/text").with_body("plain text").create();
    let _binary = server.mock("GET", "/binary").with_body([0xff, 0xfe]).create();
    let github = crate::test_support::mock_github(&server);

    assert_eq!(github.download_text(&format!("{}/text", server.url()))?, "plain text");
    assert!(github.download_text(&format!("{}/binary", server.url())).is_err() == true);
    assert!(crate::test_support::offline_github().download_text("http://127.0.0.1:1/text").is_err() == true);
    Ok(())
}

#[test]
fn test_throttle_recovers_from_a_poisoned_lock()
{
    let github = crate::test_support::offline_github();
    let throttle = github.throttle.clone();
    let _ = std::thread::spawn(move || {
        let _guard = throttle.lock();
        panic!("poison the raw download throttle");
    })
    .join();
    assert!(github.throttle.is_poisoned() == true);

    github.throttle_raw_download();
    github.throttle.clear_poison();
    assert!(github.throttle.lock().is_ok_and(|last| last.is_some()) == true, "the throttle still records the download");
}

#[test]
fn test_throttle_delay_waits_out_the_rest_of_the_gap()
{
    let start = Instant::now();
    let half = RAW_DOWNLOAD_MIN_GAP / 2;
    assert_eq!(throttle_delay(None, start), None, "the first download never waits");
    assert_eq!(throttle_delay(Some(start), start), Some(RAW_DOWNLOAD_MIN_GAP), "a download right after another waits the whole gap");
    assert_eq!(throttle_delay(Some(start), start + half), Some(RAW_DOWNLOAD_MIN_GAP - half));
    assert_eq!(throttle_delay(Some(start), start + RAW_DOWNLOAD_MIN_GAP), None, "exactly one gap later no wait is left");
    assert_eq!(throttle_delay(Some(start), start + RAW_DOWNLOAD_MIN_GAP * 2), None);
    assert_eq!(throttle_delay(Some(start + half), start), Some(RAW_DOWNLOAD_MIN_GAP), "a clock that went backwards counts as no time passed");
}

#[test]
fn test_clones_share_the_throttle()
{
    let github = crate::test_support::offline_github();
    github.clone().throttle_raw_download();
    assert!(github.throttle.lock().is_ok_and(|last| last.is_some()) == true, "the clone recorded its download in the shared state");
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
    assert_eq!(take_sleeps(), vec![RAW_DOWNLOAD_MIN_GAP], "with the clock standing still, only the second download waits, for the whole gap");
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
fn test_repo_tarball_cache_reports_download_and_extraction_failures()
{
    let key = RepoTarballKey { owner: "user".into(), repo: "repo".into(), branch: "main".into() };
    assert!(RepoTarballCache::new().repo_root(&crate::test_support::offline_github(), &key).is_err() == true);

    let mut server = mockito::Server::new();
    let _tarball = server.mock("GET", "/repos/user/repo/tarball/main").with_body(gzip(&[b'x'; 512])).create();
    assert!(RepoTarballCache::new().repo_root(&crate::test_support::mock_github(&server), &key).is_err() == true);
}

#[test]
fn test_extract_tarball_gz_skips_links_and_paths_leaving_the_destination() -> anyhow::Result<()>
{
    let tarball = raw_tarball(&[
        ("owner-repo-deadbeef/docs/", tar::EntryType::Directory, b""),
        ("owner-repo-deadbeef/kept.md", tar::EntryType::Regular, b"kept"),
        ("owner-repo-deadbeef/link", tar::EntryType::Symlink, b""),
        ("owner-repo-deadbeef/../escaped.md", tar::EntryType::Regular, b"escaped")
    ]);
    let dest = tempfile::TempDir::new()?;
    let root = extract_tarball_gz(&tarball, &dest.path().join("out"))?;

    assert_eq!(fs::read_to_string(root.join("kept.md"))?, "kept");
    assert!(root.join("docs").is_dir() == true, "directory entries are unpacked");
    assert!(root.join("link").exists() == false && root.join("link").is_symlink() == false, "symlinks are skipped");
    assert!(dest.path().join("out/escaped.md").exists() == false, "a parent component is skipped");
    Ok(())
}

#[test]
fn test_extract_tarball_gz_reports_invalid_archives_and_destinations() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "a file")?;
    let valid = crate::test_support::github_tarball_with_skill("fake-skill", b"skill");

    assert!(extract_tarball_gz(&valid, &blocker).is_err() == true, "the destination is a file");
    assert!(extract_tarball_gz(&gzip(&[b'x'; 512]), &dir.path().join("corrupt")).is_err() == true, "a corrupt entry header");
    let conflict = raw_tarball(&[("root/a", tar::EntryType::Regular, b"file"), ("root/a/b", tar::EntryType::Regular, b"child")]);
    assert!(extract_tarball_gz(&conflict, &dir.path().join("conflict")).is_err() == true, "an entry below a file cannot be unpacked");
    Ok(())
}

#[test]
fn test_extract_tarball_gz_requires_exactly_one_root_directory() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let no_root = raw_tarball(&[("loose.md", tar::EntryType::Regular, b"loose")]);
    let two_roots = raw_tarball(&[("first/a.md", tar::EntryType::Regular, b"a"), ("second/b.md", tar::EntryType::Regular, b"b")]);

    let none = extract_tarball_gz(&no_root, &dir.path().join("none"));
    assert!(none.is_err_and(|e| e.to_string().contains("found 0")) == true);
    let two = extract_tarball_gz(&two_roots, &dir.path().join("two"));
    assert!(two.is_err_and(|e| e.to_string().contains("found 2")) == true);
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

#[test]
fn test_discover_skills_in_dir_walks_nested_directories_in_name_order() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    for skill in ["group/zeta", "alpha"]
    {
        fs::create_dir_all(dir.path().join(skill))?;
        fs::write(dir.path().join(skill).join("SKILL.md"), "# Skill\n")?;
    }
    fs::write(dir.path().join("README.md"), "not a skill")?;
    fs::create_dir_all(dir.path().join("empty"))?;

    let names: Vec<String> = discover_skills_in_dir(dir.path()).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["alpha", "zeta"]);
    Ok(())
}

#[test]
fn test_discover_skills_in_dir_treats_a_skill_root_as_one_skill() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let skill = dir.path().join("fake-skill");
    fs::create_dir_all(skill.join("nested"))?;
    fs::write(skill.join("SKILL.md"), "# Fake skill\n")?;
    fs::write(skill.join("nested/SKILL.md"), "# Nested\n")?;

    assert_eq!(discover_skills_in_dir(&skill), [("fake-skill".to_string(), skill.clone())]);
    assert!(discover_skills_in_dir(&dir.path().join("missing")).is_empty() == true);
    Ok(())
}

#[test]
fn test_copy_skill_tree_replaces_an_existing_copy() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = dir.path().join("source");
    fs::create_dir_all(&source)?;
    fs::write(source.join("SKILL.md"), "new")?;
    let dest = dir.path().join("skills/fake-skill");
    fs::create_dir_all(&dest)?;
    fs::write(dest.join("stale.md"), "stale")?;

    copy_skill_tree(&source, &dest)?;
    assert_eq!(fs::read_to_string(dest.join("SKILL.md"))?, "new");
    assert!(dest.join("stale.md").exists() == false, "the old copy is removed first");
    Ok(())
}

#[test]
fn test_copy_skill_tree_reports_failures() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = dir.path().join("source");
    fs::create_dir_all(&source)?;
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "a file")?;

    assert!(copy_skill_tree(&source, &blocker.join("skill")).is_err() == true, "the parent is a file");
    assert!(copy_skill_tree(&dir.path().join("missing"), &dir.path().join("skill")).is_err() == true, "the source is missing");
    assert!(copy_skill_tree(&source, &blocker).is_err() == true, "an existing file is not a skill directory to replace");
    Ok(())
}

/// Gzip-compresses `bytes`
fn gzip(bytes: &[u8]) -> Vec<u8>
{
    use std::io::Write;

    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).expect("compress test data");
    encoder.finish().expect("finish gzip")
}

/// Builds a gzipped tarball from raw entries, bypassing the path checks of `tar::Builder`
fn raw_tarball(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8>
{
    let mut bytes = Vec::new();
    for (name, entry_type, content) in entries
    {
        let mut header = tar::Header::new_gnu();
        header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(*entry_type);
        header.set_cksum();
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(content);
        bytes.resize(bytes.len().div_ceil(512) * 512, 0);
    }
    bytes.extend_from_slice(&[0; 1024]);
    gzip(&bytes)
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

#[test]
fn test_discover_skills_at_names_a_repository_root_skill_from_its_frontmatter() -> anyhow::Result<()>
{
    // SPEC-06: the extracted root is called owner-repo-<commit>, which must not become the skill's name.
    let root = tempfile::TempDir::new()?;
    let repo_root = root.path().join("user-repo-0123abc");
    fs::create_dir_all(repo_root.join("nested"))?;
    let url = parse_github_url("https://github.com/user/repo").ok_or_else(|| anyhow::anyhow!("valid URL"))?;
    let ui = crate::test_support::silent_ui();
    let discover = |content: &str| -> anyhow::Result<Vec<String>> {
        fs::write(repo_root.join("SKILL.md"), content)?;
        Ok(discover_skills_at(&repo_root, &url, "https://github.com/user/repo", &ui).into_iter().map(|(name, _)| name).collect())
    };

    assert_eq!(discover("---\nname: 'reviewer'\ndescription: x\n---\n# Reviewer\n")?, vec!["reviewer".to_string()]);
    assert_eq!(discover("---\ndescription: x\n---\n")?, vec!["repo".to_string()], "without a name the repository names the skill");
    assert_eq!(discover("# No frontmatter\n")?, vec!["repo".to_string()]);
    assert_eq!(discover("---\nname:\n---\n")?, vec!["repo".to_string()], "an empty name does not count");
    assert_eq!(discover("---\nname: \"quoted\"\n---\n")?, vec!["quoted".to_string()]);

    let subdir = parse_github_url("https://github.com/user/repo/tree/main/nested").ok_or_else(|| anyhow::anyhow!("valid URL"))?;
    fs::write(repo_root.join("nested/SKILL.md"), "---\nname: other\n---\n")?;
    let names: Vec<String> = discover_skills_at(&repo_root, &subdir, "x", &ui).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, vec!["nested".to_string()], "a skill below the root keeps its directory name");
    fs::remove_file(repo_root.join("SKILL.md"))?;
    let names: Vec<String> = discover_skills_at(&repo_root, &url, "x", &ui).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, vec!["nested".to_string()], "a repository root without its own SKILL.md lists its skill directories");
    Ok(())
}

#[test]
fn test_latest_commit_reads_the_newest_commit_of_a_directory() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let github = crate::test_support::mock_github(&server);
    let url = parse_github_url("https://github.com/user/repo/tree/main/templates").ok_or_else(|| anyhow::anyhow!("not a GitHub URL"))?;
    let mut commits = |body: &str| server.mock("GET", "/repos/user/repo/commits?sha=main&path=templates&per_page=1").with_body(body).create();

    let found = commits(r#"[{"sha": "abc123", "commit": {}}]"#);
    assert_eq!(github.latest_commit(&url)?, "abc123");
    found.remove();
    let none = commits("[]");
    assert!(github.latest_commit(&url).is_err_and(|e| e.to_string().contains("no commit on main touches 'templates'")) == true);
    none.remove();
    let _garbage = commits("not json");
    assert!(github.latest_commit(&url).is_err() == true);
    Ok(())
}
