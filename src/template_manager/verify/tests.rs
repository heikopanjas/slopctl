use std::fs;

use super::*;
use crate::test_support::cwd_test_guard;

#[test]
fn test_verify_no_global_templates_returns_error() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let _g = cwd_test_guard();
    std::env::set_current_dir(workspace.path())?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let result = manager.verify("https://github.com/heikopanjas/slopctl-starter/tree/develop/templates");

    assert!(result.is_err() == true);
    Ok(())
}

#[test]
fn test_verify_yaml_structure_valid_config() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    let yaml = "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents: {}\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let mut issues: Vec<String> = Vec::new();

    let config = manager.verify_yaml_structure(&mut issues);

    assert!(config.is_some() == true);
    assert!(issues.is_empty() == true, "unexpected issues: {:?}", issues);
    Ok(())
}

#[test]
fn test_verify_yaml_structure_unsupported_version() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    let yaml = "version: 99\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents: {}\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let mut issues: Vec<String> = Vec::new();

    manager.verify_yaml_structure(&mut issues);

    assert!(issues.iter().any(|i| i.contains("unsupported version")) == true);
    Ok(())
}

#[test]
fn test_verify_yaml_structure_missing_main_source() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    let yaml = "version: 5\nagents: {}\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let mut issues: Vec<String> = Vec::new();

    manager.verify_yaml_structure(&mut issues);

    assert!(issues.iter().any(|i| i.contains("main.source")) == true);
    Ok(())
}

#[test]
fn test_verify_local_integrity_present_files() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    fs::write(data_dir.path().join("AGENTS.md"), "# template")?;

    let yaml = "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents: {}\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let config = crate::template_engine::load_template_config(data_dir.path())?;
    let mut issues: Vec<String> = Vec::new();

    manager.verify_local_integrity(&config, &manager.config_dir.clone(), &mut issues);

    assert!(issues.is_empty() == true, "unexpected issues: {:?}", issues);
    Ok(())
}

#[test]
fn test_verify_local_integrity_missing_file() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    // templates.yml references AGENTS.md but we do NOT create it
    let yaml = "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents: {}\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let config = crate::template_engine::load_template_config(data_dir.path())?;
    let mut issues: Vec<String> = Vec::new();

    manager.verify_local_integrity(&config, &manager.config_dir.clone(), &mut issues);

    assert!(issues.iter().any(|i| i.contains("AGENTS.md") && i.contains("missing")) == true);
    Ok(())
}

#[test]
fn test_verify_source_freshness_local_match() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let source_dir = tempfile::TempDir::new()?;

    let content = "version: 5\nagents: {}\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), content)?;
    fs::write(source_dir.path().join("templates.yml"), content)?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let mut issues: Vec<String> = Vec::new();

    manager.verify_source_freshness(&CatalogSource::uri(source_dir.path().to_str().unwrap()), &mut issues);

    assert!(issues.is_empty() == true, "unexpected freshness issues: {:?}", issues);
    Ok(())
}

#[test]
fn test_verify_source_freshness_local_mismatch() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let source_dir = tempfile::TempDir::new()?;

    fs::write(data_dir.path().join("templates.yml"), "version: 4\nagents: {}\nlanguages: {}\n")?;
    fs::write(source_dir.path().join("templates.yml"), "version: 5\nagents: {}\nlanguages: {}\n")?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let mut issues: Vec<String> = Vec::new();

    manager.verify_source_freshness(&CatalogSource::uri(source_dir.path().to_str().unwrap()), &mut issues);

    assert!(issues.iter().any(|i| i.contains("differ from source")) == true);
    Ok(())
}

#[test]
fn test_collect_duplicate_target_issues_no_dups() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    let yaml =
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus:\n    instructions:\n      - source: instructions.md\n        \
         target: '$workspace/.bogus/instructions.md'\nlanguages: {}\n";
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    let config = crate::template_engine::load_template_config(data_dir.path())?;

    let issues = collect_duplicate_target_issues(&config, data_dir.path());
    assert!(issues.is_empty() == true);
    Ok(())
}

#[test]
fn test_collect_duplicate_target_issues_allows_cross_language_targets() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    let yaml = concat!(
        "version: 5\n", "main:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\n", "agents: {}\n", "languages:\n", "  Rust++:\n", "    files:\n",
        "      - source: rpp-editor-config.ini\n        target: '$workspace/.editorconfig'\n", "  CppScript:\n", "    files:\n",
        "      - source: cppscript-editor-config.ini\n        target: '$workspace/.editorconfig'\n"
    );
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    let config = crate::template_engine::load_template_config(data_dir.path())?;

    let issues = collect_duplicate_target_issues(&config, data_dir.path());

    assert!(issues.is_empty() == true, "cross-language duplicate targets must be allowed: {:?}", issues);
    Ok(())
}

#[test]
fn test_collect_duplicate_target_issues_rejects_same_language_duplicate() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    let yaml = concat!(
        "version: 5\n", "main:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\n", "agents: {}\n", "languages:\n", "  Rust++:\n", "    files:\n",
        "      - source: rpp-editor-config.ini\n        target: '$workspace/.editorconfig'\n",
        "      - source: rpp-editor-config-alt.ini\n        target: '$workspace/.editorconfig'\n"
    );
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    let config = crate::template_engine::load_template_config(data_dir.path())?;

    let issues = collect_duplicate_target_issues(&config, data_dir.path());

    assert!(issues.iter().any(|i| i.contains("language Rust++") && i.contains("Duplicate target")) == true, "expected same-language duplicate issue: {:?}", issues);
    Ok(())
}

