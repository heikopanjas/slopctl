//! GitHub access for template and skill downloads, and archive downloads from any host
//!
//! [`GitHub`] holds the API and raw-content endpoints plus the clock and sleep function used
//! for retries and throttling; catalog archives (`.tar.gz` URLs) are fetched through it too, so
//! they share the retry handling. Production uses [`GitHub::default`]; tests point it at a local
//! mock server, fix the clock and skip the waits. URL parsing, tarball extraction, and local skill
//! discovery are plain functions.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant}
};

use flate2::read::GzDecoder;
use owo_colors::OwoColorize;
use reqwest::header::{ACCEPT, USER_AGENT};
use tar::Archive;

use crate::{Result, ui::Ui, utils::copy_dir_all};

const MAX_HTTP_RETRIES: u32 = 5;
const RAW_DOWNLOAD_MIN_GAP: Duration = Duration::from_millis(150);
const RATE_LIMIT_MESSAGE: &str = "Server rate limit exceeded; wait and retry 'slopctl templates --update'";

/// GitHub REST API base URL
pub const GITHUB_API_BASE: &str = "https://api.github.com";

/// GitHub raw file content base URL
pub const GITHUB_RAW_BASE: &str = "https://raw.githubusercontent.com";

/// The slopctl website, which serves the starter catalog archive
pub const SITE_BASE: &str = "https://slopctl.me";

/// Returns seconds to wait from a GitHub `Retry-After` header, or a default backoff
fn retry_after_secs(response: &reqwest::blocking::Response) -> u64
{
    response.headers().get("retry-after").and_then(|value| value.to_str().ok()).and_then(|value| value.parse::<u64>().ok()).unwrap_or(2).min(60)
}

/// Returns how long to wait before a raw download that follows one started at `last`
///
/// `None` when there was no earlier download or it started at least `RAW_DOWNLOAD_MIN_GAP` ago.
fn throttle_delay(last: Option<Instant>, now: Instant) -> Option<Duration>
{
    last.and_then(|last| RAW_DOWNLOAD_MIN_GAP.checked_sub(now.saturating_duration_since(last))).filter(|delay| delay.is_zero() == false)
}

/// Endpoints and timing for GitHub downloads
///
/// Every network call goes through this value, so the hosts, the clock and the waits between
/// retries are injectable: tests use a local mock server, a fixed clock and a no-op `sleep`.
/// Clones share the throttle state, so the engine's copy waits for the manager's downloads.
#[derive(Debug, Clone)]
pub struct GitHub
{
    /// REST API base URL (tarballs), without a trailing slash
    pub(crate) api_base:  String,
    /// Raw file content base URL, without a trailing slash
    pub(crate) raw_base:  String,
    /// slopctl website base URL (the starter archive), without a trailing slash
    pub(crate) site_base: String,
    /// Waits between retries and between throttled raw downloads
    pub(crate) sleep:     fn(Duration),
    /// Current time, for the gap between raw downloads
    pub(crate) now:       fn() -> Instant,
    /// When the last raw download started
    pub(crate) throttle:  Arc<Mutex<Option<Instant>>>
}

impl Default for GitHub
{
    fn default() -> Self
    {
        Self {
            api_base:  GITHUB_API_BASE.to_string(),
            raw_base:  GITHUB_RAW_BASE.to_string(),
            site_base: SITE_BASE.to_string(),
            sleep:     thread::sleep,
            now:       Instant::now,
            throttle:  Arc::default()
        }
    }
}

impl GitHub
{
    /// Builds the raw content URL for a file below a parsed GitHub URL's path
    pub fn raw_file_url(&self, url: &GitHubUrl, file_path: &str) -> String
    {
        if url.path.is_empty() == true
        {
            format!("{}/{}", self.raw_repo_url(url), file_path)
        }
        else
        {
            format!("{}/{}/{}", self.raw_repo_url(url), url.path, file_path)
        }
    }

    /// Raw content URL of a repository ref, without a path
    fn raw_repo_url(&self, url: &GitHubUrl) -> String
    {
        format!("{}/{}/{}/{}", self.raw_base, url.owner, url.repo, url.branch)
    }

    /// Builds the tarball API URL for a repository ref
    pub fn repo_tarball_url(&self, owner: &str, repo: &str, branch: &str) -> String
    {
        format!("{}/repos/{}/{}/tarball/{}", self.api_base, owner, repo, branch)
    }

