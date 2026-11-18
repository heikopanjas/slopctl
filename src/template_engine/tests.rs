use std::{fs, path::PathBuf};

use super::*;
use crate::{
    agent_overlay::load_effective_catalogs,
    file_tracker::{AGENT_ALL, LANG_NONE},
    test_support::RecordInstallation
};

/// Loads the effective catalogs for the current workspace without global configuration, as a command would
fn catalogs_for(engine: &TemplateEngine) -> Result<EffectiveCatalogs>
{
    engine.require_templates_present()?;
    load_effective_catalogs(engine.config_dir(), None, &std::env::current_dir()?)
}

/// `TemplateEngine::update` with the catalogs a command would load
fn update_with_catalogs(engine: &TemplateEngine, options: &UpdateOptions) -> Result<()>
{
    engine.update(options, &catalogs_for(engine)?)
}

/// `TemplateEngine::resolve_all_files_with` with the catalogs a command would load
fn resolve_with_catalogs(engine: &TemplateEngine, options: &UpdateOptions) -> Result<ResolvedFiles>
{
    engine.resolve_all_files_with(options, &catalogs_for(engine)?)
}

/// Validates that no two file entries target the same destination path
///
/// Prevents silent overwrites when multiple template sections (language, integration,
/// agents, skills) produce files targeting the same workspace path.
///
/// # Arguments
///
/// * `files` - List of (source, target) file pairs to validate
///
/// # Errors
///
/// Returns an error if two entries share the same target path
fn validate_no_duplicate_targets(files: &[ResolvedFile]) -> Result<()>
{
    let mut seen_targets: HashMap<&Path, &Path> = HashMap::new();
    for entry in files
    {
        if let Some(previous_source) = seen_targets.insert(entry.target.as_path(), entry.source.as_path())
        {
            return Err(anyhow::anyhow!(
                "Duplicate target '{}': '{}' and '{}' both write to the same file",
                entry.target.display(),
                previous_source.display(),
                entry.source.display()
            ));
        }
    }
    Ok(())
}

fn rf(source: &str, target: &str) -> ResolvedFile
{
    ResolvedFile {
        source:   PathBuf::from(source),
        target:   PathBuf::from(target),
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "language".to_string(),
        origin:   None
    }
}

// -- file_contains_changelog_marker --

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

// -- is_changelog_protected --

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

// -- load_template_config --

#[test]
fn test_load_template_config_valid() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    fs::write(dir.path().join("templates.yml"), "version: 5\nlanguages: {}")?;

    let config = load_template_config(dir.path())?;
    assert_eq!(config.version, 5);
    Ok(())
}

#[test]
fn test_load_template_config_missing() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let err = load_template_config(dir.path()).unwrap_err();
    assert!(err.to_string().contains("not found") == true);
    Ok(())
}

// -- is_file_customized --

#[test]
fn test_is_file_customized_with_marker() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("test.md");
    fs::write(&path, format!("{}\n# Content", TEMPLATE_MARKER))?;

    assert!(is_file_customized(&path)? == false);
    Ok(())
}

#[test]
fn test_is_file_customized_without_marker() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("test.md");
    fs::write(&path, "# Custom content with no marker")?;

    assert!(is_file_customized(&path)? == true);
    Ok(())
}

#[test]
fn test_is_file_customized_nonexistent() -> anyhow::Result<()>
{
    assert!(is_file_customized(Path::new("/nonexistent/file.md"))? == false);
    Ok(())
}

// -- resolve_placeholder --

#[test]
fn test_resolve_placeholder_workspace()
{
    let engine = TemplateEngine::new(Path::new("/config"), crate::test_support::offline_github());
    let workspace = PathBuf::from("/projects/myapp");
    let userprofile = PathBuf::from("/home/user");

    let result = engine.resolve_placeholder("$workspace/AGENTS.md", &workspace, &userprofile);
    assert_eq!(result, PathBuf::from("/projects/myapp/AGENTS.md"));
}

