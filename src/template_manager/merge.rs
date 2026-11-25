//! AI-assisted merge of customized files with updated templates

use std::{
    collections::HashMap,
    fs,
    io::Write as _,
    path::{Path, PathBuf}
};

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{
    EffectiveConfig, Result,
    agent_overlay::load_effective_catalogs,
    file_tracker::{FileStatus, FileTracker},
    llm::{ChatMessage, ChatResponse, LlmClient, Provider},
    model_defaults::{self, ModelCatalog},
    template_engine::{self, CHANGELOG_MARKER, ResolvedContent, TemplateEngine, UpdateOptions},
    ui::{Mark, Ui},
    utils::plural
};

/// User-supplied overrides that control which templates are considered during merge
pub struct MergeOptions<'a>
{
    /// Language/framework override (falls back to installed language from tracker)
    pub lang:    Option<&'a str>,
    /// Agent override; when omitted, all agents detected in the workspace are included
    pub agent:   Option<&'a str>,
    /// Mission statement to use when generating the fresh template for comparison
    pub mission: Option<&'a str>
}

/// Classification of a file in the target-source map
enum FileClass
{
    /// File does not exist on disk; write template content directly
    New
    {
        target:   PathBuf,
        content:  String,
        lang:     Vec<String>,
        agent:    Vec<String>,
        category: String,
        origin:   Option<String>,
        display:  String
    },
    /// File exists and content matches template; skip
    Unchanged
    {
        display: String
    },
    /// File exists and content differs from template; needs LLM merge.
    /// When the changelog marker is present, only the template half is stored
    /// for merging; the user's changelog tail is preserved separately.
    Diverged
    {
        target:           PathBuf,
        template_content: String,
        user_content:     String,
        user_changelog:   Option<String>,
        lang:             Vec<String>,
        agent:            Vec<String>,
        category:         String,
        origin:           Option<String>,
        display:          String,
        /// True when this file is the main AGENTS.md; enables skill-aware merging
        is_main:          bool,
        /// SHA-256 of the full template content, recorded so a later update can tell the merge is current
        template_sha:     String
    }
}

/// System prompt instructing the LLM how to perform the merge
const MERGE_SYSTEM_PROMPT: &str =
    "\
You are a file merge assistant that combines user-customized configuration files with updated templates. Follow these rules strictly:

1. PRESERVE all user customizations: added sections, modified content, custom notes, project-specific information, and any user-authored text. The merged output must \
     be ADDITIVE — never shorter than the user's current file unless removing an exact duplicate or content now covered by an <available_skills> entry (see rule 9).