    /// Performs a GET, retrying on HTTP 429/503 after the server's `Retry-After` delay
    ///
    /// Gives up with a rate-limit error after `MAX_HTTP_RETRIES` attempts.
    fn get_bytes_with_retry(&self, url: &str, accept: Option<&str>) -> Result<Vec<u8>>
    {
        let mut attempt = 1;
        loop
        {
            let mut request = crate::http::client().get(url).header(USER_AGENT, "slopctl");
            if let Some(value) = accept
            {
                request = request.header(ACCEPT, value);
            }

            let response = request.send()?;
            let status = response.status();
            let rate_limited = status.as_u16() == 429 || status.as_u16() == 503;

            if rate_limited == true && attempt < MAX_HTTP_RETRIES
            {
                (self.sleep)(Duration::from_secs(retry_after_secs(&response)));
                attempt += 1;
            }
            else if rate_limited == true
            {
                return Err(anyhow::anyhow!("{} (HTTP {})", RATE_LIMIT_MESSAGE, status));
            }
            else if status.is_success() == false
            {
                return Err(anyhow::anyhow!("Request failed: HTTP {} for {}", status, url));
            }
            else
            {
                return Ok(response.bytes()?.to_vec());
            }
        }
    }

    /// Enforces a minimum gap between raw file downloads to reduce burst 429s
    fn throttle_raw_download(&self)
    {
        let mut last = self.throttle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(delay) = throttle_delay(*last, (self.now)())
        {
            (self.sleep)(delay);
        }
        *last = Some((self.now)());
    }

    /// Downloads a repository tarball as raw bytes (one REST call per repo)
    ///
    /// # Errors
    ///
    /// Returns an error if the download fails or rate limits are exhausted
    pub fn download_repo_tarball_bytes(&self, owner: &str, repo: &str, branch: &str) -> Result<Vec<u8>>
    {
        self.get_bytes_with_retry(&self.repo_tarball_url(owner, repo, branch), Some("application/vnd.github+json"))
    }

    /// Downloads a `.tar.gz` archive and extracts it into a new temporary directory
    ///
    /// Returns the directory, deleted when dropped, and the archive's single top-level directory.
    ///
    /// # Errors
    ///
    /// Returns an error if the download fails or the archive is invalid
    pub fn download_archive(&self, url: &str) -> Result<(tempfile::TempDir, PathBuf)>
    {
        self.get_bytes_with_retry(url, None).and_then(|bytes| extract_to_temp(&bytes))
    }

    /// Returns the id of the newest commit on the URL's branch that changed its path
    ///
    /// One REST call; `templates --update` records it so `--verify` notices any changed file of a
    /// catalog in a GitHub directory (SPEC-08).
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails, the reply is not a commit list, or no commit touched the path
    pub fn latest_commit(&self, url: &GitHubUrl) -> Result<String>
    {
        let api = format!("{}/repos/{}/{}/commits?sha={}&path={}&per_page=1", self.api_base, url.owner, url.repo, url.branch, url.path);
        self.get_bytes_with_retry(&api, Some("application/vnd.github+json"))
            .and_then(|bytes| serde_json::from_slice::<Vec<CommitRef>>(&bytes).map_err(anyhow::Error::from))
            .and_then(|commits| {
                commits.into_iter().next().map(|commit| commit.sha).ok_or_else(|| anyhow::anyhow!("no commit on {} touches '{}'", url.branch, url.path))
            })
    }

    /// Downloads a UTF-8 text file
    ///
    /// # Errors
    ///
    /// Returns an error if the download fails or the content is not UTF-8
    pub fn download_text(&self, url: &str) -> Result<String>
    {
        self.throttle_raw_download();
        Ok(String::from_utf8(self.get_bytes_with_retry(url, None)?)?)
    }

    /// Downloads a single file from a URL to a destination path, creating parent directories
    ///
    /// # Errors
    ///
    /// Returns an error if the download or file write fails
    pub fn download_file(&self, url: &str, dest_path: &Path) -> Result<()>
    {
        self.throttle_raw_download();
        let content = self.get_bytes_with_retry(url, None)?;
        fs::create_dir_all(dest_path.with_file_name(""))?;
        fs::write(dest_path, content)?;
        Ok(())
    }

    /// Downloads the single file a parsed GitHub URL points to
    ///
    /// # Errors
    ///
    /// Returns an error if the download fails
    pub fn download_github_file(&self, url: &GitHubUrl, dest_path: &Path) -> Result<()>
    {
        self.download_file(&format!("{}/{}", self.raw_repo_url(url), url.path), dest_path)
    }
}