#[test]
fn test_resolve_placeholder_userprofile()
{
    let engine = TemplateEngine::new(Path::new("/config"), crate::test_support::offline_github());
    let workspace = PathBuf::from("/projects/myapp");
    let userprofile = PathBuf::from("/home/user");

    let result = engine.resolve_placeholder("$userprofile/.bogus/prompts/init.md", &workspace, &userprofile);
    assert_eq!(result, PathBuf::from("/home/user/.bogus/prompts/init.md"));
}

#[test]
fn test_resolve_placeholder_no_placeholder()
{
    let engine = TemplateEngine::new(Path::new("/config"), crate::test_support::offline_github());
    let workspace = PathBuf::from("/projects/myapp");
    let userprofile = PathBuf::from("/home/user");

    let result = engine.resolve_placeholder("relative/path.md", &workspace, &userprofile);
    assert_eq!(result, PathBuf::from("relative/path.md"));
}

// -- merge_fragments --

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

static TEMPLATE_BASE: &str = "\
# AGENTS.md

<!-- {mission} -->

<!-- {principles} -->

<!-- {languages} -->

<!-- {integration} -->
";

#[test]
fn test_merge_fragments_single_category() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");
    let frag = write_fragment(dir.path(), "rpp.md", "## Rust++ Conventions\n\nUse the configured build tool.")?;

    let engine = TemplateEngine::new(dir.path(), crate::test_support::offline_github());
    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![(frag, "languages".to_string())], template_version: 5 };
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };

    engine.merge_fragments(&ctx, &options)?;

    let output = fs::read_to_string(&target)?;
    assert!(output.contains("## Rust++ Conventions") == true);
    assert!(output.contains("<!-- {languages} -->") == true);
    Ok(())
}

#[test]
fn test_merge_fragments_multiple_categories() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");

    let mission_frag = write_fragment(dir.path(), "mission.md", "## Mission\n\nBuild great software.")?;
    let principles_frag = write_fragment(dir.path(), "principles.md", "## Principles\n\nKeep it simple.")?;
    let lang_frag = write_fragment(dir.path(), "lang.md", "## Rust++\n\nUse the configured linter.")?;

    let engine = TemplateEngine::new(dir.path(), crate::test_support::offline_github());
    let ctx = TemplateContext {
        source,
        target: target.clone(),
        fragments: vec![(mission_frag, "mission".to_string()), (principles_frag, "principles".to_string()), (lang_frag, "languages".to_string())],
        template_version: 5
    };
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };

    engine.merge_fragments(&ctx, &options)?;

    let output = fs::read_to_string(&target)?;
    assert!(output.contains("Build great software") == true);
    assert!(output.contains("Keep it simple") == true);
    assert!(output.contains("Use the configured linter") == true);
    Ok(())
}

#[test]
fn test_merge_fragments_no_lang() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");

    let engine = TemplateEngine::new(dir.path(), crate::test_support::offline_github());
    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![], template_version: 5 };
    let options = UpdateOptions {
        lang:             None,
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };

    engine.merge_fragments(&ctx, &options)?;

    let output = fs::read_to_string(&target)?;
    assert!(output.contains("<!-- {languages} -->") == true);
    // Languages insertion point should be followed by empty content (just newlines)
    assert!(output.contains("<!-- {languages} -->\n\n") == true);
    Ok(())
}

#[test]
fn test_merge_fragments_custom_mission() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let source = write_template(dir.path(), TEMPLATE_BASE)?;
    let target = dir.path().join("output/AGENTS.md");

    let engine = TemplateEngine::new(dir.path(), crate::test_support::offline_github());
    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![], template_version: 5 };
    let options = UpdateOptions {
        lang:             None,
        agent:            None,
        mission:          Some("We build CLI tools."),
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };

    engine.merge_fragments(&ctx, &options)?;

    let output = fs::read_to_string(&target)?;
    assert!(output.contains("## Mission Statement") == true);
    assert!(output.contains("We build CLI tools.") == true);
    Ok(())
}

