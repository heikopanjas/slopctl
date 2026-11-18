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

    let copied = copy_dir_all(src.path(), &dst.path().join("out"))?;

    assert_eq!(copied, 2, "junk files must not be counted");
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
