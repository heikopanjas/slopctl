use super::*;

#[test]
fn test_load_agent_catalog_from_dir_valid() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    std::fs::write(
        temp_dir.path().join(AGENT_DEFAULTS_FILE),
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

    let catalog = load_agent_catalog_from_dir(temp_dir.path())?;
    assert_eq!(catalog.agents.len(), 1);
    assert_eq!(catalog.agents[0].name, "bogus");
    Ok(())
}

#[test]
fn test_load_agent_catalog_from_dir_missing_errors() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let err = load_agent_catalog_from_dir(temp_dir.path()).unwrap_err();
    assert!(err.to_string().contains(AGENT_DEFAULTS_FILE) == true);
    Ok(())
}

#[test]
fn test_parse_agent_catalog_rejects_duplicate_names()
{
    let err = parse_agent_catalog(
        r#"
version: 1
agents:
  - name: duplicate
    markers:
      - .one
    prompt_dir: '$workspace/.one/prompts'
    skill_dir: '$workspace/.one/skills'
    reads_cross_client_skills: true
  - name: duplicate
    markers:
      - .two
    prompt_dir: '$workspace/.two/prompts'
    skill_dir: '$workspace/.two/skills'
    reads_cross_client_skills: true
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("duplicate agent defaults entry") == true);
}

#[test]
fn test_parse_agent_catalog_rejects_invalid_placeholder()
{
    let err = parse_agent_catalog(
        r#"
version: 1
agents:
  - name: invalid
    markers:
      - .invalid
    prompt_dir: '$project/.invalid/prompts'
    skill_dir: '$workspace/.invalid/skills'
    reads_cross_client_skills: true
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("prompt_dir must start") == true);
}

#[test]
fn test_parse_agent_catalog_rejects_marker_placeholder()
{
    let err = parse_agent_catalog(
        r#"
version: 1
agents:
  - name: invalid
    markers:
      - '$workspace/.invalid'
    prompt_dir: '$workspace/.invalid/prompts'
    skill_dir: '$workspace/.invalid/skills'
    reads_cross_client_skills: true
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("must not contain placeholders") == true);
}

