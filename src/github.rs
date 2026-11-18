//! GitHub access for template and skill downloads
//!
//! [`GitHub`] holds the API and raw-content endpoints plus the sleep function used for
//! retries and throttling. Production uses [`GitHub::default`]; tests point it at a local
//! mock server and skip the waits. URL parsing, tarball extraction, and local skill
//! discovery are plain functions.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant}
};

use flate2::read::GzDecoder;
use reqwest::{
    blocking::Client,
    header::{ACCEPT, USER_AGENT}
};
use tar::Archive;

use crate::{Result, utils::copy_dir_all};

static GITHUB_CLIENT: OnceLock<Client> = OnceLock::new();
static RAW_DOWNLOAD_THROTTLE: Mutex<Option<Instant>> = Mutex::new(None);

const MAX_HTTP_RETRIES: u32 = 5;
const RAW_DOWNLOAD_MIN_GAP: Duration = Duration::from_millis(150);
const RATE_LIMIT_MESSAGE: &str = "GitHub rate limit exceeded; wait and retry 'slopctl templates --update'";

/// GitHub REST API base URL
pub const GITHUB_API_BASE: &str = "https://api.github.com";

/// GitHub raw file content base URL
pub const GITHUB_RAW_BASE: &str = "https://raw.githubusercontent.com";

fn github_client() -> &'static Client
{
    GITHUB_CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent("slopctl")
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(300))
            .build()
            .expect("failed to build GitHub HTTP client")
    })
}

/// Returns seconds to wait from a GitHub `Retry-After` header, or a default backoff
fn retry_after_secs(response: &reqwest::blocking::Response) -> u64
{
    response.headers().get("retry-after").and_then(|value| value.to_str().ok()).and_then(|value| value.parse::<u64>().ok()).unwrap_or(2).min(60)
}

/// Endpoints and timing for GitHub downloads
///
/// Every network call goes through this value, so the hosts and the waits between
/// retries are injectable: tests use a local mock server and a no-op `sleep`.
#[derive(Debug, Clone)]
pub struct GitHub
{
    /// REST API base URL (tarballs), without a trailing slash
    pub(crate) api_base: String,
    /// Raw file content base URL, without a trailing slash
    pub(crate) raw_base: String,
    /// Waits between retries and between throttled raw downloads
    pub(crate) sleep:    fn(Duration)
}

impl Default for GitHub
{
    fn default() -> Self
    {
        Self { api_base: GITHUB_API_BASE.to_string(), raw_base: GITHUB_RAW_BASE.to_string(), sleep: thread::sleep }
    }
}

