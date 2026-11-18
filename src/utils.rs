//! Utility functions for slopctl

use std::{
    env, fs,
    io::{BufRead, Write},
    path::{Path, PathBuf}
};

use crate::Result;

/// Returns the global template cache directory.
///
/// `$XDG_CACHE_HOME/slopctl/templates` when `XDG_CACHE_HOME` is set, otherwise
/// `$HOME/.cache/slopctl/templates`. Same on all platforms — this intentionally
/// does not use `dirs::cache_dir()`, which would give `~/Library/Caches` on
/// macOS and `%LOCALAPPDATA%` on Windows.
///
/// # Errors
///
/// Returns an error if the home directory cannot be determined and
/// `XDG_CACHE_HOME` is not set.
pub fn global_cache_dir() -> Result<PathBuf>
{
    let cache_root = if let Ok(xdg_cache) = env::var("XDG_CACHE_HOME")
    {
        PathBuf::from(xdg_cache)
    }
    else if let Some(home) = dirs::home_dir()
    {
        home.join(".cache")
    }
    else
    {
        return Err(anyhow::anyhow!("Could not determine cache directory"));
    };

    Ok(cache_root.join("slopctl").join("templates"))
}

/// Recursively copies all files and directories from source to destination
///
/// This function creates the destination directory if it doesn't exist and
/// copies all contents from the source directory, maintaining the directory
/// structure.
///
/// # Arguments
///
/// * `src` - Source directory path
/// * `dst` - Destination directory path
///
/// # Returns
///
/// The number of files copied. macOS Finder junk (`.DS_Store`) is skipped.
///
/// # Errors
///
/// Returns an error if:
/// - Directory creation fails
/// - Reading directory entries fails
/// - File or directory copy operations fail
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
///
/// use slopctl::copy_dir_all;
///
/// let src = Path::new("/path/to/source");
/// let dst = Path::new("/path/to/dest");
/// let copied = copy_dir_all(src, dst).expect("Failed to copy directory");
/// println!("copied {} file(s)", copied);
/// ```
pub fn copy_dir_all(src: &Path, dst: &Path) -> Result<usize>
{
    fs::create_dir_all(dst)?;

    let mut copied = 0usize;
    for entry in fs::read_dir(src)?
    {
        let entry = entry?;
        let path = entry.path();
        let file_name = entry.file_name();

        // Finder junk must not end up in template caches or workspaces.
        if file_name.to_string_lossy() != ".DS_Store"
        {
            let dst_path = dst.join(file_name);
            if path.is_dir()
            {
                copied += copy_dir_all(&path, &dst_path)?;
            }
            else
            {
                fs::copy(&path, &dst_path)?;
                copied += 1;
            }
        }
    }

    Ok(copied)
}

/// Rewrites a relative source into an absolute path inside `base`
///
/// Used for sources of overlay agents and template layers, whose files live outside the baseline
/// cache: absolute paths let every existing `config_dir.join(source)` site resolve them unchanged.
/// URLs, absolute paths and `..` components are rejected so a source stays inside `base`.
/// `std::path::absolute` is used on the base instead of `canonicalize` to avoid `\\?\` paths on
/// Windows.
///
/// # Errors
///
/// Returns an error if the source is a URL, escapes `base`, is empty, or is not valid UTF-8
pub(crate) fn rebase_source(source: &str, base: &Path) -> Result<String>
{
    require!(source.contains("://") == false, Err(anyhow::anyhow!("source '{}' must be a relative path, URLs are not allowed", source)));

    let joined = std::path::absolute(base)?.join(safe_relative_path(source)?);
    // Components never keep a trailing separator, which `derive_name` relies on.
    joined.to_str().map(str::to_string).ok_or_else(|| anyhow::anyhow!("source '{}' resolves to a non-UTF-8 path", source))
}