/// Repository identity for tarball deduplication within a single command run
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RepoTarballKey
{
    pub owner:  String,
    pub repo:   String,
    pub branch: String
}

impl RepoTarballKey
{
    /// Builds a key from a parsed GitHub URL
    pub fn from_github_url(url: &GitHubUrl) -> Self
    {
        Self { owner: url.owner.clone(), repo: url.repo.clone(), branch: url.branch.clone() }
    }
}

/// Deduplicates tarball downloads and extraction within one templates/init run
pub struct RepoTarballCache
{
    roots: std::collections::HashMap<RepoTarballKey, (tempfile::TempDir, PathBuf)>
}

impl RepoTarballCache
{
    /// Creates an empty tarball cache
    pub fn new() -> Self
    {
        Self { roots: std::collections::HashMap::new() }
    }

    /// Returns the extracted repository root directory, downloading once per key
    ///
    /// # Errors
    ///
    /// Returns an error if tarball download or extraction fails
    pub fn repo_root(&mut self, github: &GitHub, key: &RepoTarballKey) -> Result<&Path>
    {
        if self.roots.contains_key(key) == false
        {
            let extracted = github.download_repo_tarball_bytes(&key.owner, &key.repo, &key.branch).and_then(|bytes| extract_to_temp(&bytes))?;
            self.roots.insert(key.clone(), extracted);
        }

        Ok(&self.roots.get(key).expect("repo tarball cache entry").1)
    }
}

impl Default for RepoTarballCache
{
    fn default() -> Self
    {
        Self::new()
    }
}

/// Extracts a `.tar.gz` archive into a new temporary directory, returning it with the archive's root directory
fn extract_to_temp(archive: &[u8]) -> Result<(tempfile::TempDir, PathBuf)>
{
    // Creating the temp dir cannot fail in tests; chaining it with the extraction shares one error path.
    tempfile::TempDir::new().map_err(anyhow::Error::from).and_then(|temp_dir| extract_tarball_gz(archive, temp_dir.path()).map(|root| (temp_dir, root)))
}

/// Extracts a `.tar.gz` archive into `dest`, returning its single top-level directory
///
/// GitHub tarballs (`owner-repo-<sha>/`) and catalog archives both hold exactly one top-level
/// directory. Symlinks and special entries are skipped for cross-platform safety.
///
/// # Errors
///
/// Returns an error if the archive is invalid or paths are unsafe
pub fn extract_tarball_gz(archive: &[u8], dest: &Path) -> Result<PathBuf>
{
    fs::create_dir_all(dest)?;

    let decoder = GzDecoder::new(archive);
    let mut archive = Archive::new(decoder);

    // `entries()` only fails on an archive that was already read from, which cannot happen here.
    for entry in archive.entries().into_iter().flatten()
    {
        let mut entry = entry?;
        let entry_type = entry.header().entry_type();
        // Symlinks, special files, unreadable paths and paths leaving `dest` are skipped.
        let safe_path = entry.path().is_ok_and(|path| path.components().all(|component| component != std::path::Component::ParentDir));
        if (entry_type.is_file() == true || entry_type.is_dir() == true) && safe_path == true
        {
            entry.unpack_in(dest)?;
        }
    }

    single_subdirectory(dest)
}

/// Finds the sole top-level directory of an extracted archive
fn single_subdirectory(dest: &Path) -> Result<PathBuf>
{
    let mut children: Vec<PathBuf> = crate::utils::read_dir_lenient(dest).map(|entry| entry.path()).filter(|path| path.is_dir() == true).collect();

    if children.len() == 1
    {
        return Ok(children.remove(0));
    }

    Err(anyhow::anyhow!("Expected one root directory in the archive, found {}", children.len()))
}

/// Discovers the skills a GitHub URL points at inside its extracted repository
///
/// The URL's path selects a subdirectory of `repo_root`. Warns on `ui`, naming `source`, when no
/// directory there holds a `SKILL.md`. A `SKILL.md` at the repository root is named from its `name`
/// frontmatter, or after the repository: the extracted directory is called `owner-repo-<commit>`,
/// which would change the skill's name with every commit (SPEC-06).
pub fn discover_skills_at(repo_root: &Path, url: &GitHubUrl, source: &str, ui: &Ui) -> Vec<(String, PathBuf)>
{
    let search_root = if url.path.is_empty() == true
    {
        repo_root.to_path_buf()
    }
    else
    {
        repo_root.join(&url.path)
    };
    let mut discovered = discover_skills_in_dir(&search_root);
    match discovered.first_mut()
    {
        | None => ui.warn(&format!("No skills found (no SKILL.md) at {}", source.yellow())),
        | Some((name, path)) if url.path.is_empty() == true && *path == search_root =>
        {
            *name = fs::read_to_string(path.join("SKILL.md")).ok().and_then(|content| frontmatter_name(&content)).unwrap_or_else(|| url.repo.clone());
        }
        | Some(_) =>
        {}
    }
    discovered
}