impl GitHub
{
    /// Builds the raw content URL for a file below a parsed GitHub URL's path
    pub fn raw_file_url(&self, url: &GitHubUrl, file_path: &str) -> String
    {
        if url.path.is_empty() == true
        {
            format!("{}/{}/{}/{}/{}", self.raw_base, url.owner, url.repo, url.branch, file_path)
        }
        else
        {
            format!("{}/{}/{}/{}/{}/{}", self.raw_base, url.owner, url.repo, url.branch, url.path, file_path)
        }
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
            let mut request = github_client().get(url).header(USER_AGENT, "slopctl");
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
                return Err(anyhow::anyhow!("GitHub request failed: HTTP {} for {}", status, url));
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
        let mut guard = RAW_DOWNLOAD_THROTTLE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = *guard
        {
            let elapsed = last.elapsed();
            if elapsed < RAW_DOWNLOAD_MIN_GAP
            {
                (self.sleep)(RAW_DOWNLOAD_MIN_GAP - elapsed);
            }
        }
        *guard = Some(Instant::now());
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

    /// Downloads a repository tarball, extracts it into `staging`, and returns the repo root path
    ///
    /// # Errors
    ///
    /// Returns an error if download or extraction fails
    pub fn fetch_repo_extracted_into(&self, owner: &str, repo: &str, branch: &str, staging: &Path) -> Result<PathBuf>
    {
        let bytes = self.download_repo_tarball_bytes(owner, repo, branch)?;
        extract_tarball_gz(&bytes, staging)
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
        if let Some(parent) = dest_path.parent()
        {
            fs::create_dir_all(parent)?;
        }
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
        let raw_url = format!("{}/{}/{}/{}/{}", self.raw_base, url.owner, url.repo, url.branch, url.path);
        self.download_file(&raw_url, dest_path)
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
            let temp_dir = tempfile::TempDir::new()?;
            let bytes = github.download_repo_tarball_bytes(&key.owner, &key.repo, &key.branch)?;
            let root = extract_tarball_gz(&bytes, temp_dir.path())?;
            self.roots.insert(key.clone(), (temp_dir, root));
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

/// Extracts a `.tar.gz` archive into `dest`, returning the GitHub root directory path
///
/// GitHub tarballs contain a single top-level directory (`owner-repo-<sha>/`). Symlinks and
/// special entries are skipped for cross-platform safety.
///
/// # Errors
///
/// Returns an error if the archive is invalid or paths are unsafe
pub fn extract_tarball_gz(archive: &[u8], dest: &Path) -> Result<PathBuf>
{
    fs::create_dir_all(dest)?;

    let decoder = GzDecoder::new(archive);
    let mut archive = Archive::new(decoder);

    for entry in archive.entries()?
    {
        let mut entry = entry?;
        let entry_type = entry.header().entry_type();

        if entry_type.is_file() == false && entry_type.is_dir() == false
        {
            continue;
        }

        let path = entry.path()?.into_owned();
        if path.components().any(|component| component == std::path::Component::ParentDir) == true
        {
            continue;
        }

        entry.unpack_in(dest)?;
    }

    single_subdirectory(dest)
}

/// Finds the sole top-level directory GitHub adds to repository tarballs
fn single_subdirectory(dest: &Path) -> Result<PathBuf>
{
    let mut children = fs::read_dir(dest)?.filter_map(|entry| entry.ok()).filter(|entry| entry.path().is_dir() == true).map(|entry| entry.path()).collect::<Vec<_>>();

    if children.len() == 1
    {
        return Ok(children.remove(0));
    }

    Err(anyhow::anyhow!("Expected one root directory in GitHub tarball, found {}", children.len()))
}

/// Joins a template-relative source path with an optional repository subpath prefix
pub fn repo_relative_template_path(parsed: &GitHubUrl, source: &str) -> PathBuf
{
    if parsed.path.is_empty() == true
    {
        PathBuf::from(source)
    }
    else
    {
        Path::new(&parsed.path).join(source)
    }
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
        let name = search_root.file_name().and_then(|value| value.to_str()).unwrap_or("skill").to_string();
        return vec![(name, search_root.to_path_buf())];
    }

    let mut found = Vec::new();
    discover_skills_in_dir_recursive(search_root, &mut found);
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found
}

fn discover_skills_in_dir_recursive(dir: &Path, found: &mut Vec<(String, PathBuf)>)
{
    let Ok(entries) = fs::read_dir(dir)
    else
    {
        return;
    };

    for entry in entries.flatten()
    {
        let path = entry.path();
        if path.is_dir() == false
        {
            continue;
        }

        if path.join("SKILL.md").is_file() == true
        {
            if let Some(name) = path.file_name().and_then(|value| value.to_str())
            {
                found.push((name.to_string(), path));
            }
        }
        else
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

/// Check if a string is a GitHub URL (full URL, not shorthand)
pub fn is_github_url(source: &str) -> bool
{
    source.starts_with("https://github.com/") || source.starts_with("http://github.com/")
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
    if is_github_url(url) == false
    {
        return None;
    }

    let parts: Vec<&str> = url.split('/').collect();
    let github_idx = parts.iter().position(|&p| p == "github.com")?;

    if parts.len() < github_idx + 3
    {
        return None;
    }

    let owner = parts[github_idx + 1].to_string();
    let repo = parts[github_idx + 2].to_string();

    // Bare repo URL: https://github.com/owner/repo
    if parts.len() <= github_idx + 3
    {
        return Some(GitHubUrl { owner, repo, branch: "main".to_string(), path: String::new() });
    }

    // URL with tree/blob: https://github.com/owner/repo/tree/branch/path
    if parts.len() >= github_idx + 5
    {
        let tree_or_blob = parts[github_idx + 3];
        if tree_or_blob == "tree" || tree_or_blob == "blob"
        {
            let branch = parts[github_idx + 4].to_string();
            let path = if parts.len() > github_idx + 5
            {
                parts[github_idx + 5..].join("/")
            }
            else
            {
                String::new()
            };
            return Some(GitHubUrl { owner, repo, branch, path });
        }
    }

    // Unrecognized structure, default to main
    Some(GitHubUrl { owner, repo, branch: "main".to_string(), path: String::new() })
}

#[cfg(test)] mod tests;