2. INCORPORATE all new content from the updated template: new sections, updated instructions, structural changes, and new conventions.
3. When both files define the same section, prefer the user's version but integrate any genuinely new information from the template.
4. Maintain the overall document structure and formatting of the user's file.
5. Do NOT add commentary, explanations, or merge markers. Output ONLY the merged file content, ready to save.
6. If the template introduces a new section that the user's file does not have, insert it in a natural location that matches the template's ordering.
7. Do NOT remove any user content unless it directly contradicts a template change (in which case prefer the template's factual updates but keep user customizations).
8. CRITICAL: Changelog, history, and log sections (such as the 'Recent Updates & Decisions' entries in UPDATES.md) must be preserved IN FULL. Every single entry must \
     appear in the output exactly as it was in the user's file. These sections are append-only records and must never be summarized, truncated, or condensed.
9. SKILL DEDUPLICATION: When the user message contains an <available_skills> block, each entry inside it is the canonical source for the topic it covers. If any \
     guidance, conventions, build commands, coding rules, or other instructions in <current_file> are already covered by a skill, REMOVE the duplicated content from \
     the merged output and rely on the skill instead. You may keep a brief one-line reference naming the skill, but do not retain duplicated prose. This rule does \
     NOT override rule 8: changelog sections are still preserved in full.";

impl TemplateManager
{
    /// AI-assisted merge of customized workspace files with updated templates
    ///
    /// Follows the same file-resolution pipeline as `init`, but differs in conflict
    /// strategy: new files are written directly, unchanged files are skipped, and
    /// diverged files are sent to an LLM for AI-assisted merging.
    ///
    /// # Arguments
    ///
    /// * `options` - User-supplied overrides (lang, agent, mission)
    /// * `dry_run` - If true, shows what would happen without making changes
    /// * `preview` - If true, writes `.merged` sidecar files instead of replacing originals
    /// * `verbose` - If true, prints token usage, reports unchanged files, and dumps the outgoing chat messages plus streams the incoming agent response to stdout
    ///
    /// # Errors
    ///
    /// Returns an error if provider resolution fails, LLM calls fail, or file I/O fails
    pub fn merge(&self, options: &MergeOptions, dry_run: bool, preview: bool, verbose: bool) -> Result<()>
    {
        let engine = TemplateEngine::new(self);

        let update_options = UpdateOptions {
            lang:             options.lang,
            agent:            options.agent,
            mission:          options.mission,
            force:            false,
            dry_run:          false,
            partial:          None,
            local_cache_only: false
        };

        let workspace = &self.workspace;
        let _ = self.try_migrate_tracker(workspace, dry_run == false);

        // Without --agent, union the resolved content across all detected agents so
        // every agent's instruction and prompt files participate in the merge.
        let catalogs = load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), workspace)?;
        let mut content_map = HashMap::new();
        for agent_opt in super::partial_update::effective_agent_scope(options.agent, &catalogs, workspace)?
        {
            let per_agent_options = UpdateOptions { agent: agent_opt.as_deref(), ..update_options };
            for (target, resolved) in engine.build_target_content_map(&per_agent_options, &catalogs)?
            {
                content_map.entry(target).or_insert(resolved);
            }
        }
        let mut file_tracker = FileTracker::open(workspace, &self.ui, self.now)?;
        let classified = settle_current_merges(classify_files(&content_map, workspace)?, &file_tracker);
        let skills = collect_skills(&content_map);

        let new_count = classified.iter().filter(|c| matches!(c, FileClass::New { .. })).count();
        let diverged_count = classified.iter().filter(|c| matches!(c, FileClass::Diverged { .. })).count();
        let unchanged_count = classified.iter().filter(|c| matches!(c, FileClass::Unchanged { .. })).count();

        if new_count == 0 && diverged_count == 0
        {
            self.ui.ok("All files are up to date");
            if verbose == true
            {
                self.ui.info(&format!("{} file{} unchanged", unchanged_count, plural(unchanged_count, "", "s")));
            }
            return Ok(());
        }

        self.ui.info(&format!(
            "{} new, {} to merge, {} unchanged",
            new_count.to_string().green(),
            diverged_count.to_string().yellow(),
            unchanged_count.to_string().dimmed()
        ));
        self.ui.blank();

        let needs_llm = diverged_count > 0 && dry_run == false;
        let client = if needs_llm == true
        {
            let client = self.llm_client()?;
            self.ui.info(&format!("Using provider: {} ({})", client.provider_name().green(), client.model_name().yellow()));
            Some(client)
        }
        else
        {
            None
        };

        let template_version = template_engine::load_template_config(&self.config_dir).map(|c| c.version).unwrap_or(0);

        let mut total_input: u64 = 0;
        let mut total_output: u64 = 0;
        let mut truncated_count: u64 = 0;

        for entry in &classified
        {
            match entry
            {
                | FileClass::New { target, content, lang, agent, category, origin, display } =>
                {
                    if dry_run == true
                    {
                        self.ui.item(Mark::Create, &format!("Would create: {}", display.green()));
                    }
                    else
                    {
                        fs::create_dir_all(target.with_file_name("")).and_then(|()| fs::write(target, content))?;
                        self.ui.item(Mark::Ok, &format!("Created {}", display.green()));

                        let sha = FileTracker::calculate_sha256_bytes(content.as_bytes());
                        file_tracker.record_installation_with_owners(target, sha, template_version, lang, agent, category.clone());
                        file_tracker.set_origin(target, origin.as_deref());
                    }
                }
                | FileClass::Unchanged { display } =>
                {
                    if verbose == true
                    {
                        self.ui.line(&format!("  {} {} (unchanged)", "○".dimmed(), display.dimmed()));
                    }
                }
                | FileClass::Diverged { target, template_content, user_content, user_changelog, lang, agent, category, origin, display, is_main, template_sha } =>
                {
                    if dry_run == true
                    {
                        self.ui.line(&format!("  {} Would merge: {}", "→".yellow(), display.yellow()));
                        continue;
                    }

                    let llm = client.as_ref().expect("LlmClient required for diverged files");
                    let output_path = if preview == true
                    {
                        sidecar_path(target)
                    }
                    else
                    {
                        target.clone()
                    };
                    let partial = partial_path(target);

                    // Leftovers of an earlier run are never overwritten.
                    let leftover = if preview == true && output_path.exists() == true
                    {
                        Some((&output_path, ".merged already exists"))
                    }
                    else if partial.exists() == true
                    {
                        Some((&partial, ".partial exists from previous run"))
                    }
                    else
                    {
                        None
                    };
                    if let Some((path, reason)) = leftover
                    {
                        let rel = path.strip_prefix(workspace).unwrap_or(path);
                        self.ui.item(Mark::Warn, &format!("{} {} {}", "Skipped:".yellow(), display.yellow(), format!("({}: {})", reason, rel.display()).dimmed()));
                        continue;
                    }

                    let skill_context: &[(String, String)] = if *is_main == true
                    {
                        &skills
                    }
                    else
                    {
                        &[]
                    };
                    let messages = build_merge_messages(user_content, template_content, skill_context);

                    if verbose == true
                    {
                        print_outgoing_messages(&self.ui, display, &messages);
                    }
                    else
                    {
                        self.ui.write(&format!("  {} Merging {}... ", Mark::Info.render(), display.yellow()));
                    }

                    let mut char_count: usize = 0;
                    let start = std::time::Instant::now();
                    // Creating the recovery file, the request and writing the result share the error path of a failed merge.
                    let response = fs::File::create(&partial).map_err(anyhow::Error::from).and_then(|mut partial_file| {
                        llm.chat_stream(&messages, &mut |chunk| {
                            let _ = partial_file.write_all(chunk.as_bytes());
                            char_count += chunk.len();
                            if verbose == true
                            {
                                self.ui.write(chunk);
                            }
                            else
                            {
                                let elapsed = start.elapsed().as_secs();
                                self.ui.write(&format!(
                                    "\r  {} Merging {}... {}s ({} chars)",
                                    Mark::Info.render(),
                                    display.yellow(),
                                    elapsed,
                                    format_number(char_count as u64)
                                ));
                            }
                        })
                    });

                    if verbose == true
                    {
                        print_incoming_footer(&self.ui);
                    }

                    // `None` is a response cut off at the token limit; its partial file stays for inspection.
                    let written = response.and_then(|response| {
                        let truncated = accumulate_usage(&response, &mut total_input, &mut total_output, &mut truncated_count);
                        let content = reassemble(&response.content, user_changelog);
                        if truncated == true
                        {
                            Ok(None)
                        }
                        else
                        {
                            fs::write(&output_path, &content).map(|()| Some(content)).map_err(anyhow::Error::from)
                        }
                    });

                    let rel_partial = partial.strip_prefix(workspace).unwrap_or(&partial).display().to_string();
                    self.ui.write("\r\x1b[2K");
                    match written
                    {
                        | Ok(Some(content)) =>
                        {
                            let _ = fs::remove_file(&partial);
                            if preview == true
                            {
                                let rel = output_path.strip_prefix(workspace).unwrap_or(&output_path);
                                self.ui.item(Mark::Ok, &format!("wrote {}", rel.display().to_string().yellow()));
                            }
                            else
                            {
                                self.ui.item(Mark::Ok, &format!("merged {}", display.yellow()));
                                let sha = FileTracker::calculate_sha256_bytes(content.as_bytes());
                                file_tracker.record_installation_with_template(target, sha, template_sha.clone(), template_version, lang, agent, category.clone());
                                file_tracker.set_origin(target, origin.as_deref());
                            }
                        }
                        | Ok(None) =>
                        {
                            self.ui.item(
                                Mark::Warn,
                                &format!("{} {} (truncated, partial saved: {})", display.yellow(), "hit max_tokens limit".red(), rel_partial.dimmed())
                            );
                        }
                        | Err(e) =>
                        {
                            self.ui.line(&format!("  {} {} failed: {} (partial output, if any: {})", "!".red(), display.yellow(), e, rel_partial.dimmed()));
                        }
                    }
                }
            }
        }

        if dry_run == true
        {
            self.ui.dry_run_complete();
        }
        else
        {
            file_tracker.save()?;
            self.ui.blank();
            if preview == true
            {
                self.ui.info("Review .merged files, then replace originals when satisfied");
            }
            else
            {
                self.ui.ok("Merge complete.");
            }
        }

        if verbose == true && client.is_some() == true
        {
            let total = total_input + total_output;
            self.ui.info(&format!("Tokens: {} input, {} output ({} total)", format_number(total_input), format_number(total_output), format_number(total)));
            if truncated_count > 0
            {
                self.ui.warn(&format!("{} file{} truncated (hit max_tokens limit)", truncated_count, plural(truncated_count as usize, "", "s")));
            }
        }

        Ok(())
    }

    /// Builds the LLM client from the model catalog and the configured or detected provider
    ///
    /// # Errors
    ///
    /// Returns an error if the model catalog is missing, no provider is configured or detected, or
    /// the provider cannot be set up (unknown name, missing API key)
    pub(super) fn llm_client(&self) -> Result<LlmClient>
    {
        let catalog = model_defaults::load_model_catalog_from_dir(&self.config_dir).map_err(|e| anyhow::anyhow!("{}\nRun: slopctl templates --update", e))?;
        let (provider_name, model_name) = self.resolve_provider_and_model(&catalog)?;
        LlmClient::new(Provider::from_name(&provider_name)?, model_name.as_deref(), &catalog, self.env)
    }

    /// Resolves the LLM provider and model from config or env
    ///
    /// Priority: config `merge.provider` > auto-detect from environment API keys
    /// (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `MISTRAL_API_KEY`).
    /// Model: config `merge.model` > None (provider default used later).
    pub(super) fn resolve_provider_and_model(&self, catalog: &ModelCatalog) -> Result<(String, Option<String>)>
    {
        let config = EffectiveConfig::load(self.global_dir.as_deref(), &self.workspace).ok();
        let provider = config
            .as_ref()
            .and_then(|c| c.get("merge.provider"))
            .or_else(|| Provider::detect_from_env(catalog, self.env).map(|detected| detected.name().to_string()))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "No LLM provider configured or auto-detected.\nSet an API key env var (OPENAI_API_KEY, ANTHROPIC_API_KEY, MISTRAL_API_KEY),\nor configure: \
                     slopctl config --set merge.provider openai\nSupported: openai, anthropic, ollama, mistral"
                )
            })?;
        let model = config.and_then(|c| c.get("merge.model"));

        Ok((provider, model))
    }
}

