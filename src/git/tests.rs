use std::fs;

use tempfile::TempDir;

use super::*;

/// Creates a repository with one commit on branch `main` and returns its `file://` URL
pub(crate) fn make_repo(dir: &Path, files: &[(&str, &str)]) -> String
{
    for (path, content) in files
    {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    for args in [vec!["init", "--quiet", "--initial-branch", "main"], vec!["add", "."], vec![
        "-c", "user.name=slopctl", "-c", "user.email=slopctl@example.invalid", "commit", "--quiet", "-m", "init",
    ]]
    {
        let status = Command::new("git").current_dir(dir).args(args).status().unwrap();
        assert!(status.success() == true);
    }
    // file URLs need forward slashes and a leading `/` before a Windows drive letter
    let path = dir.to_string_lossy().replace('\\', "/");
    if path.starts_with('/') == true
    {
        format!("file://{}", path)
    }
    else
    {
        format!("file:///{}", path)
    }
}

#[test]
fn test_is_git_url_variants()
{
    assert!(is_git_url("git@github.com:org/repo.git") == true);
    assert!(is_git_url("ssh://git@example.com/org/repo") == true);
    assert!(is_git_url("file:///tmp/repo") == true);
    assert!(is_git_url("https://gitlab.example.com/org/repo.git") == true);
    assert!(is_git_url("https://github.com/org/repo/tree/main/templates") == false);
    assert!(is_git_url("/Users/me/templates") == false);
}

#[test]
fn test_clone_shallow_and_commits_match()
{
    let origin = TempDir::new().unwrap();
    let url = make_repo(origin.path(), &[("templates/templates.yml", "version: 5\n")]);
    let checkout = TempDir::new().unwrap();
    let dest = checkout.path().join("clone");

    clone_shallow(&url, Some("main"), &dest).unwrap();

    assert!(dest.join("templates/templates.yml").is_file() == true);
    assert_eq!(head_commit(&dest).unwrap(), remote_commit(&url, Some("main")).unwrap());
}

#[test]
fn test_clone_shallow_unknown_ref_errors()
{
    let origin = TempDir::new().unwrap();
    let url = make_repo(origin.path(), &[("templates.yml", "version: 5\n")]);
    let checkout = TempDir::new().unwrap();
    let err = clone_shallow(&url, Some("no-such-branch"), &checkout.path().join("clone")).unwrap_err().to_string();
    assert!(err.contains("git clone") == true);
}