#[test]
fn test_merge_fragments_removes_template_marker() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let content_with_marker = format!("{}\n{}", TEMPLATE_MARKER, TEMPLATE_BASE);
    let source = write_template(dir.path(), &content_with_marker)?;
    let target = dir.path().join("output/AGENTS.md");

    let engine = TemplateEngine::new(dir.path(), crate::test_support::offline_github());
    let ctx = TemplateContext { source, target: target.clone(), fragments: vec![], template_version: 5 };
    let options = UpdateOptions {
        lang:             None,
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };

    engine.merge_fragments(&ctx, &options)?;

    let output = fs::read_to_string(&target)?;
    assert!(output.contains(TEMPLATE_MARKER) == false);
    Ok(())
}

// -- validate_no_duplicate_targets --

#[test]
fn test_validate_no_duplicates_empty()
{
    assert!(validate_no_duplicate_targets(&[]).is_ok() == true);
}

#[test]
fn test_validate_no_duplicates_unique_targets()
{
    let files = vec![rf("a.txt", "/workspace/.gitignore"), rf("b.txt", "/workspace/.editorconfig")];
    assert!(validate_no_duplicate_targets(&files).is_ok() == true);
}

#[test]
fn test_validate_duplicate_targets_rejected()
{
    let files = vec![rf("lang-gitignore.txt", "/workspace/.gitignore"), rf("shared-gitignore.txt", "/workspace/.gitignore")];
    let err = validate_no_duplicate_targets(&files).unwrap_err();
    assert!(err.to_string().contains("Duplicate target") == true);
    assert!(err.to_string().contains(".gitignore") == true);
    assert!(err.to_string().contains("lang-gitignore.txt") == true);
    assert!(err.to_string().contains("shared-gitignore.txt") == true);
}

#[test]
fn test_validate_same_source_different_targets()
{
    let files = vec![rf("template.ini", "/workspace/.editorconfig"), rf("template.ini", "/workspace/.other-config")];
    assert!(validate_no_duplicate_targets(&files).is_ok() == true);
}

// -- cross-client skill directory --

#[test]
fn test_resolve_cross_client_skill_dir()
{
    let engine = TemplateEngine::new(Path::new("/config"), crate::test_support::offline_github());
    let workspace = PathBuf::from("/projects/myapp");
    let userprofile = PathBuf::from("/home/user");

    let result = engine.resolve_placeholder(crate::agent_defaults::CROSS_CLIENT_SKILL_DIR, &workspace, &userprofile);
    assert_eq!(result, PathBuf::from("/projects/myapp/.agents/skills"));
}

#[test]
fn test_skill_base_dir_with_agent_uses_agent_specific() -> anyhow::Result<()>
{
    let engine = TemplateEngine::new(Path::new("/config"), crate::test_support::offline_github());
    let workspace = PathBuf::from("/projects/myapp");
    let userprofile = PathBuf::from("/home/user");

    let catalog = crate::agent_defaults::parse_agent_catalog(
        r#"
version: 1
agents:
  - name: bogus
    markers:
      - .bogus
    prompt_dir: '$workspace/.bogus/prompts'
    skill_dir: '$workspace/.bogus/skills'
    reads_cross_client_skills: true
"#
    )?;
    let dir_template = crate::agent_defaults::get_skill_dir_from_catalog(&catalog, "bogus").expect("bogus should have skill dir");
    let result = engine.resolve_placeholder(dir_template, &workspace, &userprofile);
    assert_eq!(result, PathBuf::from("/projects/myapp/.bogus/skills"));
    Ok(())
}

#[test]
fn test_skill_base_dir_without_agent_uses_cross_client()
{
    let engine = TemplateEngine::new(Path::new("/config"), crate::test_support::offline_github());
    let workspace = PathBuf::from("/projects/myapp");
    let userprofile = PathBuf::from("/home/user");

    let result = engine.resolve_placeholder(crate::agent_defaults::CROSS_CLIENT_SKILL_DIR, &workspace, &userprofile);
    assert!(result.to_string_lossy().contains(".agents/skills") == true);
}

// -- install_skills (unit) --