/// Splits content at the changelog marker, returning (template_half, changelog_half).
/// If the marker is absent, returns None.
fn split_at_changelog(content: &str) -> Option<(&str, &str)>
{
    content.find(CHANGELOG_MARKER).map(|pos| {
        let template_half = &content[..pos];
        let changelog_half = &content[pos + CHANGELOG_MARKER.len()..];
        (template_half, changelog_half)
    })
}

/// Classifies every entry in the content map as New, Unchanged, or Diverged.
/// When the changelog marker is present in both files, only the template half
/// is compared -- changelog-only differences are classified as Unchanged.
fn classify_files(content_map: &HashMap<PathBuf, ResolvedContent>, workspace: &Path) -> Result<Vec<FileClass>>
{
    let mut classified = Vec::with_capacity(content_map.len());

    for (target, resolved) in content_map
    {
        let display = target.strip_prefix(workspace).unwrap_or(target).display().to_string();
        let template_content = &resolved.content;
        let template_sha = FileTracker::calculate_sha256_bytes(template_content.as_bytes());
        let is_main = target.file_name().is_some_and(|n| n == "AGENTS.md");

        if target.exists() == false
        {
            classified.push(FileClass::New {
                target: target.clone(),
                content: template_content.clone(),
                lang: resolved.lang.clone(),
                agent: resolved.agent.clone(),
                category: resolved.category.clone(),
                origin: resolved.origin.clone(),
                display
            });
            continue;
        }

        // A file that is not readable text is not merged: the LLM would only see the template and replace it.
        let current_content = fs::read_to_string(target).map_err(|e| anyhow::anyhow!("Cannot read {} for merging: {}", display, e))?;
        let halves = split_at_changelog(template_content).zip(split_at_changelog(&current_content));
        if current_content == *template_content || halves.is_some_and(|((tmpl_upper, _), (user_upper, _))| tmpl_upper == user_upper) == true
        {
            classified.push(FileClass::Unchanged { display });
            continue;
        }

        // With the changelog marker in both files, only the template halves are merged and the user's log is kept as is.
        let (template_part, user_part, user_changelog) = match halves
        {
            | Some(((tmpl_upper, _), (user_upper, user_lower))) => (tmpl_upper.to_string(), user_upper.to_string(), Some(user_lower.to_string())),
            | None => (template_content.clone(), current_content.clone(), None)
        };
        classified.push(FileClass::Diverged {
            target: target.clone(),
            template_content: template_part,
            user_content: user_part,
            user_changelog,
            lang: resolved.lang.clone(),
            agent: resolved.agent.clone(),
            category: resolved.category.clone(),
            origin: resolved.origin.clone(),
            display,
            is_main,
            template_sha
        });
    }

    classified.sort_by(|a, b| {
        let display_a = match a
        {
            | FileClass::New { display, .. } | FileClass::Unchanged { display } | FileClass::Diverged { display, .. } => display
        };
        let display_b = match b
        {
            | FileClass::New { display, .. } | FileClass::Unchanged { display } | FileClass::Diverged { display, .. } => display
        };
        display_a.cmp(display_b)
    });

    Ok(classified)
}

