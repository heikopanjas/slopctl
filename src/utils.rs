//! Utility functions for slopctl

use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command
};

use owo_colors::OwoColorize;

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

/// Prompts the user for confirmation and returns true if they confirm
///
/// Displays the prompt and waits for user input. Returns true only if
/// the user enters 'y' or 'Y'.
///
/// # Arguments
///
/// * `prompt` - The confirmation prompt to display
///
/// # Errors
///
/// Returns an error if reading from stdin fails
pub fn confirm_action(prompt: &str) -> Result<bool>
{
    print!("{}", prompt);
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;

    Ok(input.trim().eq_ignore_ascii_case("y"))
}

/// Response from interactive file modification prompt
#[derive(Debug, PartialEq)]
pub enum FileActionResponse
{
    Skip,
    Overwrite,
    Quit
}

/// Prompts user for action when a modified file is detected
///
/// Shows the file path and SHA checksums, then presents options to:
/// - Skip (keep local version)
/// - Overwrite (use new template)
/// - Show diff
/// - Quit operation
///
/// # Arguments
///
/// * `file_path` - Path to the modified file
/// * `original_sha` - SHA checksum when file was originally installed
/// * `current_sha` - Current SHA checksum of the file
/// * `template_path` - Path to the new template file (for diff)
///
/// # Returns
///
/// Returns the user's choice or an error if input fails
///
/// # Errors
///
/// Returns an error if reading from stdin fails or showing diff fails
pub fn prompt_file_modification(file_path: &Path, original_sha: &str, current_sha: &str, template_path: &Path) -> Result<FileActionResponse>
{
    loop
    {
        println!();
        println!("{} {}", "File has been modified:".yellow(), file_path.display().yellow().bold());
        println!();
        println!("  Original SHA: {}", original_sha.dimmed());
        println!("  Current SHA:  {}", current_sha.dimmed());
        println!();
        println!("Options:");
        println!("  [{}] Skip (keep your version)", "s".green().bold());
        println!("  [{}] Overwrite (use new template)", "o".red().bold());
        println!("  [{}] Show diff", "d".blue().bold());
        println!("  [{}] Quit operation", "q".yellow().bold());
        println!();
        print!("{} ", "Choice:".cyan());
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let choice = input.trim().to_lowercase();

        match choice.as_str()
        {
            | "s" | "skip" => return Ok(FileActionResponse::Skip),
            | "o" | "overwrite" => return Ok(FileActionResponse::Overwrite),
            | "q" | "quit" => return Ok(FileActionResponse::Quit),
            | "d" | "diff" =>
            {
                show_diff(file_path, template_path)?;
            }
            | _ =>
            {
                println!("{} Invalid choice. Please enter s, o, d, or q.", "!".red());
            }
        }
    }
}

/// Shows a diff between two files using external diff command
///
/// Attempts to use `diff -u` for unified diff output. If diff command
/// is not available, shows a simple notification.
///
/// # Arguments
///
/// * `file_a` - First file path (current version)
/// * `file_b` - Second file path (new template)
///
/// # Errors
///
/// Returns an error if diff command execution fails
fn show_diff(file_a: &Path, file_b: &Path) -> Result<()>
{
    println!();
    println!("{}", "═".repeat(80).dimmed());

    // Try to use external diff command
    let result = Command::new("diff").arg("-u").arg("--color=auto").arg(file_a).arg(file_b).status();

    match result
    {
        | Ok(status) =>
        {
            // diff returns 0 if files are identical, 1 if different, 2 on error
            if status.code() == Some(2)
            {
                println!("{} Error running diff command", "!".red());
                show_simple_diff(file_a, file_b)?;
            }
        }
        | Err(_) =>
        {
            // diff command not available, show simple comparison
            println!("{} diff command not available, showing file sizes:", "!".yellow());
            show_simple_diff(file_a, file_b)?;
        }
    }

    println!("{}", "═".repeat(80).dimmed());
    println!();

    Ok(())
}

/// Shows a simple file comparison when diff command is not available
///
/// # Arguments
///
/// * `file_a` - First file path
/// * `file_b` - Second file path
///
/// # Errors
///
/// Returns an error if file metadata cannot be read
fn show_simple_diff(file_a: &Path, file_b: &Path) -> Result<()>
{
    let meta_a = fs::metadata(file_a)?;
    let meta_b = fs::metadata(file_b)?;

    println!("  Current file:  {} ({} bytes)", file_a.display(), meta_a.len());
    println!("  Template file: {} ({} bytes)", file_b.display(), meta_b.len());

    // Show first few lines of each file
    let content_a = fs::read_to_string(file_a).unwrap_or_else(|_| String::from("<binary file>"));
    let content_b = fs::read_to_string(file_b).unwrap_or_else(|_| String::from("<binary file>"));

    let lines_a: Vec<&str> = content_a.lines().take(5).collect();
    let lines_b: Vec<&str> = content_b.lines().take(5).collect();

    println!();
    println!("  Current file (first 5 lines):");
    for line in lines_a
    {
        println!("    {}", line.dimmed());
    }

    println!();
    println!("  Template file (first 5 lines):");
    for line in lines_b
    {
        println!("    {}", line.dimmed());
    }

    Ok(())
}

#[cfg(test)] mod tests;