#[test]
fn test_install_skills_local_to_cross_client_dir() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace_dir = tempfile::TempDir::new()?;
    let temp_dir = tempfile::TempDir::new()?;

    let skill_source = workspace_dir.path().join("test-skill");
    fs::create_dir_all(&skill_source)?;
    fs::write(skill_source.join("SKILL.md"), "---\nname: test-skill\ndescription: A test skill.\n---\n\n# Test Skill\n")?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let skill_base_dir = workspace_dir.path().join(".agents/skills");
    let mut files_to_copy: Vec<ResolvedFile> = Vec::new();

    let source_str = skill_source.to_string_lossy().to_string();
    let skills_input = [("test-skill".to_string(), source_str)];
    engine.install_skills(
        skills_input.iter().map(|(n, s)| (n.as_str(), s.as_str())),
        &skill_base_dir,
        temp_dir.path(),
        LANG_NONE,
        AGENT_ALL,
        false,
        &mut files_to_copy
    )?;

    assert_eq!(files_to_copy.len(), 1);
    assert_eq!(files_to_copy[0].target, skill_base_dir.join("test-skill/SKILL.md"));
    Ok(())
}

#[test]
fn test_install_skills_local_with_subdirectories() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    let workspace_dir = tempfile::TempDir::new()?;
    let temp_dir = tempfile::TempDir::new()?;

    let skill_source = workspace_dir.path().join("my-skill");
    fs::create_dir_all(skill_source.join("scripts"))?;
    fs::write(skill_source.join("SKILL.md"), "---\nname: my-skill\ndescription: Test.\n---\n")?;
    fs::write(skill_source.join("scripts/setup.sh"), "#!/bin/bash\necho hello")?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let skill_base_dir = workspace_dir.path().join(".agents/skills");
    let mut files_to_copy: Vec<ResolvedFile> = Vec::new();

    let source_str = skill_source.to_string_lossy().to_string();
    let skills_input = [("my-skill".to_string(), source_str)];
    engine.install_skills(
        skills_input.iter().map(|(n, s)| (n.as_str(), s.as_str())),
        &skill_base_dir,
        temp_dir.path(),
        LANG_NONE,
        AGENT_ALL,
        false,
        &mut files_to_copy
    )?;

    assert_eq!(files_to_copy.len(), 2);
    let targets: Vec<PathBuf> = files_to_copy.iter().map(|e| e.target.clone()).collect();
    assert!(targets.contains(&skill_base_dir.join("my-skill/SKILL.md")) == true);
    assert!(targets.contains(&skill_base_dir.join("my-skill/scripts/setup.sh")) == true);
    Ok(())
}

/// Write a minimal templates.yml with synthetic agents and languages
fn write_minimal_templates_yml(dir: &std::path::Path) -> anyhow::Result<()>
{
    let yml = r#"version: 5
main:
  source: AGENTS.md
  target: '$workspace/AGENTS.md'
agents:
  bogus:
    instructions:
      - source: bogus/instructions.md
        target: '$workspace/.bogus/instructions.md'
  fake:
    instructions:
      - source: fake/instructions.md
        target: '$workspace/.fake/instructions.md'
languages:
  Rust++:
    files:
      - source: rpp-format.toml
        target: '$workspace/.rpp.toml'
  CppScript:
    files:
      - source: cppscript-format.json
        target: '$workspace/.cppscript-format'
"#;
    fs::write(dir.join("templates.yml"), yml)?;
    fs::write(dir.join("AGENTS.md"), TEMPLATE_BASE)?;
    write_synthetic_agent_defaults(dir, &[("bogus", false, None), ("fake", true, None)])?;
    Ok(())
}

#[test]
fn test_update_rejects_unknown_agent() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    write_minimal_templates_yml(config_dir.path())?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("nonexistent"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };

    let result = update_with_catalogs(&engine, &options);
    assert!(result.is_err() == true);
    let err = result.unwrap_err().to_string();
    assert!(err.contains("not found in templates.yml") == true);
    assert!(err.contains("nonexistent") == true);
    assert!(err.contains("bogus") == true);
    assert!(err.contains("fake") == true);
    Ok(())
}

