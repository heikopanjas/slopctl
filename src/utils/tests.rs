use std::fs;

use super::*;

#[test]
fn test_copy_dir_all_flat() -> anyhow::Result<()>
{
    let src = tempfile::TempDir::new()?;
    let dst = tempfile::TempDir::new()?;

    fs::write(src.path().join("a.txt"), "hello")?;
    fs::write(src.path().join("b.txt"), "world")?;

    copy_dir_all(src.path(), &dst.path().join("out"))?;

    assert_eq!(fs::read_to_string(dst.path().join("out/a.txt"))?, "hello");
    assert_eq!(fs::read_to_string(dst.path().join("out/b.txt"))?, "world");

    Ok(())
}

#[test]
fn test_copy_dir_all_skips_ds_store() -> anyhow::Result<()>
{
    let src = tempfile::TempDir::new()?;
    let dst = tempfile::TempDir::new()?;

    fs::create_dir_all(src.path().join("sub"))?;
    fs::write(src.path().join("a.txt"), "a")?;
    fs::write(src.path().join(".DS_Store"), "junk")?;
    fs::write(src.path().join("sub/.DS_Store"), "junk")?;
    fs::write(src.path().join("sub/b.txt"), "b")?;
    fs::create_dir_all(src.path().join(".git"))?;
    fs::write(src.path().join(".git/HEAD"), "ref: refs/heads/main\n")?;

    let copied = copy_dir_all(src.path(), &dst.path().join("out"))?;

    assert_eq!(copied, 2, "junk files must not be counted");
    assert!(dst.path().join("out/.git").exists() == false, "git metadata must not be copied");
    assert!(dst.path().join("out/.DS_Store").exists() == false, "top-level junk must not be copied");
    assert!(dst.path().join("out/sub/.DS_Store").exists() == false, "nested junk must not be copied");
    assert!(dst.path().join("out/sub/b.txt").exists() == true);

    Ok(())
}

#[test]
fn test_copy_dir_all_nested() -> anyhow::Result<()>
{
    let src = tempfile::TempDir::new()?;
    let dst = tempfile::TempDir::new()?;

    fs::create_dir_all(src.path().join("sub/deep"))?;
    fs::write(src.path().join("top.txt"), "top")?;
    fs::write(src.path().join("sub/mid.txt"), "mid")?;
    fs::write(src.path().join("sub/deep/leaf.txt"), "leaf")?;

    let copied = copy_dir_all(src.path(), &dst.path().join("out"))?;

    assert_eq!(copied, 3, "copy must report the number of files copied");
    assert_eq!(fs::read_to_string(dst.path().join("out/top.txt"))?, "top");
    assert_eq!(fs::read_to_string(dst.path().join("out/sub/mid.txt"))?, "mid");
    assert_eq!(fs::read_to_string(dst.path().join("out/sub/deep/leaf.txt"))?, "leaf");

    Ok(())
}

#[test]
fn test_copy_file_with_mkdir_creates_parents() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let src = dir.path().join("source.txt");
    let dst = dir.path().join("a/b/c/dest.txt");

    fs::write(&src, "content")?;
    copy_file_with_mkdir(&src, &dst)?;

    assert_eq!(fs::read_to_string(&dst)?, "content");

    Ok(())
}

#[test]
fn test_copy_file_with_mkdir_existing_dir() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let src = dir.path().join("source.txt");
    let dst = dir.path().join("dest.txt");

    fs::write(&src, "data")?;
    copy_file_with_mkdir(&src, &dst)?;

    assert_eq!(fs::read_to_string(&dst)?, "data");

    Ok(())
}

#[test]
fn test_remove_file_and_cleanup_empty_parents() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let nested = dir.path().join("a/b/file.txt");

    fs::create_dir_all(dir.path().join("a/b"))?;
    fs::write(&nested, "temp")?;

    remove_file_and_cleanup_parents(&nested)?;

    assert!(nested.exists() == false);
    assert!(dir.path().join("a/b").exists() == false);
    assert!(dir.path().join("a").exists() == false);

    Ok(())
}

#[test]
fn test_remove_file_and_cleanup_nonempty_parent() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    fs::create_dir_all(dir.path().join("parent"))?;
    fs::write(dir.path().join("parent/keep.txt"), "keep")?;
    fs::write(dir.path().join("parent/remove.txt"), "remove")?;

    remove_file_and_cleanup_parents(&dir.path().join("parent/remove.txt"))?;

    assert!(dir.path().join("parent/remove.txt").exists() == false);
    assert!(dir.path().join("parent").exists() == true);
    assert!(dir.path().join("parent/keep.txt").exists() == true);

    Ok(())
}

