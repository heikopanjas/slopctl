use std::collections::HashMap;

use super::*;
use crate::utils::normalize_path;

fn rc(content: &str) -> ResolvedContent
{
    ResolvedContent { content: content.to_string(), provenance: Provenance { category: "language".to_string(), ..Default::default() } }
}

/// Synthetic model catalog for `resolve_provider_and_model`; detection follows the catalog order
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
    api: openai
    max_tokens: 1024
  - name: anthropic
    api_key_env: ANTHROPIC_API_KEY
    endpoint: https://api.anthropic.com/v1/messages
    models_endpoint: https://api.anthropic.com/v1/models
    default_model: test-anthropic-model
    api: anthropic
    max_tokens: 1024
  - name: mistral
    api_key_env: MISTRAL_API_KEY
    endpoint: https://api.mistral.ai/v1/chat/completions
    models_endpoint: https://api.mistral.ai/v1/models
    default_model: test-mistral-model
    api: openai
    max_tokens: 1024
"#
    )
    .expect("synthetic model catalog should parse")
}

#[test]
fn test_with_suffix_names_the_merged_sidecar()
{
    assert_eq!(with_suffix(Path::new("/project/AGENTS.md"), ".merged"), PathBuf::from("/project/AGENTS.md.merged"));
    assert_eq!(with_suffix(Path::new("relative.txt"), ".merged"), PathBuf::from("relative.txt.merged"));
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

/// Manager with an empty global config dir, so `merge.provider`/`merge.model` cannot leak in, and the environment `env`
fn manager_with_env(config_temp: &tempfile::TempDir, env: fn(&str) -> Option<String>) -> TemplateManager
{
    TemplateManager {
        global_dir: Some(config_temp.path().to_path_buf()),
        env,
        ..crate::test_support::manager_in(config_temp.path().join("cache"), config_temp.path())
    }
}

#[test]
fn test_resolve_provider_no_env_no_config_returns_error()
{
    let config_temp = tempfile::tempdir().unwrap();
    let result = manager_with_env(&config_temp, |_| None).resolve_provider_and_model(&test_model_catalog());
    let hint = "Set an API key env var (OPENAI_API_KEY, ANTHROPIC_API_KEY, MISTRAL_API_KEY),\nor configure: slopctl config --set merge.provider <name>\nProviders in \
                model-defaults.yml: openai, anthropic, mistral";
    assert!(result.is_err_and(|e| e.to_string().contains(hint) == true) == true, "the hint is built from the catalog");
}

#[test]
fn test_resolve_provider_detects_openai_from_env()
{
    let config_temp = tempfile::tempdir().unwrap();
    let result = manager_with_env(&config_temp, |name| (name == "OPENAI_API_KEY").then(|| "test-key".to_string())).resolve_provider_and_model(&test_model_catalog());
    let (provider, model) = result.unwrap();
    assert_eq!(provider, "openai");
    assert_eq!(model, None);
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

    let classified = classify_files(&map, workspace)?;
    assert_eq!(classified.len(), 1);
    assert!(matches!(&classified[0], FileClass::New { display, .. } if display == "new_file.md") == true);
    Ok(())
}

#[test]
fn test_settle_tracked_skips_merged_file_until_template_changes() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();

    let target = workspace.join("merged.md");
    fs::write(&target, "template plus user lines")?;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let installed_sha = FileTracker::calculate_sha256(&target)?;
    tracker.record(&target, installed_sha, Some(FileTracker::calculate_sha256_bytes(b"template")), 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "language".into(),
        origin:   None
    });

    let mut map = HashMap::new();
    map.insert(normalize_path(&target), rc("template"));
    let settled = settle_tracked(classify_files(&map, workspace)?, &tracker);
    assert!(matches!(&settled[0], FileClass::Unchanged { .. }) == true, "an unedited merge of the current template needs no LLM call");

    map.insert(normalize_path(&target), rc("newer template"));
    let settled = settle_tracked(classify_files(&map, workspace)?, &tracker);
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

    let classified = classify_files(&map, workspace)?;
    assert_eq!(classified.len(), 1);
    assert!(matches!(&classified[0], FileClass::Identical { .. }) == true, "the tracker decides later whether its SHA is stale");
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

    let classified = classify_files(&map, workspace)?;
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

    let classified = classify_files(&map, workspace)?;
    assert_eq!(classified.len(), 3);

    let new_count = classified.iter().filter(|c| matches!(c, FileClass::New { .. })).count();
    let unchanged_count = classified.iter().filter(|c| matches!(c, FileClass::Identical { .. })).count();
    let diverged_count = classified.iter().filter(|c| matches!(c, FileClass::Diverged { .. })).count();

    assert_eq!(new_count, 1);
    assert_eq!(unchanged_count, 1);
    assert_eq!(diverged_count, 1);
    Ok(())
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
    map.insert(file_c, ResolvedContent { content: "c".into(), provenance: Provenance { category: "language".to_string(), ..Default::default() } });
    map.insert(file_a, ResolvedContent { content: "a".into(), provenance: Provenance { category: "language".to_string(), ..Default::default() } });
    map.insert(file_b, ResolvedContent { content: "b".into(), provenance: Provenance { category: "language".to_string(), ..Default::default() } });

    let classified = classify_files(&map, workspace)?;
    let displays: Vec<&str> = classified
        .iter()
        .map(|c| match c
        {
            | other => other.display()
        })
        .collect();

    assert_eq!(displays, vec!["alpha.md", "bravo.md", "charlie.md"]);
    Ok(())
}

