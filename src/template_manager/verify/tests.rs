use std::fs;

use super::*;

#[test]
fn test_verify_no_global_templates_returns_error() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;

    let manager = crate::test_support::manager_in(data_dir.path().to_path_buf(), workspace.path());
    let result = manager.verify_from(
        Some(&crate::CatalogSource::uri("https://github.com/heikopanjas/slopctl-starter/tree/develop/templates")),
        &crate::CatalogSource::uri("https://github.com/heikopanjas/slopctl-starter/tree/develop/templates"),
        false
    );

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
    let config = crate::bom::TemplateConfig::load(data_dir.path())?;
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
    let config = crate::bom::TemplateConfig::load(data_dir.path())?;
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
    let hash = crate::utils::hash_tree(source_dir.path())?;
    SourceManifest { content_hash: Some(hash), ..Default::default() }.write(data_dir.path())?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let mut issues: Vec<String> = Vec::new();

    manager.verify_source_freshness(&CatalogSource::uri(source_dir.path().to_str().unwrap()), false, &mut issues);

    assert!(issues.is_empty() == true, "unexpected freshness issues: {:?}", issues);
    Ok(())
}

#[test]
fn test_verify_source_freshness_local_mismatch() -> anyhow::Result<()>
{
    let data_dir = tempfile::TempDir::new()?;
    let source_dir = tempfile::TempDir::new()?;

    fs::write(data_dir.path().join("templates.yml"), "version: 5\nagents: {}\nlanguages: {}\n")?;
    fs::write(source_dir.path().join("templates.yml"), "version: 5\nagents: {}\nlanguages: {}\n")?;
    SourceManifest { content_hash: Some(crate::utils::hash_tree(source_dir.path())?), ..Default::default() }.write(data_dir.path())?;
    // Regression (SPEC-08): only templates.yml was compared, so a changed skill file went unnoticed.
    fs::create_dir_all(source_dir.path().join("skills/x"))?;
    fs::write(source_dir.path().join("skills/x/SKILL.md"), "# changed\n")?;

    let manager = crate::test_support::manager(data_dir.path().to_path_buf());
    let mut issues: Vec<String> = Vec::new();

    manager.verify_source_freshness(&CatalogSource::uri(source_dir.path().to_str().unwrap()), false, &mut issues);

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
    let config = crate::bom::TemplateConfig::load(data_dir.path())?;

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
    let config = crate::bom::TemplateConfig::load(data_dir.path())?;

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
    let config = crate::bom::TemplateConfig::load(data_dir.path())?;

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
    let config = crate::bom::TemplateConfig::load(data_dir.path())?;

    let issues = collect_duplicate_target_issues(&config, data_dir.path());
    assert!(issues.is_empty() == true, "instructions targets must not be flagged: {:?}", issues);
    Ok(())
}

const CATALOG_TEMPLATES: &str = "version: 5\nagents:\n  bogus:\n    instructions:\n      - source: bogus.md\n        target: $workspace/BOGUS.md\nlanguages: {}\n";
const CATALOG_DEFAULTS: &str = "version: 2\nagents:\n  - name: bogus\n    markers: [.bogus]\n    prompt_dir: $workspace/.bogus/prompts\n    skill_dir: \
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
    let catalogs = crate::agent_overlay::load_effective_catalogs(data_dir.path(), None, workspace.path())?;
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
fn test_freshness_of_an_archive_source_compares_the_hash_of_its_catalog() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let archive = server
        .mock("GET", "/starter.tar.gz")
        .with_body(crate::test_support::tarball(&[("starter/templates/templates.yml", b"version: 5\nlanguages: {}\n")]))
        .expect(2)
        .create();
    let data_dir = tempfile::TempDir::new()?;
    let mut manager = crate::test_support::manager(data_dir.path().to_path_buf());
    manager.github = crate::test_support::mock_github(&server);
    let uri = format!("{}/starter.tar.gz", server.url());
    let source = CatalogSource { path: Some("templates"), ..CatalogSource::uri(&uri) };
    let expected = tempfile::TempDir::new()?;
    fs::write(expected.path().join("templates.yml"), "version: 5\nlanguages: {}\n")?;

    SourceManifest { content_hash: Some(crate::utils::hash_tree(expected.path())?), ..Default::default() }.write(data_dir.path())?;
    let mut issues = Vec::new();
    manager.verify_source_freshness(&source, false, &mut issues);
    assert!(issues.is_empty() == true, "{:?}", issues);

    SourceManifest { content_hash: Some("old".into()), ..Default::default() }.write(data_dir.path())?;
    manager.verify_source_freshness(&source, false, &mut issues);
    assert!(issues.iter().any(|issue| issue.contains("differ from source")) == true);
    archive.assert();

    // An unreachable archive warns, or fails with --strict; so does a source with a 'ref' it cannot take.
    let mut offline = Vec::new();
    let unreachable = CatalogSource::uri("http://127.0.0.1:1/starter.tar.gz");
    manager.verify_source_freshness(&unreachable, false, &mut offline);
    assert!(offline.is_empty() == true);
    manager.verify_source_freshness(&unreachable, true, &mut offline);
    assert!(offline.iter().any(|issue| issue.contains("could not compare with source")) == true);
    let with_ref = CatalogSource { git_ref: Some("main"), ..source };
    manager.verify_source_freshness(&with_ref, true, &mut offline);
    assert!(offline.iter().any(|issue| issue.contains("'ref' only applies to git sources")) == true);
    Ok(())
}

#[test]
fn test_freshness_of_a_github_source_compares_the_newest_commit_of_its_directory() -> anyhow::Result<()>
{
    // Regression (SPEC-08): a GitHub source compared templates.yml only.
    let mut server = mockito::Server::new();
    let commits = server.mock("GET", "/repos/user/repo/commits?sha=main&path=templates&per_page=1").with_body(r#"[{"sha": "abc123"}]"#).expect(2).create();
    let data_dir = tempfile::TempDir::new()?;
    let mut manager = crate::test_support::manager(data_dir.path().to_path_buf());
    manager.github = crate::test_support::mock_github(&server);
    let source = CatalogSource::uri("https://github.com/user/repo/tree/main/templates");

    SourceManifest { commit: Some("abc123".into()), ..Default::default() }.write(data_dir.path())?;
    let mut issues = Vec::new();
    manager.verify_source_freshness(&source, false, &mut issues);
    assert!(issues.is_empty() == true, "{:?}", issues);

    SourceManifest { commit: Some("old".into()), ..Default::default() }.write(data_dir.path())?;
    manager.verify_source_freshness(&source, false, &mut issues);
    assert!(issues.iter().any(|issue| issue.contains("differ from source")) == true);
    commits.assert();

    // An unreachable source warns, or fails with --strict.
    let mut offline = Vec::new();
    manager.github = crate::test_support::offline_github();
    manager.verify_source_freshness(&source, false, &mut offline);
    assert!(offline.is_empty() == true);
    manager.verify_source_freshness(&source, true, &mut offline);
    assert!(offline.iter().any(|issue| issue.contains("could not compare with source")) == true);
    Ok(())
}