#[test]
fn test_remove_file_nonexistent() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let result = remove_file_and_cleanup_parents(&dir.path().join("nonexistent.txt"));
    assert!(result.is_err() == true);

    Ok(())
}

#[test]
fn test_collect_files_recursive_flat() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    fs::write(dir.path().join("a.txt"), "a")?;
    fs::write(dir.path().join("b.txt"), "b")?;

    let mut files = Vec::new();
    collect_files_recursive(dir.path(), &mut files)?;
    files.sort();

    assert_eq!(files.len(), 2);
    assert!(files[0].ends_with("a.txt") == true);
    assert!(files[1].ends_with("b.txt") == true);
    Ok(())
}

#[test]
fn test_collect_files_recursive_nested() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    fs::create_dir_all(dir.path().join("sub"))?;
    fs::write(dir.path().join("top.txt"), "top")?;
    fs::write(dir.path().join("sub/leaf.txt"), "leaf")?;

    let mut files = Vec::new();
    collect_files_recursive(dir.path(), &mut files)?;
    files.sort();

    assert_eq!(files.len(), 2);
    Ok(())
}

/// Writer stub whose writes fail
struct FailingWriter;

impl Write for FailingWriter
{
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize>
    {
        Err(std::io::Error::other("write failed"))
    }

    fn flush(&mut self) -> std::io::Result<()>
    {
        Ok(())
    }
}

/// Writer stub that accepts writes but fails to flush
struct FailingFlush;

impl Write for FailingFlush
{
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize>
    {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()>
    {
        Err(std::io::Error::other("flush failed"))
    }
}

/// Reader stub whose reads fail
struct FailingReader;

impl std::io::Read for FailingReader
{
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize>
    {
        Err(std::io::Error::other("read failed"))
    }
}

#[test]
fn test_line_prompt_accepts_only_y_as_yes() -> anyhow::Result<()>
{
    let mut output: Vec<u8> = Vec::new();
    {
        let mut prompt = LinePrompt::new(Box::new(std::io::Cursor::new("y\n Y \nn\n\nyes\n")), Box::new(&mut output));
        assert!(prompt.confirm("first? ")? == true);
        assert!(prompt.confirm("second? ")? == true, "surrounding whitespace and case are ignored");
        assert!(prompt.confirm("third? ")? == false);
        assert!(prompt.confirm("fourth? ")? == false, "an empty answer is no");
        assert!(prompt.confirm("fifth? ")? == false, "only a single y counts as yes");
        assert!(prompt.confirm("sixth? ")? == false, "end of input is no");
    }
    assert_eq!(String::from_utf8(output)?, "first? second? third? fourth? fifth? sixth? ");
    Ok(())
}

#[test]
fn test_line_prompt_reports_io_errors()
{
    let write_error = LinePrompt::new(Box::new(std::io::Cursor::new("y\n")), Box::new(FailingWriter)).confirm("question? ");
    assert!(write_error.is_err() == true, "a failing write must be reported");

    let flush_error = LinePrompt::new(Box::new(std::io::Cursor::new("y\n")), Box::new(FailingFlush)).confirm("question? ");
    assert!(flush_error.is_err() == true, "a failing flush must be reported");

    let read_error = LinePrompt::new(Box::new(std::io::BufReader::new(FailingReader)), Box::new(Vec::new())).confirm("question? ");
    assert!(read_error.is_err() == true, "a failing read must be reported");
}

#[test]
fn test_global_cache_dir_uses_xdg_or_the_home_directory()
{
    let home = std::path::Path::new("/home/user");
    let with_xdg = global_cache_dir(home, Some("/tmp/xdg-cache".to_string()));
    let without_xdg = global_cache_dir(home, None);

    assert_eq!(with_xdg, std::path::PathBuf::from("/tmp/xdg-cache/slopctl/templates"));
    assert_eq!(without_xdg, std::path::PathBuf::from("/home/user/.cache/slopctl/templates"));
}

#[test]
fn test_copy_dir_all_reports_unusable_sources_and_destinations() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let src = dir.path().join("src");
    fs::create_dir_all(src.join("sub"))?;
    fs::write(src.join("file.txt"), "x")?;
    fs::write(src.join("sub/inner.txt"), "y")?;

    assert!(copy_dir_all(&dir.path().join("missing"), &dir.path().join("out1")).is_err() == true, "a missing source is reported");

    fs::write(dir.path().join("blocker"), "a file")?;
    assert!(copy_dir_all(&src, &dir.path().join("blocker/out")).is_err() == true, "the destination cannot be created");

    let file_where_dir_goes = dir.path().join("out2");
    fs::create_dir_all(&file_where_dir_goes)?;
    fs::write(file_where_dir_goes.join("sub"), "blocks the subdirectory")?;
    assert!(copy_dir_all(&src, &file_where_dir_goes).is_err() == true, "a subdirectory copy failure propagates");