#[test]
fn test_update_rejects_unknown_language() -> anyhow::Result<()>
{
    let config_dir = tempfile::TempDir::new()?;
    write_minimal_templates_yml(config_dir.path())?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             Some("nonexistent"),
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };

    let result = update_with_catalogs(&engine, &options);
    assert!(result.is_err() == true);
    let err = result.unwrap_err().to_string();
    assert!(err.contains("not found in templates.yml") == true);
    assert!(err.contains("nonexistent") == true);
    assert!(err.contains("Rust++") == true);
    assert!(err.contains("CppScript") == true);
    Ok(())
}

#[test]
fn test_update_accepts_known_agent() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;
    write_minimal_templates_yml(config_dir.path())?;

    fs::create_dir_all(config_dir.path().join("bogus"))?;
    fs::write(config_dir.path().join("bogus/instructions.md"), "test")?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("bogus"),
        mission:          None,
        force:            false,
        dry_run:          true,
        partial:          None,
        local_cache_only: false
    };

    let result = update_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    assert!(result.is_ok() == true, "{:?}", result.err());
    Ok(())
}

#[test]
fn test_resolve_all_files_includes_agent_marker_directory() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    let yaml = "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\nlanguages: {}\nintegration: {}\n";
    fs::write(config_dir.path().join("templates.yml"), yaml)?;
    fs::write(config_dir.path().join("AGENTS.md"), "<!-- SLOPCTL-TEMPLATE -->\n# Project\n")?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", true, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("bogus"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    assert!(resolved.directories.iter().any(|path| path.ends_with(std::path::Path::new(".bogus"))) == true);
    assert!(resolved.directories.iter().any(|path| path.ends_with(std::path::Path::new("bogus.json"))) == false);
    Ok(())
}

#[test]
fn test_update_accepts_known_language() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;
    write_minimal_templates_yml(config_dir.path())?;

    fs::write(config_dir.path().join("rpp-format.toml"), "max_width = 100")?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          true,
        partial:          None,
        local_cache_only: false
    };

    let result = update_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    assert!(result.is_ok() == true);
    Ok(())
}

/// Build a minimal config_dir with a templates.yml and AGENTS.md for skill routing tests.
/// The agents list must include every agent name used in `--agent` for the test.
fn setup_skill_routing_config(config_dir: &std::path::Path, skill_source_name: &str, agents: &[&str]) -> anyhow::Result<()>
{
    use std::fs;
    let agents_yaml = agents.iter().map(|a| format!("  {}: {{}}", a)).collect::<Vec<_>>().join("\n");
    let yaml = format!(
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n{}\nlanguages:\n  Rust++:\n    skills:\n      - source: \
         'skills/{}'\nintegration: {{}}\n",
        agents_yaml, skill_source_name
    );
    fs::write(config_dir.join("templates.yml"), yaml)?;
    fs::write(config_dir.join("AGENTS.md"), "<!-- SLOPCTL-TEMPLATE -->\n# Project\n")?;
    let skill_dir = config_dir.join("skills").join(skill_source_name);
    fs::create_dir_all(&skill_dir)?;
    fs::write(skill_dir.join("SKILL.md"), "# Skill")?;
    Ok(())
}

#[test]
fn test_lang_skills_route_to_native_dir_for_bogus() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            Some("bogus"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert!(skill_targets.is_empty() == false, "expected at least one skill file");
    for t in &skill_targets
    {
        assert!(t.contains(".bogus/skills"), "skill target should be in .bogus/skills/, got: {}", t);
        assert!(t.contains(".agents/skills") == false, "skill must not go to .agents/skills/ for bogus, got: {}", t);
    }

    Ok(())
}

#[test]
fn test_lang_skills_route_to_cross_client_for_fake() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            Some("fake"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert!(skill_targets.is_empty() == false, "expected at least one skill file");
    for t in &skill_targets
    {
        assert!(t.contains(".agents/skills"), "skill target should be in .agents/skills/ for fake, got: {}", t);
    }

    Ok(())
}

