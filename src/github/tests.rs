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

#[test]
fn test_github_url_raw_file_url()
{
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "skills/my-skill".into() };
    assert_eq!(url.raw_file_url("SKILL.md"), "https://raw.githubusercontent.com/user/repo/main/skills/my-skill/SKILL.md");
}

#[test]
fn test_github_url_contents_api_url()
{
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "skills/my-skill".into() };
    assert_eq!(url.contents_api_url(), "https://api.github.com/repos/user/repo/contents/skills/my-skill?ref=main");
}

#[test]
fn test_github_url_contents_api_url_empty_path()
{
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: String::new() };
    assert_eq!(url.contents_api_url(), "https://api.github.com/repos/user/repo/contents?ref=main");
}

// -- skill_name --

#[test]
fn test_skill_name_with_path()
{
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "skills/my-skill".into() };
    assert_eq!(url.skill_name(), "my-skill");
}

#[test]
fn test_skill_name_empty_path_uses_repo()
{
    let url = GitHubUrl { owner: "twostraws".into(), repo: "swiftui-agent-skill".into(), branch: "main".into(), path: String::new() };
    assert_eq!(url.skill_name(), "swiftui-agent-skill");
}

#[test]
fn test_skill_name_single_path_segment()
{
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "swiftui-pro".into() };
    assert_eq!(url.skill_name(), "swiftui-pro");
}

#[test]
fn test_skill_name_trailing_slash()
{
    let url = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "skills/my-skill/".into() };
    assert_eq!(url.skill_name(), "my-skill");
}

// -- child --

#[test]
fn test_child_empty_path()
{
    let parent = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: String::new() };
    let child = parent.child("subdir");
    assert_eq!(child.owner, "user");
    assert_eq!(child.repo, "repo");
    assert_eq!(child.branch, "main");
    assert_eq!(child.path, "subdir");
}

#[test]
fn test_child_with_existing_path()
{
    let parent = GitHubUrl { owner: "user".into(), repo: "repo".into(), branch: "main".into(), path: "skills".into() };
    let child = parent.child("my-skill");
    assert_eq!(child.path, "skills/my-skill");
}

#[test]
fn test_send_with_retry_succeeds_after_429() -> anyhow::Result<()>
{
    clear_mock_http_statuses();
    push_mock_http_status(429);
    push_mock_http_status(200);

    let bytes = get_bytes_with_retry("https://example.com/mock", None)?;
    assert_eq!(bytes, b"mock-http-success");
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