/// Reclassifies diverged files that are an unedited merge of the current template as unchanged
///
/// A merged file differs from its template by design. Without this step every merged file
/// would go back to the LLM on each run, although neither the user nor the template changed
/// it since the last merge.
fn settle_current_merges(classified: Vec<FileClass>, tracker: &FileTracker) -> Vec<FileClass>
{
    let mut settled = Vec::with_capacity(classified.len());
    for class in classified
    {
        let is_current_merge = match &class
        {
            | FileClass::Diverged { target, template_sha, .. } =>
                tracker.check_modification(target).is_ok_and(|status| status == FileStatus::Merged) == true &&
                    tracker.get_metadata(target).is_some_and(|metadata| metadata.template_sha() == template_sha) == true,
            | FileClass::New { .. } | FileClass::Unchanged { .. } => false
        };
        match class
        {
            | FileClass::Diverged { display, .. } if is_current_merge == true => settled.push(FileClass::Unchanged { display }),
            | other => settled.push(other)
        }
    }
    settled
}

/// Prints the outgoing chat messages to stdout for verbose mode
///
/// Emits a header with the file display name, then each message preceded by a
/// `[role]` tag. The format is meant for human inspection, not machine parsing.
fn print_outgoing_messages(ui: &Ui, display: &str, messages: &[ChatMessage])
{
    ui.blank();
    ui.line(&format!("{} {} {}", "──".dimmed(), format!("Merging {}", display).yellow().bold(), "──".dimmed()));
    ui.line(&"── Outgoing messages ──".dimmed().to_string());
    for msg in messages
    {
        ui.blank();
        ui.line(&format!("[{}]", msg.role).cyan().bold().to_string());
        ui.line(&msg.content);
    }
    ui.blank();
    ui.line(&"── Incoming response ──".dimmed().to_string());
    ui.blank();
}

