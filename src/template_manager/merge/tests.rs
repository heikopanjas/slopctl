use std::collections::HashMap;

use super::*;
use crate::template_engine::normalize_path;

fn rc(content: &str) -> ResolvedContent
{
    ResolvedContent { content: content.to_string(), lang: Vec::new(), agent: Vec::new(), category: "language".to_string(), origin: None }
}

/// Synthetic model catalog covering the real `Provider` enum's supported
/// providers, for tests exercising `Provider::detect_from_env` /
/// `resolve_provider_and_model` against real provider names.
fn test_model_catalog() -> ModelCatalog
{
    model_defaults::parse_model_catalog(
        r#"
version: 1
providers:
  - name: openai
    api_key_env: OPENAI_API_KEY
    endpoint: https://api.openai.com/v1/chat/completions
    models_endpoint: https://api.openai.com/v1/models
    default_model: test-openai-model
  - name: anthropic
    api_key_env: ANTHROPIC_API_KEY
    endpoint: https://api.anthropic.com/v1/messages
    models_endpoint: https://api.anthropic.com/v1/models
    default_model: test-anthropic-model
  - name: mistral
    api_key_env: MISTRAL_API_KEY
    endpoint: https://api.mistral.ai/v1/chat/completions
    models_endpoint: https://api.mistral.ai/v1/models
    default_model: test-mistral-model
"#
    )
    .expect("synthetic model catalog should parse")
}

#[test]
fn test_sidecar_path()
{
    assert_eq!(sidecar_path(Path::new("/project/AGENTS.md")), PathBuf::from("/project/AGENTS.md.merged"));
    assert_eq!(sidecar_path(Path::new("relative.txt")), PathBuf::from("relative.txt.merged"));
}

#[test]
fn test_build_merge_messages()
{
    let messages = build_merge_messages("user content", "template content", &[]);
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, "system");
    assert!(messages[0].content.contains("file merge assistant") == true);
    assert_eq!(messages[1].role, "user");
    assert!(messages[1].content.contains("user content") == true);
    assert!(messages[1].content.contains("template content") == true);
    assert!(messages[1].content.contains("<available_skills>") == false);
}

#[test]
fn test_resolve_provider_no_env_no_config_returns_error()
{
    let _cwd = crate::test_support::cwd_test_guard();
    let _env = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let temp = tempfile::tempdir().unwrap();
    std::env::set_current_dir(&temp).unwrap();

    let saved_a = std::env::var("ANTHROPIC_API_KEY").ok();
    let saved_o = std::env::var("OPENAI_API_KEY").ok();
    let saved_m = std::env::var("MISTRAL_API_KEY").ok();
    let saved_xdg = std::env::var("XDG_CONFIG_HOME").ok();
    unsafe { std::env::remove_var("ANTHROPIC_API_KEY") };
    unsafe { std::env::remove_var("OPENAI_API_KEY") };
    unsafe { std::env::remove_var("MISTRAL_API_KEY") };
    // Isolate the global config so a developer's ~/.config/slopctl/config.yml
    // (which may set merge.provider) cannot leak into this test.
    let config_temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("XDG_CONFIG_HOME", config_temp.path()) };

    let result = TemplateManager::resolve_provider_and_model(&test_model_catalog());
    assert!(result.is_err() == true);
    assert!(result.unwrap_err().to_string().contains("No LLM provider") == true);

    if let Some(k) = saved_a
    {
        unsafe { std::env::set_var("ANTHROPIC_API_KEY", k) };
    }
    if let Some(k) = saved_o
    {
        unsafe { std::env::set_var("OPENAI_API_KEY", k) };
    }
    if let Some(k) = saved_m
    {
        unsafe { std::env::set_var("MISTRAL_API_KEY", k) };
    }
    if let Some(v) = saved_xdg
    {
        unsafe { std::env::set_var("XDG_CONFIG_HOME", v) };
    }
    else
    {
        unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
    }
}