#[test]
fn test_collect_duplicate_target_issues_instructions_exempt() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;

    // Multiple entries targeting $instructions are intentional and must NOT
    // be flagged as duplicates.
    let yaml = concat!(
        "version: 5\n", "main:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\n", "agents: {}\n", "languages:\n", "  Rust++:\n", "    files:\n",
        "      - source: rpp.md\n        target: '$instructions'\n", "      - source: rpp-style.md\n        target: '$instructions'\n"
    );
    fs::write(data_dir.path().join("templates.yml"), yaml)?;
    let config = crate::template_engine::load_template_config(data_dir.path())?;

    let issues = collect_duplicate_target_issues(&config, data_dir.path());
    assert!(issues.is_empty() == true, "instructions targets must not be flagged: {:?}", issues);
    Ok(())
}

const CATALOG_TEMPLATES: &str = "version: 5\nagents:\n  bogus:\n    instructions:\n      - source: bogus.md\n        target: $workspace/BOGUS.md\nlanguages: {}\n";
const CATALOG_DEFAULTS: &str = "version: 1\nagents:\n  - name: bogus\n    markers: [.bogus]\n    prompt_dir: $workspace/.bogus/prompts\n    skill_dir: \
                                $workspace/.bogus/skills\n    reads_cross_client_skills: true\n";

/// Writes shipped catalogs plus an optional `fake` workspace overlay and loads the effective catalogs
fn catalogs_with_overlay(templates: &str, overlay: Option<&str>) -> anyhow::Result<(tempfile::TempDir, tempfile::TempDir, EffectiveCatalogs)>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    fs::write(data_dir.path().join("templates.yml"), templates)?;
    fs::write(data_dir.path().join("agent-defaults.yml"), CATALOG_DEFAULTS)?;
    fs::write(data_dir.path().join("bogus.md"), "x")?;
    if let Some(content) = overlay
    {
        let dir = workspace.path().join(".slopctl/agents/fake");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("agent.yml"), content)?;
        fs::write(dir.join("fake.md"), "x")?;
    }
    let catalogs = load_effective_catalogs(data_dir.path(), None, workspace.path())?;
    Ok((data_dir, workspace, catalogs))
}

const FAKE_AGENT: &str = "markers: [.fake]\nprompt_dir: $workspace/.fake/prompts\nskill_dir: $workspace/.fake/skills\nreads_cross_client_skills: \
                          true\ninstructions:\n  - source: fake.md\n    target: $workspace/FAKE.md\n";

#[test]
fn test_verify_catalogs_consistent_no_issues() -> anyhow::Result<()>
{
    let (data_dir, _ws, catalogs) = catalogs_with_overlay(CATALOG_TEMPLATES, Some(FAKE_AGENT))?;
    assert!(agent_catalog_issues(&catalogs, data_dir.path(), &[]).is_empty() == true);
    Ok(())
}

#[test]
fn test_verify_catalogs_templates_only_agent_reports_issue() -> anyhow::Result<()>
{
    let templates = format!("{}  extra: {{}}\n", CATALOG_TEMPLATES.replace("languages: {}\n", ""));
    let (data_dir, _ws, catalogs) = catalogs_with_overlay(&format!("{}languages: {{}}\n", templates), None)?;
    let issues = agent_catalog_issues(&catalogs, data_dir.path(), &[]);
    assert!(issues.iter().any(|i| i.contains("'extra'") && i.contains("missing from agent-defaults.yml")) == true, "{:?}", issues);
    Ok(())
}

#[test]
fn test_verify_catalogs_defaults_only_agent_reports_issue() -> anyhow::Result<()>
{
    let templates = "version: 5\nagents: {}\nlanguages: {}\n";
    let (data_dir, _ws, catalogs) = catalogs_with_overlay(templates, None)?;
    let issues = agent_catalog_issues(&catalogs, data_dir.path(), &[]);
    assert!(issues.iter().any(|i| i.contains("'bogus'") && i.contains("missing from templates.yml")) == true, "{:?}", issues);
    Ok(())
}

#[test]
fn test_verify_overlay_missing_source_reports_issue() -> anyhow::Result<()>
{
    let (data_dir, ws, catalogs) = catalogs_with_overlay(CATALOG_TEMPLATES, Some(FAKE_AGENT))?;
    fs::remove_file(ws.path().join(".slopctl/agents/fake/fake.md"))?;
    let issues = agent_catalog_issues(&catalogs, data_dir.path(), &[]);
    assert!(issues.iter().any(|i| i.contains("fake.md") && i.contains("missing")) == true, "{:?}", issues);
    Ok(())
}

#[test]
fn test_verify_overlay_target_collides_with_shipped_reports_duplicate() -> anyhow::Result<()>
{
    let overlay = FAKE_AGENT.replace("$workspace/FAKE.md", "$workspace/BOGUS.md");
    let (data_dir, _ws, catalogs) = catalogs_with_overlay(CATALOG_TEMPLATES, Some(&overlay))?;
    let issues = agent_catalog_issues(&catalogs, data_dir.path(), &[]);
    assert!(issues.iter().any(|i| i.contains("duplicate target")) == true, "{:?}", issues);
    Ok(())
}

#[test]
fn test_fetch_remote_templates_yml_reads_github_and_plain_urls() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let github_raw = server.mock("GET", "/user/repo/main/templates/templates.yml").with_body("version: 5\n").expect(1).create();
    let plain = server.mock("GET", "/catalog/templates.yml").with_body("version: 4\n").expect(1).create();
    let github = crate::test_support::mock_github(&server);

    assert_eq!(fetch_remote_templates_yml(&github, "https://github.com/user/repo/tree/main/templates")?, "version: 5\n");
    assert_eq!(fetch_remote_templates_yml(&github, &format!("{}/catalog/", server.url()))?, "version: 4\n");
    github_raw.assert();
    plain.assert();
    Ok(())
}