/// Prints a closing separator after the streamed agent response
fn print_incoming_footer(ui: &Ui)
{
    ui.blank();
    ui.line(&"── End response ──".dimmed().to_string());
}

/// Builds the LLM messages for a merge operation
///
/// When `skills` is non-empty, an `<available_skills>` block is appended to the
/// user message and the LLM is instructed to remove duplicated content from the
/// merged output (skill becomes the canonical source). With an empty slice the
/// produced messages are byte-identical to the legacy v17.0.4 format.
fn build_merge_messages(user_content: &str, template_content: &str, skills: &[(String, String)]) -> Vec<ChatMessage>
{
    let user_body = if skills.is_empty() == true
    {
        format!(
            "<current_file>\n{}\n</current_file>\n\n<updated_template>\n{}\n</updated_template>\n\nMerge these files. Preserve all user customizations while \
             incorporating template updates. Output ONLY the merged file content.",
            user_content, template_content
        )
    }
    else
    {
        let mut skills_block = String::from("<available_skills>\n");
        for (name, content) in skills
        {
            skills_block.push_str("### ");
            skills_block.push_str(name);
            skills_block.push_str("\n\n");
            skills_block.push_str(content);
            skills_block.push_str("\n\n");
        }
        skills_block.push_str("</available_skills>");

        format!(
            "<current_file>\n{}\n</current_file>\n\n<updated_template>\n{}\n</updated_template>\n\n{}\n\nMerge these files. Preserve all user customizations while \
             incorporating template updates. Additionally, if any guidance in <current_file> is already covered by an entry in <available_skills>, REMOVE the \
             duplicated prose from the merged output and rely on the skill instead (the skill is the canonical source). Output ONLY the merged file content.",
            user_content, template_content, skills_block
        )
    };

    vec![ChatMessage { role: "system".to_string(), content: MERGE_SYSTEM_PROMPT.to_string() }, ChatMessage { role: "user".to_string(), content: user_body }]
}