/// Build a minimal config_dir whose top-level `skills:` section contains one skill.
/// The agents list must include every agent name used in `--agent` for the test.
fn setup_toplevel_skill_routing_config(config_dir: &std::path::Path, skill_source_name: &str, agents: &[&str]) -> anyhow::Result<()>
{
    use std::fs;
    let agents_yaml = agents.iter().map(|a| format!("  {}: {{}}", a)).collect::<Vec<_>>().join("\n");
    let yaml = format!(
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n{}\nlanguages: {{}}\nskills:\n  - source: 'skills/{}'\nintegration: \
         {{}}\n",
        agents_yaml, skill_source_name
    );
    fs::write(config_dir.join("templates.yml"), yaml)?;
    fs::write(config_dir.join("AGENTS.md"), "<!-- SLOPCTL-TEMPLATE -->\n# Project\n")?;
    let skill_dir = config_dir.join("skills").join(skill_source_name);
    fs::create_dir_all(&skill_dir)?;
    fs::write(skill_dir.join("SKILL.md"), "# Skill")?;
    Ok(())
}

fn write_synthetic_agent_defaults(config_dir: &std::path::Path, agents: &[(&str, bool, Option<&str>)]) -> anyhow::Result<()>
{
    let entries = agents
        .iter()
        .map(|(name, reads_cross_client_skills, skill_dir_override)| {
            let skill = skill_dir_override.map(|d| format!("'{d}'")).unwrap_or_else(|| format!("'$workspace/.{name}/skills'"));
            format!(
                "  - name: {name}\n    markers:\n      - .{name}\n    prompt_dir: '$workspace/.{name}/prompts'\n    skill_dir: {skill}\n    \
                 reads_cross_client_skills: {reads_cross_client_skills}\n"
            )
        })
        .collect::<Vec<_>>()
        .join("");
    fs::write(config_dir.join(agent_defaults::AGENT_DEFAULTS_FILE), format!("version: 1\nagents:\n{entries}"))?;
    Ok(())
}

#[test]
fn test_toplevel_skills_route_to_cross_client_for_fake_from_defaults() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("fake"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert!(skill_targets.is_empty() == false, "expected at least one skill file");
    for target in &skill_targets
    {
        assert!(target.contains(".agents/skills"), "skill target should be in .agents/skills/ for cross-client fake, got: {}", target);
        assert!(target.contains(".fake/skills") == false, "cross-client fake must not route top-level skills to native dir, got: {}", target);
    }

    Ok(())
}

#[test]
fn test_toplevel_skills_route_to_native_dir_for_bogus_from_defaults() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("bogus"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert!(skill_targets.is_empty() == false, "expected at least one skill file");
    for target in &skill_targets
    {
        assert!(target.contains(".bogus/skills"), "skill target should use bogus native skill dir, got: {}", target);
        assert!(target.contains(".agents/skills") == false, "native-only bogus must not route top-level skills to .agents/skills/, got: {}", target);
    }

    Ok(())
}

#[test]
fn test_toplevel_skills_for_native_agent_ignore_existing_cross_client_dir() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    let cross_skill = workspace.path().join(".agents/skills/git-workflow");
    fs::create_dir_all(&cross_skill)?;
    fs::write(cross_skill.join("SKILL.md"), "# Existing Cross Skill")?;
    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("bogus"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let native_target = std::path::Path::new(".bogus/skills/git-workflow/SKILL.md");
    let native_targets: Vec<&ResolvedFile> = resolved.files.iter().filter(|f| f.target.ends_with(native_target)).collect();
    assert_eq!(native_targets.len(), 1);

    let cross_rel = std::path::Path::new(".agents/skills");
    let cross_targets: Vec<&ResolvedFile> = resolved.files.iter().filter(|f| f.target.ancestors().any(|a| a.ends_with(cross_rel))).collect();
    assert!(cross_targets.is_empty() == true, "top-level skills must not target .agents/skills for agents that do not read it");

    Ok(())
}