/// Parses a relative path that must stay inside its base directory
///
/// # Errors
///
/// Returns an error for absolute paths, `..` components, or a path naming nothing
pub(crate) fn safe_relative_path(path: &str) -> Result<PathBuf>
{
    let mut relative = PathBuf::new();
    for component in Path::new(path).components()
    {
        match component
        {
            | std::path::Component::Normal(part) => relative.push(part),
            | std::path::Component::CurDir =>
            {}
            | std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_) =>
            {
                return Err(anyhow::anyhow!("path '{}' must stay inside its base directory", path));
            }
        }
    }
    require!(relative.as_os_str().is_empty() == false, Err(anyhow::anyhow!("path '{}' must name a file or directory", path)));
    Ok(relative)
}

/// Copies a file from source to target, creating parent directories if needed
///
/// # Arguments
///
/// * `source` - Source file path
/// * `target` - Target file path
///
/// # Errors
///
/// Returns an error if directory creation or file copy fails
pub fn copy_file_with_mkdir(source: &Path, target: &Path) -> Result<()>
{
    if let Some(parent) = target.parent()
    {
        fs::create_dir_all(parent).map_err(|e| anyhow::anyhow!("Failed to create directory {}: {}", parent.display(), e))?;
    }
    fs::copy(source, target).map_err(|e| anyhow::anyhow!("Failed to copy {} to {}: {}", source.display(), target.display(), e))?;
    Ok(())
}

/// Removes a file and attempts to clean up empty parent directories
///
/// After removing the file, tries to remove up to 2 levels of parent
/// directories if they are empty. Errors during parent cleanup are ignored.
///
/// # Arguments
///
/// * `path` - Path to the file to remove
///
/// # Errors
///
/// Returns an error if file removal fails
pub fn remove_file_and_cleanup_parents(path: &Path) -> Result<()>
{
    fs::remove_file(path)?;

    // Try to remove empty parent directories (up to 2 levels)
    if let Some(parent) = path.parent()
    {
        let _ = fs::remove_dir(parent); // Ignore errors - directory might not be empty
        if let Some(grandparent) = parent.parent()
        {
            let _ = fs::remove_dir(grandparent);
        }
    }

    Ok(())
}

/// Recursively collects all files under a directory
///
/// Walks the directory tree and appends the absolute path of every file
/// (not directory) to the supplied accumulator. Directory entries that
/// cannot be read are silently skipped.
///
/// # Arguments
///
/// * `dir` - Root directory to walk
/// * `files` - Accumulator for discovered file paths
///
/// # Errors
///
/// Returns an error if `dir` cannot be read
pub fn collect_files_recursive(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()>
{
    for entry in fs::read_dir(dir)?
    {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() == true
        {
            collect_files_recursive(&path, files)?;
        }
        else
        {
            files.push(path);
        }
    }
    Ok(())
}

/// Asks the user yes/no questions
///
/// Commands take a `Prompt` instead of reading the terminal directly, so tests can
/// answer with a scripted double and check which questions were asked.
pub trait Prompt
{
    /// Asks `question` and returns true when the answer is yes
    ///
    /// # Errors
    ///
    /// Returns an error if the question cannot be shown or the answer cannot be read
    fn confirm(&mut self, question: &str) -> Result<bool>;
}

/// Prompt that writes questions to `output` and reads one answer line per question from `input`
///
/// Only `y` or `Y` (surrounding whitespace ignored) counts as yes. The terminal prompt is
/// `LinePrompt::new(io::BufReader::new(io::stdin()), io::stdout())`.
pub struct LinePrompt<R, W>
{
    input:  R,
    output: W
}

impl<R: BufRead, W: Write> LinePrompt<R, W>
{
    /// Creates a prompt on the given answer source and question destination
    pub fn new(input: R, output: W) -> Self
    {
        Self { input, output }
    }
}

impl<R: BufRead, W: Write> Prompt for LinePrompt<R, W>
{
    fn confirm(&mut self, question: &str) -> Result<bool>
    {
        write!(self.output, "{}", question)?;
        self.output.flush()?;

        let mut answer = String::new();
        self.input.read_line(&mut answer)?;
        Ok(answer.trim().eq_ignore_ascii_case("y"))
    }
}

#[cfg(test)] mod tests;
