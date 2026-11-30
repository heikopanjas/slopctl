use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf}
};

use super::*;
use crate::{
    Result,
    agent_overlay::{EffectiveCatalogs, load_effective_catalogs},
    file_tracker::{AGENT_ALL, LANG_NONE},
    test_support::{setup_toplevel_skill_routing_config, write_synthetic_agent_defaults}
};

/// Loads the effective catalogs for the engine's workspace without global configuration, as a command would
fn catalogs_for(engine: &TemplateEngine) -> Result<EffectiveCatalogs>
{
    crate::template_manager::require_global_templates(&engine.config_dir)?;
    load_effective_catalogs(&engine.config_dir, None, &engine.workspace)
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
    ResolvedFile::new(PathBuf::from(source), PathBuf::from(target), LANG_NONE, AGENT_ALL, "language")
}

// -- file_contains_changelog_marker --

// -- is_changelog_protected --

// -- load_template_config --

#[test]
fn test_load_template_config_valid() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    fs::write(dir.path().join("templates.yml"), "version: 5\nlanguages: {}")?;

    let config = crate::bom::TemplateConfig::load(dir.path())?;
    assert_eq!(config.version, 5);
    Ok(())
}

#[test]
fn test_load_template_config_missing() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let err = crate::bom::TemplateConfig::load(dir.path()).unwrap_err();
    assert!(err.to_string().contains("not found") == true);
    Ok(())
}

// -- is_file_customized --

// -- resolve --

/// Engine whose workspace and home directory are the given paths
fn engine_at(workspace: &str) -> TemplateEngine
{
    TemplateEngine::new(&crate::TemplateManager { workspace: PathBuf::from(workspace), ..crate::test_support::manager(Path::new("/config")) })
}

#[test]
fn test_resolve_workspace()
{
    let engine = engine_at("/projects/myapp");

    let result = engine.resolve("$workspace/AGENTS.md");
    assert_eq!(result, PathBuf::from("/projects/myapp/AGENTS.md"));
}

#[test]
fn test_resolve_no_placeholder()
{
    let engine = engine_at("/projects/myapp");

    let result = engine.resolve("relative/path.md");
    assert_eq!(result, PathBuf::from("relative/path.md"));
}

// -- merge_fragments --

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
    let engine = engine_at("/projects/myapp");

    let result = engine.resolve(crate::agent_defaults::CROSS_CLIENT_SKILL_DIR);
    assert_eq!(result, PathBuf::from("/projects/myapp/.agents/skills"));
}