fn preflight_toplevel_cross_client_skill(
    existing_content: &str, tracked_sha: Option<String>, source_content: &str
) -> anyhow::Result<(PreflightPlan, Vec<ResolvedFile>)>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;
    fs::write(config_dir.path().join("skills/git-workflow/SKILL.md"), source_content)?;

    let target = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    fs::create_dir_all(target.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&target, existing_content)?;

    let mut tracker = FileTracker::new(workspace.path())?;
    if let Some(sha) = tracked_sha
    {
        tracker.record_installation(&target, sha, 5, LANG_NONE.into(), AGENT_ALL.into(), "skill".into());
    }

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("fake"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options)?;
    let plan = engine.preflight_installation(&resolved.context, false, &options, &resolved.files, &resolved.directories, &tracker);
    let _ = std::env::set_current_dir(&original_cwd);
    Ok((plan?, resolved.files))
}

#[test]
fn test_preflight_cross_client_skill_same_tracked_file_refreshes_tracker() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let content = "# Skill";
    let existing = tempfile::NamedTempFile::new()?;
    fs::write(existing.path(), content)?;
    let sha = FileTracker::calculate_sha256(existing.path())?;

    let (plan, files) = preflight_toplevel_cross_client_skill(content, Some(sha), content)?;
    let shared_actions: Vec<&PlannedFileAction> =
        plan.files.iter().filter(|planned| files[planned.index].target.ends_with(std::path::Path::new(".agents/skills/git-workflow/SKILL.md"))).collect();

    assert_eq!(shared_actions.len(), 1);
    assert_eq!(shared_actions[0].kind, PlannedFileActionKind::RefreshTracker);
    Ok(())
}

#[test]
fn test_execute_refresh_tracker_skips_copy() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let target = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    fs::create_dir_all(target.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&target, "# Skill")?;

    let source = config_dir.path().join("SKILL.md");
    fs::write(&source, "# Skill")?;
    let source_sha = FileTracker::calculate_sha256(&source)?;

    let files = vec![ResolvedFile { source, target: target.clone(), lang: Vec::new(), agent: Vec::new(), category: "skill".to_string(), origin: None }];
    let plan = PreflightPlan {
        files: vec![PlannedFileAction {
            index:      0,
            source_sha: source_sha.clone(),
            category:   "skill".to_string(),
            kind:       PlannedFileActionKind::RefreshTracker
        }]
    };
    let mut tracker = FileTracker::new(workspace.path())?;
    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());

    engine.copy_files_with_tracking(&files, &plan, &mut tracker, 5)?;

    assert_eq!(fs::read_to_string(&target)?, "# Skill");
    let metadata = tracker.get_metadata(&target).ok_or_else(|| anyhow::anyhow!("expected tracker metadata"))?;
    assert_eq!(metadata.original_sha, source_sha);
    assert_eq!(metadata.template_version, 5);
    Ok(())
}

#[test]
fn test_preflight_cross_client_skill_different_tracked_file_errors() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let existing = tempfile::NamedTempFile::new()?;
    fs::write(existing.path(), "# Existing")?;
    let sha = FileTracker::calculate_sha256(existing.path())?;

    let result = preflight_toplevel_cross_client_skill("# Existing", Some(sha), "# Skill");

    assert!(result.is_err() == true);
    let Err(err) = result
    else
    {
        panic!("expected preflight error");
    };
    assert!(err.to_string().contains("Installation preflight failed") == true);
    Ok(())
}

#[test]
fn test_preflight_cross_client_skill_modified_tracked_file_errors() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original = tempfile::NamedTempFile::new()?;
    fs::write(original.path(), "# Original")?;
    let sha = FileTracker::calculate_sha256(original.path())?;

    let result = preflight_toplevel_cross_client_skill("# Modified", Some(sha), "# Skill");

    assert!(result.is_err() == true);
    let Err(err) = result
    else
    {
        panic!("expected preflight error");
    };
    assert!(err.to_string().contains("local modifications") == true);
    Ok(())
}

#[test]
fn test_preflight_cross_client_skill_untracked_file_errors() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let result = preflight_toplevel_cross_client_skill("# Existing", None, "# Skill");

    assert!(result.is_err() == true);
    let Err(err) = result
    else
    {
        panic!("expected preflight error");
    };
    assert!(err.to_string().contains("was not installed by slopctl") == true);
    Ok(())
}

