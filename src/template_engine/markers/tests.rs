use std::{fs, path::PathBuf};

use super::*;
use crate::template_engine::{UpdateOptions, resolve::Fragment};

fn fragment(source: PathBuf, category: &str, key: &str) -> Fragment
{
    Fragment { source, category: category.to_string(), key: key.to_string() }
}

static TEMPLATE_BASE: &str = "\
# AGENTS.md

<!-- {mission} -->

<!-- {principles} -->

<!-- {languages} -->

<!-- {integration} -->
";

fn write_template(dir: &Path, content: &str) -> anyhow::Result<PathBuf>
{
    let path = dir.join("AGENTS.md");
    fs::write(&path, content)?;
    Ok(path)
}

fn write_fragment(dir: &Path, name: &str, content: &str) -> anyhow::Result<PathBuf>
{
    let path = dir.join(name);
    fs::write(&path, content)?;
    Ok(path)
}

#[test]
fn test_file_contains_changelog_marker_present_true()
{
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("UPDATES.md");
    fs::write(&path, format!("# Log\n\n{}\n\n### entry\n", CHANGELOG_MARKER)).unwrap();
    assert!(file_contains_changelog_marker(&path) == true);
}

#[test]
fn test_file_contains_changelog_marker_absent_false()
{
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("plain.md");
    fs::write(&path, "# Log\n\nno marker here\n").unwrap();
    assert!(file_contains_changelog_marker(&path) == false);
}

#[test]
fn test_file_contains_changelog_marker_missing_file_false()
{
    let dir = tempfile::TempDir::new().unwrap();
    assert!(file_contains_changelog_marker(&dir.path().join("missing.md")) == false);
}

#[test]
fn test_file_contains_changelog_marker_inline_mention_false()
{
    // Documentation that explains the marker syntax (e.g. the recent-updates
    // skill) mentions it inline, not as a standalone line; it must not be
    // mistaken for an actual changelog-marker file.
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("SKILL.md");
    fs::write(&path, format!("- `UPDATES.md` contains a title, a short intro, and a `{}` marker line\n", CHANGELOG_MARKER)).unwrap();
    assert!(file_contains_changelog_marker(&path) == false);
}

#[test]
fn test_is_changelog_protected_marker_present_true()
{
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("UPDATES.md");
    fs::write(&path, format!("# Log\n\n{}\n\n### entry\n", CHANGELOG_MARKER)).unwrap();
    assert!(is_changelog_protected(&path) == true);
}

#[test]
fn test_is_changelog_protected_marker_absent_false()
{
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("plain.md");
    fs::write(&path, "# Log\n\nno marker here\n").unwrap();
    assert!(is_changelog_protected(&path) == false);
}

#[test]
fn test_is_changelog_protected_missing_file_false()
{
    let dir = tempfile::TempDir::new().unwrap();
    assert!(is_changelog_protected(&dir.path().join("missing.md")) == false);
}

#[test]
fn test_has_template_marker_finds_the_marker_on_its_own_line()
{
    assert!(has_template_marker(&format!("{}\n# Content", TEMPLATE_MARKER)) == true);
    assert!(has_template_marker(&format!("{}\r\n# Content\r\n", TEMPLATE_MARKER)) == true, "CRLF files are recognized (SPEC-15)");
    assert!(has_template_marker("# Custom content with no marker") == false);
    assert!(has_template_marker(&format!("The marker {} is explained here.\n", TEMPLATE_MARKER)) == false, "a mention in running text is no marker");
}

#[test]
fn test_generate_fresh_main_single_category() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");
    let frag = write_fragment(dir.path(), "rpp.md", "## Rust++ Conventions\n\nUse the configured build tool.")?;

    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![fragment(frag, "languages", "rpp.md")], template_version: 5 };
    let options = UpdateOptions { lang: Some("Rust++"), ..Default::default() };

    let output = TemplateEngine::generate_fresh_main(&ctx, &options)?;
    assert!(
        output.contains("<!-- {languages} -->\n\n<!-- {fragment rpp.md} -->\n## Rust++ Conventions\n\nUse the configured build tool.\n<!-- {/fragment} -->") == true,
        "the fragment is fenced right after its section marker: {output}"
    );
    Ok(())
}

#[test]
fn test_generate_fresh_main_multiple_categories() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");

    let mission_frag = write_fragment(dir.path(), "mission.md", "## Mission\n\nBuild great software.")?;
    let principles_frag = write_fragment(dir.path(), "principles.md", "## Principles\n\nKeep it simple.")?;
    let lang_frag = write_fragment(dir.path(), "lang.md", "## Rust++\n\nUse the configured linter.")?;

    let ctx = TemplateContext {
        source,
        target: target.clone(),
        fragments: vec![
            fragment(mission_frag, "mission", "mission.md"),
            fragment(principles_frag, "principles", "principles.md"),
            fragment(lang_frag, "languages", "lang.md"),
        ],
        template_version: 5
    };
    let options = UpdateOptions { lang: Some("Rust++"), ..Default::default() };

    let output = TemplateEngine::generate_fresh_main(&ctx, &options)?;
    let keys: Vec<String> = crate::parts::parse(&output).parts.into_iter().map(|part| part.key).collect();
    assert_eq!(keys, ["mission.md", "principles.md", "lang.md"], "every fragment is fenced under its key, in template order");
    assert!(output.contains("Build great software") == true);
    assert!(output.contains("Keep it simple") == true);
    assert!(output.contains("Use the configured linter") == true);
    Ok(())
}

#[test]
fn test_generate_fresh_main_no_lang() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");

    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![], template_version: 5 };
    let options = UpdateOptions { ..Default::default() };

    let output = TemplateEngine::generate_fresh_main(&ctx, &options)?;
    assert!(output.contains("<!-- {languages} -->") == true);
    // Languages insertion point should be followed by empty content (just newlines)
    assert!(output.contains("<!-- {languages} -->\n\n") == true);
    Ok(())
}

#[test]
fn test_generate_fresh_main_custom_mission() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");

    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![], template_version: 5 };
    let options = UpdateOptions { mission: Some("We build CLI tools."), ..Default::default() };

    let output = TemplateEngine::generate_fresh_main(&ctx, &options)?;
    assert!(
        output.contains("<!-- {fragment mission} -->\n## Mission Statement\n\nWe build CLI tools.\n<!-- {/fragment} -->") == true,
        "a custom mission is fenced under the key 'mission': {output}"
    );
    Ok(())
}

#[test]
fn test_generate_fresh_main_removes_template_marker() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let content_with_marker = format!("{}\n{}", TEMPLATE_MARKER, TEMPLATE_BASE);
    let source = write_template(dir.path(), &content_with_marker)?;
    let target = dir.path().join("output/AGENTS.md");

    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![], template_version: 5 };
    let options = UpdateOptions { ..Default::default() };

    let output = TemplateEngine::generate_fresh_main(&ctx, &options)?;
    assert!(output.contains(TEMPLATE_MARKER) == false);
    Ok(())
}