#[test]
fn test_resolve_provider_detects_openai_from_env()
{
    let _cwd = crate::test_support::cwd_test_guard();
    let _env = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let temp = tempfile::tempdir().unwrap();
    std::env::set_current_dir(&temp).unwrap();

    let saved_a = std::env::var("ANTHROPIC_API_KEY").ok();
    let saved_o = std::env::var("OPENAI_API_KEY").ok();
    let saved_m = std::env::var("MISTRAL_API_KEY").ok();
    let saved_xdg = std::env::var("XDG_CONFIG_HOME").ok();
    unsafe { std::env::remove_var("ANTHROPIC_API_KEY") };
    unsafe { std::env::set_var("OPENAI_API_KEY", "test-key") };
    unsafe { std::env::remove_var("MISTRAL_API_KEY") };
    // Isolate global config so merge.provider/merge.model cannot leak in.
    let config_temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("XDG_CONFIG_HOME", config_temp.path()) };

    let result = TemplateManager::resolve_provider_and_model(&test_model_catalog());
    assert!(result.is_ok() == true);
    let (provider, _model) = result.unwrap();
    assert_eq!(provider, "openai");

    unsafe { std::env::remove_var("OPENAI_API_KEY") };
    if let Some(k) = saved_a
    {
        unsafe { std::env::set_var("ANTHROPIC_API_KEY", k) };
    }
    if let Some(k) = saved_o
    {
        unsafe { std::env::set_var("OPENAI_API_KEY", k) };
    }
    if let Some(k) = saved_m
    {
        unsafe { std::env::set_var("MISTRAL_API_KEY", k) };
    }
    if let Some(v) = saved_xdg
    {
        unsafe { std::env::set_var("XDG_CONFIG_HOME", v) };
    }
    else
    {
        unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
    }
}

#[test]
fn test_format_number_no_commas()
{
    assert_eq!(format_number(0), "0");
    assert_eq!(format_number(1), "1");
    assert_eq!(format_number(999), "999");
}

#[test]
fn test_format_number_with_commas()
{
    assert_eq!(format_number(1_000), "1,000");
    assert_eq!(format_number(12_345), "12,345");
    assert_eq!(format_number(1_000_000), "1,000,000");
}

#[test]
fn test_accumulate_usage_adds_tokens()
{
    let mut total_input: u64 = 100;
    let mut total_output: u64 = 50;
    let mut truncated: u64 = 0;

    let response = ChatResponse { content: String::new(), input_tokens: Some(200), output_tokens: Some(300), stop_reason: Some("end_turn".to_string()) };
    accumulate_usage(&response, &mut total_input, &mut total_output, &mut truncated);

    assert_eq!(total_input, 300);
    assert_eq!(total_output, 350);
    assert_eq!(truncated, 0);
}

#[test]
fn test_accumulate_usage_detects_truncation()
{
    let mut total_input: u64 = 0;
    let mut total_output: u64 = 0;
    let mut truncated: u64 = 0;

    let response_max = ChatResponse { content: String::new(), input_tokens: Some(100), output_tokens: Some(50), stop_reason: Some("max_tokens".to_string()) };
    accumulate_usage(&response_max, &mut total_input, &mut total_output, &mut truncated);
    assert_eq!(truncated, 1);

    let response_len = ChatResponse { content: String::new(), input_tokens: Some(100), output_tokens: Some(50), stop_reason: Some("length".to_string()) };
    accumulate_usage(&response_len, &mut total_input, &mut total_output, &mut truncated);
    assert_eq!(truncated, 2);
}

#[test]
fn test_accumulate_usage_handles_none()
{
    let mut total_input: u64 = 10;
    let mut total_output: u64 = 20;
    let mut truncated: u64 = 0;

    let response = ChatResponse { content: String::new(), input_tokens: None, output_tokens: None, stop_reason: None };
    accumulate_usage(&response, &mut total_input, &mut total_output, &mut truncated);

    assert_eq!(total_input, 10);
    assert_eq!(total_output, 20);
    assert_eq!(truncated, 0);
}

#[test]
fn test_classify_files_new() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let target = workspace.join("new_file.md");
    let mut map = HashMap::new();
    map.insert(target.clone(), rc("template content"));

    let classified = classify_files(&map, workspace);
    assert_eq!(classified.len(), 1);
    assert!(matches!(&classified[0], FileClass::New { display, .. } if display == "new_file.md") == true);
    Ok(())
}

#[test]
fn test_settle_current_merges_skips_merged_file_until_template_changes() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let target = workspace.join("merged.md");
    fs::write(&target, "template plus user lines")?;
    let mut tracker = FileTracker::new(workspace)?;
    let installed_sha = FileTracker::calculate_sha256(&target)?;
    tracker.record_installation_with_template(&target, installed_sha, FileTracker::calculate_sha256_bytes(b"template"), 5, &[], &[], "language".into());

    let mut map = HashMap::new();
    map.insert(normalize_path(&target), rc("template"));
    let settled = settle_current_merges(classify_files(&map, workspace), &tracker)?;
    assert!(matches!(&settled[0], FileClass::Unchanged { .. }) == true, "an unedited merge of the current template needs no LLM call");

    map.insert(normalize_path(&target), rc("newer template"));
    let settled = settle_current_merges(classify_files(&map, workspace), &tracker)?;
    assert!(matches!(&settled[0], FileClass::Diverged { .. }) == true, "a template change after the merge needs a new merge");

    Ok(())
}

#[test]
fn test_classify_files_unchanged() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let target = workspace.join("existing.md");
    fs::write(&target, "same content")?;

    let mut map = HashMap::new();
    map.insert(normalize_path(&target), rc("same content"));

    let classified = classify_files(&map, workspace);
    assert_eq!(classified.len(), 1);
    assert!(matches!(&classified[0], FileClass::Unchanged { .. }) == true);
    Ok(())
}