#[test]
fn test_preflight_untracked_file_identical_to_template_is_recorded() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let (plan, files) = preflight_toplevel_cross_client_skill("# Skill", None, "# Skill")?;

    let skill_action = plan
        .files
        .iter()
        .find(|action| files[action.index].target.ends_with(".agents/skills/git-workflow/SKILL.md"))
        .ok_or_else(|| anyhow::anyhow!("skill must be planned"))?;
    assert_eq!(skill_action.kind, PlannedFileActionKind::RefreshTracker, "an untracked copy of the template is recorded, not copied or rejected");
    Ok(())
}

#[test]
fn test_update_preflight_conflict_writes_nothing() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;
    let target = workspace.path().join(".agents/skills/git-workflow/SKILL.md");
    fs::create_dir_all(target.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&target, "# Untracked")?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("fake"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let result = update_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);

    assert!(result.is_err() == true);
    assert!(workspace.path().join("AGENTS.md").exists() == false);
    assert!(workspace.path().join(".fake").exists() == false);
    Ok(())
}

#[test]
fn test_lang_skills_with_no_agents_route_to_cross_client() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &[])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None), ("fake", true, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert_eq!(skill_targets.len(), 1);
    assert!(skill_targets[0].contains(".agents/skills") == true);
    Ok(())
}

#[test]
fn test_lang_skills_with_installed_native_agent_route_to_native_dir() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    fs::create_dir_all(workspace.path().join(".bogus"))?;
    setup_skill_routing_config(config_dir.path(), "rpp-skill", &[])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None), ("fake", true, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert_eq!(skill_targets.len(), 1);
    assert!(skill_targets[0].contains(".bogus/skills") == true);
    assert!(skill_targets[0].contains(".agents/skills") == false);
    Ok(())
}

#[test]
fn test_lang_skills_with_mixed_agents_route_to_both_dirs() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    fs::create_dir_all(workspace.path().join(".bogus"))?;
    fs::create_dir_all(workspace.path().join(".fake"))?;
    setup_skill_routing_config(config_dir.path(), "rpp-skill", &[])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None), ("fake", true, None)])?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             Some("Rust++"),
        agent:            None,
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert_eq!(skill_targets.len(), 2);
    assert!(skill_targets.iter().any(|t| t.contains(".agents/skills") == true) == true);
    assert!(skill_targets.iter().any(|t| t.contains(".bogus/skills") == true) == true);
    Ok(())
}

#[test]
fn test_hydrate_language_skills_when_adding_native_agent() -> anyhow::Result<()>
{
    let _cwd = crate::test_support::CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;
    let original_cwd = std::env::current_dir()?;
    std::env::set_current_dir(workspace.path())?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    // Simulate prior language install: tracker records rust++ lang skill in cross-client dir
    let cross_skill = workspace.path().join(".agents/skills/rpp-skill/SKILL.md");
    fs::create_dir_all(cross_skill.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&cross_skill, "# Skill")?;
    let mut tracker = FileTracker::new(workspace.path())?;
    tracker.record_installation(&cross_skill, "sha1".into(), 5, "Rust++".into(), AGENT_ALL.into(), "skill".into());
    tracker.save()?;

    let engine = TemplateEngine::new(config_dir.path(), crate::test_support::offline_github());
    let options = UpdateOptions {
        lang:             None,
        agent:            Some("bogus"),
        mission:          None,
        force:            false,
        dry_run:          false,
        partial:          None,
        local_cache_only: false
    };
    let resolved = resolve_with_catalogs(&engine, &options);
    let _ = std::env::set_current_dir(&original_cwd);
    let resolved = resolved?;

    let native_rel = std::path::Path::new(".bogus/skills/rpp-skill");
    let hydrated: Vec<&ResolvedFile> = resolved.files.iter().filter(|f| f.target.parent().is_some_and(|p| p.ends_with(native_rel))).collect();

    assert!(hydrated.is_empty() == false, "expected language skill to be hydrated into .bogus/skills/");
    assert!(hydrated[0].target.ends_with(std::path::Path::new(".bogus/skills/rpp-skill/SKILL.md")) == true);
    assert_eq!(hydrated[0].lang, vec!["Rust++".to_string()]);

    Ok(())
}