/// Collects every SKILL.md present in the resolved template set
///
/// Returns `(skill_name, skill_md_content)` pairs sorted by skill name. The
/// skill name is the parent directory name of each `SKILL.md` target. Used by
/// the merge command to make AGENTS.md skill-aware.
fn collect_skills(content_map: &HashMap<PathBuf, ResolvedContent>) -> Vec<(String, String)>
{
    let mut skills: Vec<(String, String)> = content_map
        .iter()
        .filter(|(target, _)| target.file_name().is_some_and(|name| name == "SKILL.md") == true)
        .filter_map(|(target, resolved)| target.parent().and_then(Path::file_name).map(|name| (name.to_string_lossy().into_owned(), resolved.content.clone())))
        .collect();
    skills.sort_by(|a, b| a.0.cmp(&b.0));
    skills
}

/// Reassembles a merged template half with the user's original changelog.
/// If `user_changelog` is None (no marker was present), returns the merged content as-is.
fn reassemble(merged_template_half: &str, user_changelog: &Option<String>) -> String
{
    match user_changelog
    {
        | Some(changelog) => format!("{}{}{}", merged_template_half, CHANGELOG_MARKER, changelog),
        | None => merged_template_half.to_string()
    }
}

/// Returns the `.merged` sidecar path for a given file
fn sidecar_path(path: &Path) -> PathBuf
{
    let mut sidecar = path.as_os_str().to_owned();
    sidecar.push(".merged");
    PathBuf::from(sidecar)
}

/// Returns the `.partial` recovery path for a given file
fn partial_path(path: &Path) -> PathBuf
{
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    PathBuf::from(partial)
}

/// Accumulates token counts and detects truncation from a chat response; returns true when it was truncated
fn accumulate_usage(response: &ChatResponse, total_input: &mut u64, total_output: &mut u64, truncated_count: &mut u64) -> bool
{
    if let Some(input) = response.input_tokens
    {
        *total_input += input;
    }
    if let Some(output) = response.output_tokens
    {
        *total_output += output;
    }
    let truncated = response.stop_reason.as_deref().is_some_and(|reason| matches!(reason, "max_tokens" | "length"));
    *truncated_count += u64::from(truncated);
    truncated
}

/// Formats a number with comma separators for display (e.g. 12345 → "12,345")
fn format_number(n: u64) -> String
{
    let s = n.to_string();
    let mut result = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate()
    {
        if i > 0 && (s.len() - i).is_multiple_of(3) == true
        {
            result.push(',');
        }
        result.push(c);
    }
    result
}

#[cfg(test)] mod tests;
