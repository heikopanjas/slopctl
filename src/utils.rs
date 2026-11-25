//! Utility functions for slopctl

use std::{
    fs,
    io::{BufRead, Write},
    path::{Path, PathBuf}
};

use crate::Result;

/// Returns the global template cache directory
///
/// `$XDG_CACHE_HOME/slopctl/templates` when `XDG_CACHE_HOME` is set, otherwise
/// `<home>/.cache/slopctl/templates`. Same on all platforms — this intentionally
/// does not use `dirs::cache_dir()`, which would give `~/Library/Caches` on
/// macOS and `%LOCALAPPDATA%` on Windows.
///
/// # Arguments
///
/// * `home` - The user's home directory, resolved once in `TemplateManager::new`
/// * `xdg_cache` - The value of `XDG_CACHE_HOME`, read once in `TemplateManager::new`
pub fn global_cache_dir(home: &Path, xdg_cache: Option<String>) -> PathBuf
{
    xdg_cache.map(PathBuf::from).unwrap_or_else(|| home.join(".cache")).join("slopctl").join("templates")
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
/// The number of files copied. macOS Finder junk (`.DS_Store`) and git metadata (`.git`) are skipped.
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
    for entry in read_dir_entries(src)?
    {
        let path = entry.path();
        let file_name = entry.file_name();

        // Finder junk and git metadata must not end up in template caches or workspaces.
        if file_name != ".DS_Store" && file_name != ".git"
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

/// Reads all entries of a directory
///
/// Listing the directory and reading each entry form one `io::Result`, so a single error path
/// covers both a directory that cannot be opened and an entry that cannot be read.
///
/// # Errors
///
/// Returns an error if the directory or one of its entries cannot be read
pub(crate) fn read_dir_entries(dir: &Path) -> Result<Vec<fs::DirEntry>>
{
    Ok(fs::read_dir(dir).and_then(|entries| entries.collect::<std::io::Result<Vec<_>>>())?)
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

    // Remove up to two levels of now-empty parent directories; a non-empty one stays.
    for dir in path.ancestors().skip(1).take(2)
    {
        let _ = fs::remove_dir(dir);
    }

    Ok(())
}

/// Recursively collects all files under a directory
///
/// Walks the directory tree and appends the absolute path of every file
/// (not directory) to the supplied accumulator.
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
    for entry in read_dir_entries(dir)?
    {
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

/// Picks the singular or plural form for `count` items, e.g. `plural(n, "entry", "entries")`
pub(crate) fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str
{
    if count == 1
    {
        one
    }
    else
    {
        many
    }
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
/// `LinePrompt::new(Box::new(io::BufReader::new(io::stdin())), Box::new(io::stdout()))`. Reader and
/// writer are trait objects so there is one compiled copy of the prompt logic, not one per stream type.
pub struct LinePrompt<'a>
{
    input:  Box<dyn BufRead + 'a>,
    output: Box<dyn Write + 'a>
}

impl<'a> LinePrompt<'a>
{
    /// Creates a prompt on the given answer source and question destination
    pub fn new(input: Box<dyn BufRead + 'a>, output: Box<dyn Write + 'a>) -> Self
    {
        Self { input, output }
    }
}

impl Prompt for LinePrompt<'_>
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