#[test]
fn test_classify_files_diverged() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let target = workspace.join("modified.md");
    fs::write(&target, "user customized content")?;

    let mut map = HashMap::new();
    map.insert(normalize_path(&target), rc("new template content"));

    let classified = classify_files(&map, workspace);
    assert_eq!(classified.len(), 1);
    assert!(matches!(&classified[0], FileClass::Diverged { .. }) == true);
    Ok(())
}

#[test]
fn test_classify_files_mixed() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let new_file = workspace.join("new.md");
    let unchanged_file = workspace.join("unchanged.md");
    let diverged_file = workspace.join("diverged.md");

    fs::write(&unchanged_file, "same")?;
    fs::write(&diverged_file, "user version")?;

    let mut map = HashMap::new();
    map.insert(new_file, rc("template"));
    map.insert(normalize_path(&unchanged_file), rc("same"));
    map.insert(normalize_path(&diverged_file), rc("template version"));

    let classified = classify_files(&map, workspace);
    assert_eq!(classified.len(), 3);

    let new_count = classified.iter().filter(|c| matches!(c, FileClass::New { .. })).count();
    let unchanged_count = classified.iter().filter(|c| matches!(c, FileClass::Unchanged { .. })).count();
    let diverged_count = classified.iter().filter(|c| matches!(c, FileClass::Diverged { .. })).count();

    assert_eq!(new_count, 1);
    assert_eq!(unchanged_count, 1);
    assert_eq!(diverged_count, 1);
    Ok(())
}

#[test]
fn test_plural()
{
    assert_eq!(plural(0), "s");
    assert_eq!(plural(1), "");
    assert_eq!(plural(2), "s");
    assert_eq!(plural(100), "s");
}

#[test]
fn test_classify_files_sorted_by_display_name() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let file_c = workspace.join("charlie.md");
    let file_a = workspace.join("alpha.md");
    let file_b = workspace.join("bravo.md");

    let mut map = HashMap::new();
    map.insert(file_c, ResolvedContent { content: "c".into(), lang: Vec::new(), agent: Vec::new(), category: "language".to_string(), origin: None });
    map.insert(file_a, ResolvedContent { content: "a".into(), lang: Vec::new(), agent: Vec::new(), category: "language".to_string(), origin: None });
    map.insert(file_b, ResolvedContent { content: "b".into(), lang: Vec::new(), agent: Vec::new(), category: "language".to_string(), origin: None });

    let classified = classify_files(&map, workspace);
    let displays: Vec<&str> = classified
        .iter()
        .map(|c| match c
        {
            | FileClass::New { display, .. } | FileClass::Unchanged { display } | FileClass::Diverged { display, .. } => display.as_str()
        })
        .collect();

    assert_eq!(displays, vec!["alpha.md", "bravo.md", "charlie.md"]);
    Ok(())
}

#[test]
fn test_partial_path()
{
    assert_eq!(partial_path(Path::new("/project/AGENTS.md")), PathBuf::from("/project/AGENTS.md.partial"));
    assert_eq!(partial_path(Path::new("relative.txt")), PathBuf::from("relative.txt.partial"));
}

#[test]
fn test_split_at_changelog_present()
{
    let content = "template half\n<!-- {changelog} -->\nchangelog half";
    let (upper, lower) = split_at_changelog(content).expect("marker present");
    assert_eq!(upper, "template half\n");
    assert_eq!(lower, "\nchangelog half");
}

#[test]
fn test_split_at_changelog_absent()
{
    let content = "no marker here";
    assert!(split_at_changelog(content).is_none() == true);
}

#[test]
fn test_reassemble_with_changelog()
{
    let merged = "merged template";
    let changelog = Some("\nuser changelog".to_string());
    let result = reassemble(merged, &changelog);
    assert_eq!(result, "merged template<!-- {changelog} -->\nuser changelog");
}

#[test]
fn test_reassemble_without_changelog()
{
    let merged = "full merged content";
    let result = reassemble(merged, &None);
    assert_eq!(result, "full merged content");
}

#[test]
fn test_collect_skills_filters_skill_md_only()
{
    let mut map = HashMap::new();
    map.insert(PathBuf::from("/ws/.agents/skills/git-workflow/SKILL.md"), rc("git skill body"));
    map.insert(PathBuf::from("/ws/AGENTS.md"), rc("agents body"));
    map.insert(PathBuf::from("/ws/conventions.md"), rc("conv body"));
    map.insert(PathBuf::from("/ws/.agents/skills/semver/SKILL.md"), rc("semver skill body"));

    let skills = collect_skills(&map);
    assert_eq!(skills.len(), 2);
    assert_eq!(skills[0].0, "git-workflow");
    assert_eq!(skills[0].1, "git skill body");
    assert_eq!(skills[1].0, "semver");
    assert_eq!(skills[1].1, "semver skill body");
}