#[test]
fn test_skill_base_dir_with_agent_uses_agent_specific() -> anyhow::Result<()>
{
    let engine = engine_at("/projects/myapp");

    let catalog = crate::agent_defaults::parse_agent_catalog(
        r#"
version: 2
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
    let result = engine.resolve(dir_template);
    assert_eq!(result, PathBuf::from("/projects/myapp/.bogus/skills"));
    Ok(())
}

#[test]
fn test_skill_base_dir_without_agent_uses_cross_client()
{
    let engine = engine_at("/projects/myapp");

    let result = engine.resolve(crate::agent_defaults::CROSS_CLIENT_SKILL_DIR);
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

    let engine = TemplateEngine::new(&crate::test_support::manager(config_dir.path()));
    let skill_base_dir = workspace_dir.path().join(".agents/skills");
    let catalog = crate::agent_defaults::AgentCatalog::default();
    let mut run = Resolution {
        agent_catalog:    &catalog,
        agent:            None,
        installed_agents: &[],
        requested:        None,
        temp_path:        temp_dir.path(),
        local_cache_only: false,
        files:            Vec::new()
    };

    let source_str = skill_source.to_string_lossy().to_string();
    let skills_input = [("test-skill".to_string(), source_str)];
    engine.install_skills(&mut run, &skills_input, &skill_base_dir, LANG_NONE, AGENT_ALL)?;
    let files_to_copy = run.files;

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

    let engine = TemplateEngine::new(&crate::test_support::manager(config_dir.path()));
    let skill_base_dir = workspace_dir.path().join(".agents/skills");
    let catalog = crate::agent_defaults::AgentCatalog::default();
    let mut run = Resolution {
        agent_catalog:    &catalog,
        agent:            None,
        installed_agents: &[],
        requested:        None,
        temp_path:        temp_dir.path(),
        local_cache_only: false,
        files:            Vec::new()
    };

    let source_str = skill_source.to_string_lossy().to_string();
    let skills_input = [("my-skill".to_string(), source_str)];
    engine.install_skills(&mut run, &skills_input, &skill_base_dir, LANG_NONE, AGENT_ALL)?;
    let files_to_copy = run.files;

    assert_eq!(files_to_copy.len(), 2);
    let targets: Vec<PathBuf> = files_to_copy.iter().map(|e| e.target.clone()).collect();
    assert!(targets.contains(&skill_base_dir.join("my-skill/SKILL.md")) == true);
    assert!(targets.contains(&skill_base_dir.join("my-skill/scripts/setup.sh")) == true);
    Ok(())
}

#[test]
fn test_resolve_all_files_includes_agent_marker_directory() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    let yaml = "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\nlanguages: {}\nintegration: {}\n";
    fs::write(config_dir.path().join("templates.yml"), yaml)?;
    fs::write(config_dir.path().join("AGENTS.md"), "<!-- SLOPCTL-TEMPLATE -->\n# Project\n")?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", true, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let options = UpdateOptions { agent: Some("bogus"), ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
    let resolved = resolved?;

    assert!(resolved.directories.iter().any(|path| path.ends_with(std::path::Path::new(".bogus"))) == true);
    assert!(resolved.directories.iter().any(|path| path.ends_with(std::path::Path::new("bogus.json"))) == false);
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
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let options = UpdateOptions { lang: Some("Rust++"), agent: Some("bogus"), ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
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
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let options = UpdateOptions { lang: Some("Rust++"), agent: Some("fake"), ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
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

#[test]
fn test_toplevel_skills_route_to_cross_client_for_fake_from_defaults() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["fake"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("fake", true, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let options = UpdateOptions { agent: Some("fake"), ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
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
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let options = UpdateOptions { agent: Some("bogus"), ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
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
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    let cross_skill = workspace.path().join(".agents/skills/git-workflow");
    fs::create_dir_all(&cross_skill)?;
    fs::write(cross_skill.join("SKILL.md"), "# Existing Cross Skill")?;
    setup_toplevel_skill_routing_config(config_dir.path(), "git-workflow", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let options = UpdateOptions { agent: Some("bogus"), ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
    let resolved = resolved?;

    let native_target = std::path::Path::new(".bogus/skills/git-workflow/SKILL.md");
    let native_targets: Vec<&ResolvedFile> = resolved.files.iter().filter(|f| f.target.ends_with(native_target)).collect();
    assert_eq!(native_targets.len(), 1);

    let cross_rel = std::path::Path::new(".agents/skills");
    let cross_targets: Vec<&ResolvedFile> = resolved.files.iter().filter(|f| f.target.ancestors().any(|a| a.ends_with(cross_rel))).collect();
    assert!(cross_targets.is_empty() == true, "top-level skills must not target .agents/skills for agents that do not read it");

    Ok(())
}

#[test]
fn test_lang_skills_with_no_agents_route_to_cross_client() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &[])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None), ("fake", true, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let options = UpdateOptions { lang: Some("Rust++"), ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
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
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &[])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None), ("fake", true, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let installed = ["bogus".to_string()];
    let options = UpdateOptions { lang: Some("Rust++"), installed_agents: &installed, ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
    let resolved = resolved?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();

    assert_eq!(skill_targets.len(), 1);
    assert!(skill_targets[0].contains(".bogus/skills") == true);
    assert!(skill_targets[0].contains(".agents/skills") == false);
    Ok(())
}

#[test]
fn test_lang_skills_ignore_agents_that_are_only_detected_by_markers() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    fs::create_dir_all(workspace.path().join(".bogus"))?;
    setup_skill_routing_config(config_dir.path(), "rpp-skill", &[])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let resolved = resolve_with_catalogs(&engine, &UpdateOptions { lang: Some("Rust++"), ..Default::default() })?;

    let skill_targets: Vec<String> =
        resolved.files.iter().filter(|f| f.target.to_string_lossy().contains("SKILL.md")).map(|f| f.target.to_string_lossy().into_owned()).collect();
    assert_eq!(skill_targets.len(), 1);
    assert!(skill_targets[0].contains(".agents/skills") == true, "a marker directory does not make an agent installed (SPEC-19)");
    Ok(())
}

#[test]
fn test_lang_skills_with_mixed_agents_route_to_both_dirs() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &[])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None), ("fake", true, None)])?;

    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let installed = ["bogus".to_string(), "fake".to_string()];
    let options = UpdateOptions { lang: Some("Rust++"), installed_agents: &installed, ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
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
    let workspace = tempfile::TempDir::new()?;
    let config_dir = tempfile::TempDir::new()?;

    setup_skill_routing_config(config_dir.path(), "rpp-skill", &["bogus"])?;
    write_synthetic_agent_defaults(config_dir.path(), &[("bogus", false, None)])?;

    // A prior language install: the caller passes the languages its tracker records.
    let engine = TemplateEngine::new(&crate::test_support::manager_in(config_dir.path(), workspace.path()));
    let installed = ["Rust++".to_string()];
    let options = UpdateOptions { agent: Some("bogus"), installed_languages: &installed, ..Default::default() };
    let resolved = resolve_with_catalogs(&engine, &options);
    let resolved = resolved?;

    let native_rel = std::path::Path::new(".bogus/skills/rpp-skill");
    let hydrated: Vec<&ResolvedFile> = resolved.files.iter().filter(|f| f.target.parent().is_some_and(|p| p.ends_with(native_rel))).collect();

    assert!(hydrated.is_empty() == false, "expected language skill to be hydrated into .bogus/skills/");
    assert!(hydrated[0].target.ends_with(std::path::Path::new(".bogus/skills/rpp-skill/SKILL.md")) == true);
    assert_eq!(hydrated[0].provenance.lang, vec!["Rust++".to_string()]);

    Ok(())
}