#[test]
fn test_parse_agent_catalog_rejects_absolute_marker()
{
    #[cfg(windows)]
    let marker_path =
        std::env::var_os("TEMP").or_else(|| std::env::var_os("TMP")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("slopctl-invalid-marker");
    #[cfg(not(windows))]
    let marker_path = PathBuf::from("/tmp/invalid");
    let marker = marker_path.to_string_lossy().replace('\'', "''");
    let err = parse_agent_catalog(&format!(
        r#"
version: 1
agents:
  - name: invalid
    markers:
      - '{marker}'
    prompt_dir: '$workspace/.invalid/prompts'
    skill_dir: '$workspace/.invalid/skills'
    reads_cross_client_skills: true
"#
    ))
    .unwrap_err();
    assert!(err.to_string().contains("must be relative") == true);
}

#[test]
fn test_parse_agent_catalog_rejects_file_marker()
{
    let err = parse_agent_catalog(
        r#"
version: 1
agents:
  - name: invalid
    markers:
      - bogus.json
    prompt_dir: '$workspace/.invalid/prompts'
    skill_dir: '$workspace/.invalid/skills'
    reads_cross_client_skills: true
"#
    )
    .unwrap_err();
    assert!(err.to_string().contains("not a file") == true);
}

#[test]
fn test_get_skill_dir_from_catalog() -> anyhow::Result<()>
{
    let catalog = parse_agent_catalog(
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
    assert_eq!(get_skill_dir_from_catalog(&catalog, "bogus"), Some("$workspace/.bogus/skills"));
    assert_eq!(get_skill_dir_from_catalog(&catalog, "nonexistent"), None);
    Ok(())
}

#[test]
fn test_reads_cross_client_skills_per_agent()
{
    let catalog = parse_agent_catalog(
        r#"
version: 1
agents:
  - name: bogus
    markers:
      - .bogus
    prompt_dir: '$workspace/.bogus/prompts'
    skill_dir: '$workspace/.bogus/skills'
    reads_cross_client_skills: true
  - name: fake
    markers:
      - .fake
    prompt_dir: '$workspace/.fake/prompts'
    skill_dir: '$workspace/.fake/skills'
    reads_cross_client_skills: false
"#
    )
    .expect("synthetic catalog should parse");

    assert!(reads_cross_client_skills_from_catalog(&catalog, "bogus") == true);
    assert!(reads_cross_client_skills_from_catalog(&catalog, "fake") == false);
    assert!(reads_cross_client_skills_from_catalog(&catalog, "unknown-agent") == true);
}

#[test]
fn test_get_workspace_marker_dirs_resolves_marker_directories() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let catalog = parse_agent_catalog(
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
    let dirs = get_workspace_marker_dirs_from_catalog(&catalog, "bogus", temp_dir.path());
    assert_eq!(dirs, vec![temp_dir.path().join(".bogus")]);
    Ok(())
}

#[test]
fn test_cross_client_skill_dir_uses_workspace_placeholder()
{
    assert!(CROSS_CLIENT_SKILL_DIR.starts_with("$workspace"));
    assert!(CROSS_CLIENT_SKILL_DIR.contains(".agents/skills"));
}

#[test]
fn test_resolve_placeholder_path_workspace() -> anyhow::Result<()>
{
    let workspace = std::path::PathBuf::from("/proj");
    let home = std::path::PathBuf::from("/home/user");
    let result = resolve_placeholder_path("$workspace/.bogus/skills", &workspace, &home);
    assert_eq!(result, workspace.join(".bogus/skills"));
    Ok(())
}

#[test]
fn test_resolve_placeholder_path_userprofile() -> anyhow::Result<()>
{
    let workspace = std::path::PathBuf::from("/proj");
    let home = std::path::PathBuf::from("/home/user");
    let result = resolve_placeholder_path("$userprofile/.bogus/skills", &workspace, &home);
    assert_eq!(result, home.join(".bogus/skills"));
    Ok(())
}

#[test]
fn test_resolve_placeholder_path_literal() -> anyhow::Result<()>
{
    let workspace = std::path::PathBuf::from("/proj");
    let home = std::path::PathBuf::from("/home/user");
    let result = resolve_placeholder_path("/absolute/path", &workspace, &home);
    assert_eq!(result, std::path::PathBuf::from("/absolute/path"));
    Ok(())
}

#[test]
fn test_get_all_skill_search_dirs_no_agents() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let workspace = temp_dir.path();
    let home = std::path::PathBuf::from("/home/user");
    let catalog = parse_agent_catalog(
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

    let dirs = get_all_skill_search_dirs_from_catalog(&catalog, workspace, &home);
    // Only cross-client dir when no agents installed
    assert_eq!(dirs.len(), 1);
    assert_eq!(dirs[0], workspace.join(".agents/skills"));
    Ok(())
}

#[test]
fn test_get_all_skill_search_dirs_with_agent() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let workspace = temp_dir.path();
    let home = std::path::PathBuf::from("/home/user");
    let catalog = parse_agent_catalog(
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

    std::fs::create_dir(workspace.join(".bogus"))?;
    let dirs = get_all_skill_search_dirs_from_catalog(&catalog, workspace, &home);
    // agent skill dir + cross-client dir
    assert_eq!(dirs.len(), 2);
    assert!(dirs.contains(&workspace.join(".bogus/skills")) == true);
    assert!(dirs.contains(&workspace.join(".agents/skills")) == true);
    Ok(())
}

#[test]
fn test_get_workspace_skill_search_dirs_includes_workspace_dir() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let workspace = temp_dir.path();
    let home = std::path::PathBuf::from("/home/user");
    let catalog = parse_agent_catalog(
        r#"
version: 1
agents:
  - name: bogus
    markers:
      - .bogus
    prompt_dir: '$workspace/.bogus/prompts'
    skill_dir: '$workspace/.bogus/skills'
    userprofile_skill_dir: '$userprofile/.bogus/skills'
    reads_cross_client_skills: true
  - name: fake
    markers:
      - .fake
    prompt_dir: '$workspace/.fake/prompts'
    skill_dir: '$workspace/.fake/skills'
    reads_cross_client_skills: true
"#
    )?;

    std::fs::create_dir(workspace.join(".bogus"))?;
    std::fs::create_dir(workspace.join(".fake"))?;

    let all_dirs = get_all_skill_search_dirs_from_catalog(&catalog, workspace, &home);
    let ws_dirs = get_workspace_skill_search_dirs_from_catalog(&catalog, workspace, &home);

    assert!(all_dirs.contains(&workspace.join(".bogus/skills")) == true);
    assert!(ws_dirs.contains(&workspace.join(".bogus/skills")) == true);
    assert!(ws_dirs.contains(&home.join(".bogus/skills")) == false);
    // workspace-scoped dirs are still present
    assert!(ws_dirs.contains(&workspace.join(".fake/skills")) == true);
    assert!(ws_dirs.contains(&workspace.join(".agents/skills")) == true);
    Ok(())
}

#[test]
fn test_detect_all_installed_agents_none() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let workspace = temp_dir.path();
    let catalog = parse_agent_catalog(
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

    assert!(detect_all_installed_agents_from_catalog(&catalog, workspace).is_empty() == true);
    Ok(())
}

#[test]
fn test_detect_all_installed_agents_single() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let workspace = temp_dir.path();
    let catalog = parse_agent_catalog(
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

    std::fs::create_dir(workspace.join(".bogus"))?;
    let agents = detect_all_installed_agents_from_catalog(&catalog, workspace);
    assert_eq!(agents, vec!["bogus".to_string()]);
    Ok(())
}

#[test]
fn test_detect_all_installed_agents_multiple() -> anyhow::Result<()>
{
    let temp_dir = tempfile::TempDir::new()?;
    let workspace = temp_dir.path();
    let catalog = parse_agent_catalog(
        r#"
version: 1
agents:
  - name: bogus
    markers:
      - .bogus
    prompt_dir: '$workspace/.bogus/prompts'
    skill_dir: '$workspace/.bogus/skills'
    reads_cross_client_skills: true
  - name: fake
    markers:
      - .fake
    prompt_dir: '$workspace/.fake/prompts'
    skill_dir: '$workspace/.fake/skills'
    reads_cross_client_skills: true
"#
    )?;

    std::fs::create_dir(workspace.join(".bogus"))?;
    std::fs::create_dir(workspace.join(".fake"))?;

    let agents = detect_all_installed_agents_from_catalog(&catalog, workspace);
    assert!(agents.contains(&"bogus".to_string()) == true);
    assert!(agents.contains(&"fake".to_string()) == true);
    assert_eq!(agents.len(), 2);
    Ok(())
}