#[test]
fn test_collect_skills_extracts_parent_dir_name()
{
    let mut map = HashMap::new();
    map.insert(PathBuf::from("/ws/.bogus/skills/my-skill/SKILL.md"), rc("body"));
    let skills = collect_skills(&map);
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].0, "my-skill");
}

#[test]
fn test_collect_skills_empty_map_returns_empty()
{
    let map: HashMap<PathBuf, ResolvedContent> = HashMap::new();
    assert!(collect_skills(&map).is_empty() == true);
}

#[test]
fn test_build_merge_messages_includes_skills_block()
{
    let skills = vec![("git-workflow".to_string(), "git skill body".to_string()), ("semver".to_string(), "semver skill body".to_string())];
    let messages = build_merge_messages("user content", "template content", &skills);
    assert_eq!(messages.len(), 2);
    let user_msg = &messages[1].content;
    assert!(user_msg.contains("<available_skills>") == true);
    assert!(user_msg.contains("</available_skills>") == true);
    assert!(user_msg.contains("### git-workflow") == true);
    assert!(user_msg.contains("### semver") == true);
    assert!(user_msg.contains("git skill body") == true);
    assert!(user_msg.contains("semver skill body") == true);
    assert!(user_msg.contains("REMOVE") == true);
    assert!(user_msg.contains("canonical source") == true);
}

#[test]
fn test_build_merge_messages_no_skills_matches_legacy()
{
    let messages = build_merge_messages("u", "t", &[]);
    let expected_user = "<current_file>\nu\n</current_file>\n\n<updated_template>\nt\n</updated_template>\n\nMerge these files. Preserve all user customizations \
                         while incorporating template updates. Output ONLY the merged file content.";
    assert_eq!(messages[1].content, expected_user);
}

#[test]
fn test_classify_files_marks_agents_md_as_main() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let agents = workspace.join("AGENTS.md");
    let other = workspace.join(".bogus/instructions.md");
    fs::create_dir_all(other.parent().ok_or_else(|| anyhow::anyhow!("missing parent"))?)?;
    fs::write(&agents, "user agents")?;
    fs::write(&other, "user instructions")?;

    let mut map = HashMap::new();
    map.insert(normalize_path(&agents), rc("template agents"));
    map.insert(normalize_path(&other), rc("template instructions"));

    let classified = classify_files(&map, workspace);
    assert_eq!(classified.len(), 2);

    let mut saw_main = false;
    let mut saw_non_main = false;
    for c in &classified
    {
        if let FileClass::Diverged { target, is_main, .. } = c
        {
            let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "AGENTS.md"
            {
                assert!(*is_main == true);
                saw_main = true;
            }
            else if name == "instructions.md"
            {
                assert!(*is_main == false);
                saw_non_main = true;
            }
        }
    }
    assert!(saw_main == true);
    assert!(saw_non_main == true);
    Ok(())
}

#[test]
fn test_classify_files_changelog_only_diff_is_unchanged() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let target = workspace.join("AGENTS.md");
    let template_upper = "template content\n";
    let template = format!("{}<!-- {{changelog}} -->\n## Log\n\n- initial", template_upper);
    let user = format!("{}<!-- {{changelog}} -->\n## Log\n\n- initial\n- user entry", template_upper);
    fs::write(&target, &user)?;

    let mut map = HashMap::new();
    map.insert(normalize_path(&target), rc(&template));

    let classified = classify_files(&map, workspace);
    assert_eq!(classified.len(), 1);
    assert!(matches!(&classified[0], FileClass::Unchanged { .. }) == true);
    Ok(())
}

#[test]
fn test_classify_files_template_half_differs_is_diverged() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let target = workspace.join("AGENTS.md");
    let template = "NEW template\n<!-- {changelog} -->\n## Log\n\n- initial";
    let user = "OLD template\n<!-- {changelog} -->\n## Log\n\n- initial\n- user entry";
    fs::write(&target, user)?;

    let mut map = HashMap::new();
    map.insert(normalize_path(&target), rc(template));

    let classified = classify_files(&map, workspace);
    assert_eq!(classified.len(), 1);
    match &classified[0]
    {
        | FileClass::Diverged { template_content, user_content, user_changelog, .. } =>
        {
            assert_eq!(template_content, "NEW template\n");
            assert_eq!(user_content, "OLD template\n");
            assert!(user_changelog.is_some() == true);
            assert!(user_changelog.as_ref().unwrap().contains("user entry") == true);
        }
        | other => panic!("expected Diverged, got {:?}", std::mem::discriminant(other))
    }
    Ok(())
}
