//! Utility functions for slopctl

use std::{
    collections::HashMap,
    fs, io,
    io::{BufRead, Write},
    path::{Path, PathBuf}
};

use serde::{Serialize, de::DeserializeOwned};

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

/// The readable entries of a directory; an unreadable directory or entry is skipped
pub(crate) fn read_dir_lenient(dir: &Path) -> impl Iterator<Item = fs::DirEntry>
{
    fs::read_dir(dir).into_iter().flatten().flatten()
}

/// Reads and parses a YAML file
///
/// A file that cannot be read is reported like one that cannot be parsed, through one error path.
///
/// # Errors
///
/// Returns an error if the file cannot be read or is not valid YAML for `T`
pub(crate) fn read_yaml<T: DeserializeOwned>(path: &Path) -> Result<T>
{
    fs::read_to_string(path).map_err(anyhow::Error::from).and_then(|content| serde_yaml::from_str(&content).map_err(anyhow::Error::from))
}

/// Writes `value` as YAML to `path`
///
/// Serializing cannot fail in practice, so it shares the write's error path.
///
/// # Errors
///
/// Returns an error if the file cannot be written
pub(crate) fn write_yaml<T: Serialize>(path: &Path, value: &T) -> io::Result<()>
{
    serde_yaml::to_string(value).map_err(io::Error::other).and_then(|yaml| fs::write(path, yaml))
}

/// Writes `content` to `path`, creating its parent directories first
///
/// # Errors
///
/// Returns an error if a directory or the file cannot be written
pub(crate) fn write_file_with_mkdir(path: &Path, content: impl AsRef<[u8]>) -> io::Result<()>
{
    // `with_file_name("")` is the parent directory without an `Option` (empty for a bare file name).
    fs::create_dir_all(path.with_file_name("")).and_then(|()| fs::write(path, content))
}

/// Normalizes a path lexically for comparisons and map lookups
///
/// The path is made absolute and `.` and `..` components are folded, without touching the
/// filesystem. Symlinks are deliberately not resolved (SPEC-49): `CLAUDE.md` linked to
/// `AGENTS.md` stays its own target, so its template is never keyed as AGENTS.md. An empty path
/// is returned unchanged.
pub fn normalize_path(path: &Path) -> PathBuf
{
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut normalized = PathBuf::new();
    // `components` already drops `.` from an absolute path; only `..` is left to fold.
    for component in absolute.components()
    {
        match component
        {
            | std::path::Component::ParentDir =>
            {
                normalized.pop();
            }
            | other => normalized.push(other)
        }
    }
    normalized
}

/// SHA-256 over every file below `dir`: each relative path (with `/`) and content, in path order
///
/// Records the state of a local catalog, so `--verify` notices a change to any of its files (SPEC-08).
///
/// # Errors
///
/// Returns an error if the directory or a file cannot be read
pub fn hash_tree(dir: &Path) -> Result<String>
{
    use sha2::{Digest, Sha256};

    let mut files = Vec::new();
    let mut hasher = Sha256::new();
    // A file listed a moment ago can be read; listing and reading share one error path.
    collect_files_recursive(dir, &mut files).and_then(|()| {
        let mut entries: Vec<(String, &PathBuf)> =
            files.iter().map(|file| (file.strip_prefix(dir).unwrap_or(file).to_string_lossy().replace('\\', "/"), file)).collect();
        entries.sort();
        entries
            .into_iter()
            .try_for_each(|(relative, file)| {
                fs::read(file).map(|content| {
                    hasher.update(relative.as_bytes());
                    hasher.update([0]);
                    hasher.update(content);
                    hasher.update([0]);
                })
            })
            .map_err(anyhow::Error::from)
    })?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// Resolves a path through the filesystem, or returns it unchanged when that fails
///
/// Only for the identity of a directory such as the workspace, spelled differently through a
/// symlinked parent or a Windows short name. Targets are compared with [`normalize_path`], which
/// never resolves a link.
pub fn canonical_path(path: &Path) -> PathBuf
{
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// True when `path` itself is a symbolic link, whether or not its target exists
///
/// slopctl never writes through a link at a target: the user chose to link that file (SPEC-49).
pub fn is_symlink(path: &Path) -> bool
{
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

/// Renders `target` relative to `workspace` for display; paths outside it stay absolute
pub(crate) fn display_path(target: &Path, workspace: &Path) -> String
{
    target.strip_prefix(workspace).unwrap_or(target).display().to_string()
}

/// Wording of a defaults catalog's validation errors
pub(crate) struct CatalogKind
{
    /// The catalog, e.g. `agent defaults`
    pub catalog:   &'static str,
    /// One entry, e.g. `agent`
    pub entry:     &'static str,
    /// An entry in the duplicate-name error, e.g. `agent defaults entry`
    pub duplicate: &'static str,
    /// The schema version this slopctl reads
    pub version:   u32,
    /// Command that fetches a current copy, e.g. `agents`
    pub command:   &'static str
}

/// Loads `file` from `dir` and validates it as a defaults catalog
///
/// # Errors
///
/// Returns an error if the file is missing, unreadable, unparsable, or fails `validate`
pub(crate) fn load_catalog<T: DeserializeOwned>(dir: &Path, file: &str, validate: fn(&T) -> Result<()>) -> Result<T>
{
    let path = dir.join(file);
    require!(path.exists() == true, Err(anyhow::anyhow!("{} not found in global template directory", file)));
    fs::read_to_string(&path).map_err(anyhow::Error::from).and_then(|content| parse_catalog(&content, validate))
}

/// Parses YAML `content` as a defaults catalog and validates it
///
/// # Errors
///
/// Returns an error if the YAML cannot be parsed or fails `validate`
pub(crate) fn parse_catalog<T: DeserializeOwned>(content: &str, validate: fn(&T) -> Result<()>) -> Result<T>
{
    serde_yaml::from_str(content).map_err(anyhow::Error::from).and_then(|catalog| validate(&catalog).map(|()| catalog))
}

/// Checks the parts every defaults catalog shares: the expected version, at least one entry, and unique non-empty names
///
/// # Errors
///
/// Returns an error naming the first problem, worded for `kind`
pub(crate) fn validate_named_entries(version: u32, names: &[&str], kind: &CatalogKind) -> Result<()>
{
    require!(
        version == kind.version,
        Err(anyhow::anyhow!(
            "unsupported {} version: {} (this slopctl reads version {}; run 'slopctl {} --update')", kind.catalog, version, kind.version, kind.command
        ))
    );
    require!(names.is_empty() == false, Err(anyhow::anyhow!("{} catalog must contain at least one {}", kind.catalog, kind.entry)));

    let mut seen = std::collections::HashSet::new();
    for name in names
    {
        if name.trim().is_empty() == true
        {
            return Err(anyhow::anyhow!("{} name cannot be empty", kind.entry));
        }
        if seen.insert(*name) == false
        {
            return Err(anyhow::anyhow!("duplicate {}: {}", kind.duplicate, name));
        }
    }
    Ok(())
}

/// The keys of a name-keyed catalog map, sorted
pub(crate) fn sorted_keys<V>(map: &HashMap<String, V>) -> Vec<&str>
{
    let mut names: Vec<&str> = map.keys().map(String::as_str).collect();
    names.sort_unstable();
    names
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

/// Prompt that answers every question with yes without showing it (`--yes`)
pub struct AssumeYes;

impl Prompt for AssumeYes
{
    fn confirm(&mut self, _question: &str) -> Result<bool>
    {
        Ok(true)
    }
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
