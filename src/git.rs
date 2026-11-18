//! Thin wrapper around the user's `git` CLI for fetching template systems from git repositories
//!
//! slopctl never handles credentials itself: cloning through the installed `git` lets the user's
//! SSH keys and credential helpers authenticate private repositories on any host.

use std::{
    io,
    path::Path,
    process::{Command, Output}
};

use crate::Result;

/// Returns true when `uri` should be fetched with `git` rather than as a local path or GitHub tree URL
///
/// Matches scp-style (`git@host:org/repo.git`), `ssh://`, `git://` and `file://` URLs, and
/// `http(s)://` URLs ending in `.git`.
pub fn is_git_url(uri: &str) -> bool
{
    let is_http = uri.starts_with("https://") == true || uri.starts_with("http://") == true;
    uri.starts_with("git@") == true ||
        uri.starts_with("ssh://") == true ||
        uri.starts_with("git://") == true ||
        uri.starts_with("file://") == true ||
        (is_http == true && uri.trim_end_matches('/').ends_with(".git") == true)
}

/// Shallow-clones `uri` into `dest` (which must not exist or be empty) and returns the checked-out commit id
///
/// # Arguments
///
/// * `uri` - Repository URL
/// * `git_ref` - Optional branch or tag; the remote default branch when `None`
/// * `dest` - Target directory
///
/// # Errors
///
/// Returns an error if `git` is not installed or the clone fails (including authentication)
pub fn clone_shallow(uri: &str, git_ref: Option<&str>, dest: &Path) -> Result<String>
{
    let mut command = Command::new("git");
    command.args(["clone", "--quiet", "--depth", "1"]);
    if let Some(git_ref) = git_ref
    {
        command.args(["--branch", git_ref]);
    }
    command.arg("--").arg(uri).arg(dest);
    run(command, &format!("clone {}", uri)).and_then(|_| head_commit(dest))
}

/// Returns the commit id checked out in `repo`
///
/// # Errors
///
/// Returns an error if `git` is not installed or `repo` is not a git repository
fn head_commit(repo: &Path) -> Result<String>
{
    let mut command = Command::new("git");
    command.arg("-C").arg(repo).args(["rev-parse", "HEAD"]);
    run(command, "rev-parse HEAD").map(|stdout| stdout.trim().to_string())
}

/// Returns the commit id `git_ref` (or the remote HEAD) points to, without cloning
///
/// # Errors
///
/// Returns an error if `git` is not installed, the remote is unreachable, or the ref does not exist
pub fn remote_commit(uri: &str, git_ref: Option<&str>) -> Result<String>
{
    let mut command = Command::new("git");
    command.args(["ls-remote", "--", uri, git_ref.unwrap_or("HEAD")]);
    let stdout = run(command, &format!("ls-remote {}", uri))?;
    stdout
        .lines()
        .find_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("Ref '{}' not found in {}", git_ref.unwrap_or("HEAD"), uri))
}

/// Runs a git command and returns its stdout, turning a missing binary or a failure into a clear error
fn run(mut command: Command, action: &str) -> Result<String>
{
    // Every path handed to git is absolute; pinning the working directory keeps git from failing
    // when the inherited one no longer exists (e.g. a deleted temporary workspace).
    command.current_dir(std::env::temp_dir());
    let output: Output = command.output().map_err(|e| match e.kind()
    {
        | io::ErrorKind::NotFound => anyhow::anyhow!("git is not installed or not on PATH; it is required for git template sources"),
        | _ => anyhow::anyhow!("Failed to run git {}: {}", action, e)
    })?;
    require!(output.status.success() == true, Err(anyhow::anyhow!("git {} failed: {}", action, String::from_utf8_lossy(&output.stderr).trim())));
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)] pub(crate) mod tests;