/// The `name` field of a `SKILL.md`'s YAML frontmatter, if it has one
fn frontmatter_name(content: &str) -> Option<String>
{
    let mut lines = content.lines();
    require!(lines.next().map(str::trim) == Some("---"), None);
    lines
        .take_while(|line| line.trim() != "---")
        .find_map(|line| line.strip_prefix("name:"))
        .map(|value| value.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
        .filter(|name| name.is_empty() == false)
}

/// Discovers skills by scanning a local directory tree for `SKILL.md` files
///
/// If `search_root` itself contains `SKILL.md`, it is treated as a single skill named from
/// the directory. Otherwise subdirectories containing `SKILL.md` are returned.
pub fn discover_skills_in_dir(search_root: &Path) -> Vec<(String, PathBuf)>
{
    if search_root.is_dir() == false
    {
        return Vec::new();
    }

    if search_root.join("SKILL.md").is_file() == true
    {
        let name = search_root.file_name().unwrap_or_default().to_string_lossy().into_owned();
        return vec![(name, search_root.to_path_buf())];
    }

    let mut found = Vec::new();
    discover_skills_in_dir_recursive(search_root, &mut found);
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found
}

fn discover_skills_in_dir_recursive(dir: &Path, found: &mut Vec<(String, PathBuf)>)
{
    // An unreadable directory contributes no skills.
    for entry in crate::utils::read_dir_lenient(dir)
    {
        let path = entry.path();
        if path.is_dir() == true && path.join("SKILL.md").is_file() == true
        {
            found.push((entry.file_name().to_string_lossy().into_owned(), path));
        }
        else if path.is_dir() == true
        {
            discover_skills_in_dir_recursive(&path, found);
        }
    }
}

/// Copies an extracted skill directory tree into a destination directory
///
/// # Errors
///
/// Returns an error if copying fails
pub fn copy_skill_tree(source: &Path, dest: &Path) -> Result<()>
{
    if dest.exists() == true
    {
        fs::remove_dir_all(dest)?;
    }
    fs::create_dir_all(dest.parent().unwrap_or(dest))?;
    copy_dir_all(source, dest)?;
    Ok(())
}

/// Parsed components of a GitHub tree/blob URL
#[derive(Debug, Clone)]
pub struct GitHubUrl
{
    pub owner:  String,
    pub repo:   String,
    pub branch: String,
    pub path:   String
}

/// One entry of the GitHub commit list; only its id is used
#[derive(serde::Deserialize)]
struct CommitRef
{
    sha: String
}

/// Check if a source string is any URL (http/https)
pub fn is_url(source: &str) -> bool
{
    source.starts_with("http://") || source.starts_with("https://")
}

/// Parse a full GitHub URL into its components
///
/// Accepts URLs like:
/// - `https://github.com/owner/repo/tree/branch/path`
/// - `https://github.com/owner/repo/blob/branch/path`
/// - `https://github.com/owner/repo` (defaults to branch `main`, empty path)
///
/// # Arguments
///
/// * `url` - Full GitHub URL
///
/// # Returns
///
/// Parsed `GitHubUrl` or None if the URL is not a valid GitHub URL
pub fn parse_github_url(url: &str) -> Option<GitHubUrl>
{
    let rest = url.strip_prefix("https://github.com/").or_else(|| url.strip_prefix("http://github.com/"))?;
    let parts: Vec<&str> = rest.split('/').collect();
    require!(parts.len() >= 2, None);

    let (owner, repo) = (parts[0].to_string(), parts[1].to_string());
    if parts.len() >= 4 && (parts[2] == "tree" || parts[2] == "blob")
    {
        return Some(GitHubUrl { owner, repo, branch: parts[3].to_string(), path: parts[4..].join("/") });
    }

    // A bare repository URL or an unrecognized structure uses the default branch `main`
    Some(GitHubUrl { owner, repo, branch: "main".to_string(), path: String::new() })
}

#[cfg(test)] mod tests;