#[test]
fn test_with_suffix_names_the_partial_recovery_file()
{
    assert_eq!(with_suffix(Path::new("/project/AGENTS.md"), ".partial"), PathBuf::from("/project/AGENTS.md.partial"));
    assert_eq!(with_suffix(Path::new("relative.txt"), ".partial"), PathBuf::from("relative.txt.partial"));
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
fn test_split_at_changelog_ignores_the_marker_in_running_text()
{
    let content = "# Skill\nWrite <!-- {changelog} --> on its own line.\n\n  <!-- {changelog} -->\n\n### Entry\n";
    let (upper, lower) = split_at_changelog(content).expect("a standalone marker line");
    assert_eq!(upper, "# Skill\nWrite <!-- {changelog} --> on its own line.\n\n  ", "the split is at the standalone line, not the first mention");
    assert_eq!(lower, "\n\n### Entry\n");
    assert!(split_at_changelog("Mentions <!-- {changelog} --> only inline.\n").is_none() == true, "a mention alone is no marker");
    assert_eq!(join_at_changelog(upper, Some(lower)), content, "joining restores the document");
}

#[test]
fn test_join_at_changelog_with_changelog()
{
    let merged = "merged template";
    let changelog = Some("\nuser changelog".to_string());
    let result = join_at_changelog(merged, changelog.as_deref());
    assert_eq!(result, "merged template<!-- {changelog} -->\nuser changelog");
}

#[test]
fn test_join_at_changelog_without_changelog()
{
    let merged = "full merged content";
    let result = join_at_changelog(merged, None);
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

    let classified = classify_files(&map, workspace)?;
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

    let classified = classify_files(&map, workspace)?;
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

    let classified = classify_files(&map, workspace)?;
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

#[test]
fn test_plan_diverged_skips_leftovers_of_an_earlier_run()
{
    let target = Path::new("/ws/AGENTS.md");
    let merged = PathBuf::from("/ws/AGENTS.md.merged");
    let partial = PathBuf::from("/ws/AGENTS.md.partial");
    let nothing = |_: &Path| false;
    let only_merged = |path: &Path| path == Path::new("/ws/AGENTS.md.merged");
    let only_partial = |path: &Path| path == Path::new("/ws/AGENTS.md.partial");

    assert_eq!(plan_diverged(target, false, PartialHandling::Stop, &nothing), DivergedPlan::Merge { output: target.to_path_buf(), partial: partial.clone() });
    assert_eq!(plan_diverged(target, true, PartialHandling::Stop, &nothing), DivergedPlan::Merge { output: merged.clone(), partial: partial.clone() });
    assert_eq!(plan_diverged(target, true, PartialHandling::Stop, &only_merged), DivergedPlan::Skip { path: merged, reason: ".merged already exists" });
    assert_eq!(
        plan_diverged(target, false, PartialHandling::Stop, &only_merged),
        DivergedPlan::Merge { output: target.to_path_buf(), partial: partial.clone() },
        "a sidecar only matters in preview"
    );
    assert_eq!(plan_diverged(target, false, PartialHandling::Stop, &only_partial), DivergedPlan::Skip {
        path:   partial.clone(),
        reason: ".partial exists from previous run; use --resume to keep it or --discard-partial to merge again"
    });
    // SPEC-37: a leftover partial is resumed or merged again on request.
    assert_eq!(plan_diverged(target, false, PartialHandling::Resume, &only_partial), DivergedPlan::Resume { output: target.to_path_buf(), partial: partial.clone() });
    assert_eq!(plan_diverged(target, false, PartialHandling::Discard, &only_partial), DivergedPlan::Merge { output: target.to_path_buf(), partial: partial.clone() });
    assert_eq!(plan_diverged(target, false, PartialHandling::Resume, &nothing), DivergedPlan::Merge { output: target.to_path_buf(), partial }, "nothing to resume");
}

#[test]
fn test_resolve_provider_reports_a_broken_config_file()
{
    // Regression (SPEC-01): a broken config fell back to whichever API key the environment had.
    let config_temp = tempfile::tempdir().unwrap();
    std::fs::write(config_temp.path().join("config.yml"), "merge: [broken").unwrap();
    let result = manager_with_env(&config_temp, |name| (name == "OPENAI_API_KEY").then(|| "test-key".to_string())).resolve_provider_and_model(&test_model_catalog());
    assert!(result.is_err_and(|e| e.to_string().starts_with("Invalid configuration file ")) == true);
}

#[test]
fn test_settle_tracked_refreshes_unedited_copies_and_resyncs_identical_ones() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let workspace = dir.path();
    let provenance = crate::file_tracker::Provenance { category: "language".into(), ..Default::default() };
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;

    let unedited = workspace.join("unedited.md");
    fs::write(&unedited, "old template")?;
    tracker.record(&unedited, FileTracker::calculate_sha256(&unedited)?, None, 5, &provenance);
    let identical = workspace.join("identical.md");
    fs::write(&identical, "template")?;
    tracker.record(&identical, "stale-sha".into(), None, 5, &provenance);

    let mut map = HashMap::new();
    map.insert(normalize_path(&unedited), rc("new template"));
    map.insert(normalize_path(&identical), rc("template"));
    let settled = settle_tracked(classify_files(&map, workspace)?, &tracker);
    let summary: Vec<(bool, &str)> = settled.iter().map(|class| (matches!(class, FileClass::Resync { .. } | FileClass::Refresh { .. }), class.display())).collect();
    assert_eq!(summary, [(true, "identical.md"), (true, "unedited.md")]);
    Ok(())
}