    let dir_where_file_goes = dir.path().join("out3");
    fs::create_dir_all(dir_where_file_goes.join("file.txt"))?;
    assert!(copy_dir_all(&src, &dir_where_file_goes).is_err() == true, "a file copy failure propagates");
    Ok(())
}

#[test]
fn test_rebase_source_and_safe_relative_path_edge_cases() -> anyhow::Result<()>
{
    assert!(rebase_source("skills/a", std::path::Path::new("")).is_err() == true, "an empty base cannot be made absolute");
    assert!(rebase_source("../a", std::path::Path::new("/base")).is_err() == true);
    assert_eq!(safe_relative_path("./a/./b")?, std::path::PathBuf::from("a/b"), "current-directory components are dropped");
    assert!(safe_relative_path(".").is_err_and(|e| e.to_string().contains("must name a file or directory")) == true);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_rebase_source_rejects_non_utf8_paths()
{
    use std::os::unix::ffi::OsStrExt;
    let base = std::path::Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
    assert!(rebase_source("a", base).is_err_and(|e| e.to_string().contains("non-UTF-8")) == true);
}

#[test]
fn test_copy_file_with_mkdir_reports_failures() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = dir.path().join("source.txt");
    fs::write(&source, "x")?;

    fs::write(dir.path().join("blocker"), "a file")?;
    let mkdir_error = copy_file_with_mkdir(&source, &dir.path().join("blocker/sub/target.txt"));
    assert!(mkdir_error.is_err_and(|e| e.to_string().contains("Failed to create directory")) == true);

    let copy_error = copy_file_with_mkdir(&dir.path().join("missing.txt"), &dir.path().join("target.txt"));
    assert!(copy_error.is_err_and(|e| e.to_string().contains("Failed to copy")) == true);

    assert!(copy_file_with_mkdir(&source, std::path::Path::new("")).is_err() == true, "a target without a parent still fails cleanly");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_collect_files_recursive_reports_unreadable_subdirectories() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::TempDir::new()?;
    let locked = dir.path().join("locked");
    fs::create_dir_all(&locked)?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;

    let mut files = Vec::new();
    let result = collect_files_recursive(dir.path(), &mut files);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
    assert!(result.is_err() == true, "a subdirectory that cannot be read is reported");
    Ok(())
}

#[test]
fn test_plural_picks_the_form_by_count()
{
    assert_eq!(plural(1, "entry", "entries"), "entry");
    assert_eq!(plural(0, "", "s"), "s");
    assert_eq!(plural(2, "", "s"), "s");
}

#[test]
fn test_copy_dir_all_copies_a_tree_and_counts_its_files() -> anyhow::Result<()>
{
    let source = tempfile::TempDir::new()?;
    std::fs::create_dir_all(source.path().join("nested/deeper"))?;
    std::fs::write(source.path().join("top.md"), "top")?;
    std::fs::write(source.path().join("nested/deeper/leaf.md"), "leaf")?;
    let dest = tempfile::TempDir::new()?;

    let copied = copy_dir_all(source.path(), &dest.path().join("copy"))?;
    assert_eq!(copied, 2);
    assert_eq!(std::fs::read_to_string(dest.path().join("copy/nested/deeper/leaf.md"))?, "leaf");
    Ok(())
}

#[test]
fn test_normalize_path_folds_dots_without_resolving_links()
{
    let base = std::path::absolute(Path::new("ws")).unwrap();
    assert_eq!(normalize_path(Path::new("ws/./a/../b.md")), base.join("b.md"));
    assert_eq!(normalize_path(Path::new("")), PathBuf::new(), "an empty path cannot be made absolute and stays empty");
}

#[cfg(unix)]
#[test]
fn test_normalize_path_keeps_a_symlink_its_own_target() -> anyhow::Result<()>
{
    // Regression (SPEC-49): canonicalizing keyed CLAUDE.md, a link to AGENTS.md, as AGENTS.md.
    let dir = tempfile::TempDir::new()?;
    fs::write(dir.path().join("AGENTS.md"), "# Project\n")?;
    std::os::unix::fs::symlink("AGENTS.md", dir.path().join("CLAUDE.md"))?;
    assert_eq!(normalize_path(&dir.path().join("CLAUDE.md")), dir.path().join("CLAUDE.md"));
    assert!(is_symlink(&dir.path().join("CLAUDE.md")) == true);
    assert!(is_symlink(&dir.path().join("AGENTS.md")) == false);
    assert!(is_symlink(&dir.path().join("missing.md")) == false);
    Ok(())
}
