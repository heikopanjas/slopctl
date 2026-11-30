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
    Result,
    file_tracker::{FileStatus, FileTracker, Provenance},
    llm::{ChatMessage, ChatResponse, LlmClient, Provider},
    model_defaults::{self, ModelCatalog},
    template_engine::{AGENTS_MD, ResolvedContent, TemplateEngine, UpdateOptions, join_at_changelog, split_at_changelog},
    ui::{Mark, Ui},
    utils::{display_path, plural}
};

/// User-supplied overrides that control which templates are considered during merge
#[derive(Default)]
pub struct MergeOptions<'a>
{
    /// Language override; must be installed. When omitted, every installed language is included
    pub lang:     Option<&'a str>,
    /// Agent override; must be installed. When omitted, every installed agent is included
    pub agent:    Option<&'a str>,
    /// Mission statement to use when generating the fresh template for comparison
    pub mission:  Option<&'a str>,
    /// What to do with a `.partial` an interrupted merge left
    pub partials: PartialHandling
}

/// What `merge` does with a `.partial` file an interrupted merge left (SPEC-37)
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PartialHandling
{
    /// Leave the file alone and name the two options
    #[default]
    Stop,
    /// Use the partial output as the merge result (`--resume`)
    Resume,
    /// Merge the file again, overwriting the partial (`--discard-partial`)
    Discard
}

/// Classification of a file in the target-source map
enum FileClass
{
    /// File does not exist on disk; write template content directly
    New
    {
        target: PathBuf, content: String, provenance: Provenance, display: String
    },
    /// File exists and content matches template; skip
    Unchanged
    {
        display: String
    },
    /// File exists and is byte-identical to its template; the tracker may record an older SHA
    Identical
    {
        target: PathBuf, provenance: Provenance, display: String
    },
    /// Tracked, identical to its template, but the tracker records another SHA; record it (SPEC-37)
    Resync
    {
        target: PathBuf, sha: String, provenance: Provenance, display: String
    },
    /// Tracked and unedited since slopctl wrote it, but the template changed: a plain copy refreshes it
    Refresh
    {
        target: PathBuf, content: String, provenance: Provenance, display: String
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
        provenance:       Provenance,
        display:          String,
        /// True when this file is the main AGENTS.md; enables skill-aware merging
        is_main:          bool,
        /// SHA-256 of the full template content, recorded so a later update can tell the merge is current
        template_sha:     String
    }
}

impl FileClass
{
    /// The workspace-relative path shown for this file
    fn display(&self) -> &str
    {
        match self
        {
            | Self::New { display, .. } |
            Self::Unchanged { display } |
            Self::Identical { display, .. } |
            Self::Resync { display, .. } |
            Self::Refresh { display, .. } |
            Self::Diverged { display, .. } => display
        }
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

        let workspace = &self.workspace;

        // Without --agent, union the resolved content across all installed agents so every
        // agent's instruction and prompt files participate in the merge; an agent that is only
        // detected by its marker directory gets no files (SPEC-19, SPEC-37).
        // The mission reads the configuration the catalogs were just loaded from; one error path.
        let (catalogs, mission) = self.catalogs().and_then(|catalogs| self.mission(options.mission, dry_run).map(|mission| (catalogs, mission)))?;
        // A tracker error is reported after resolution errors, as resolution runs without it.
        let tracker = self.open_tracker(dry_run == false);
        let installed_languages = tracker.as_ref().map(FileTracker::get_installed_languages).unwrap_or_default();
        let installed_agents = tracker.as_ref().map(FileTracker::get_installed_agents).unwrap_or_default();
        let update_options = UpdateOptions {
            lang: options.lang,
            agent: options.agent,
            mission: mission.as_deref(),
            installed_languages: &installed_languages,
            installed_agents: &installed_agents,
            ..Default::default()
        };
        // Every installed language and agent takes part unless --lang/--agent narrows it (SPEC-36).
        let agents = super::scope::effective_agent_scope(options.agent, &catalogs, &installed_agents)?;
        let mut content_map = HashMap::new();
        for lang_opt in super::scope::effective_language_scope(options.lang, &catalogs, &installed_languages)?
        {
            for agent_opt in &agents
            {
                let per_set_options = UpdateOptions { lang: lang_opt.as_deref(), agent: agent_opt.as_deref(), ..update_options };
                for (target, resolved) in engine.build_target_content_map(&per_set_options, &catalogs)?
                {
                    content_map.entry(target).or_insert(resolved);
                }
            }
        }
        let mut file_tracker = tracker?;
        // A target that is a symbolic link is the user's choice; merge never writes through it (SPEC-49).
        let mut linked: Vec<PathBuf> = content_map.keys().filter(|target| crate::utils::is_symlink(target) == true).cloned().collect();
        linked.sort();
        for target in &linked
        {
            content_map.remove(target);
            self.ui.item(Mark::Skip, &format!("{} (skipped - a symbolic link; slopctl never writes through it)", display_path(target, workspace).yellow()));
        }
        let classified = settle_tracked(classify_files(&content_map, workspace)?, &file_tracker);
        let skills = collect_skills(&content_map);

        let count = |wanted: &dyn Fn(&FileClass) -> bool| classified.iter().filter(|class| wanted(class) == true).count();
        let new_count = count(&|class| matches!(class, FileClass::New { .. }));
        let refresh_count = count(&|class| matches!(class, FileClass::Refresh { .. }));
        let diverged_count = count(&|class| matches!(class, FileClass::Diverged { .. }));
        let unchanged_count = count(&|class| matches!(class, FileClass::Unchanged { .. } | FileClass::Resync { .. }));
        let template_version = crate::bom::TemplateConfig::load(&self.config_dir).map(|c| c.version).unwrap_or(0);

        if new_count == 0 && refresh_count == 0 && diverged_count == 0
        {
            // A stale SHA of an unchanged file is still recorded.
            let resynced = self.resync_unchanged(&classified, &mut file_tracker, template_version, dry_run, verbose);
            self.ui.ok("All files are up to date");
            if verbose == true
            {
                self.ui.info(&format!("{} file{} unchanged", unchanged_count, plural(unchanged_count, "", "s")));
            }
            return if resynced == true
            {
                file_tracker.save()
            }
            else
            {
                Ok(())
            };
        }

        self.ui.info(&format!(
            "{} new, {} to refresh, {} to merge, {} unchanged",
            new_count.to_string().green(),
            refresh_count.to_string().green(),
            diverged_count.to_string().yellow(),
            unchanged_count.to_string().dimmed()
        ));
        self.ui.blank();

        // The LLM is set up only when a file is actually merged, not resumed or skipped.
        let needs_llm = dry_run == false &&
            classified.iter().any(|class| {
                matches!(class, FileClass::Diverged { target, .. } if matches!(plan_diverged(target, preview, options.partials, &|path| path.exists()), DivergedPlan::Merge { .. }))
            });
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

        let mut total_input: u64 = 0;
        let mut total_output: u64 = 0;
        let mut truncated_count: u64 = 0;
        let mut failed_count: usize = 0;
        self.resync_unchanged(&classified, &mut file_tracker, template_version, dry_run, verbose);

        for entry in &classified
        {
            match entry
            {
                | FileClass::New { target, content, provenance, display } | FileClass::Refresh { target, content, provenance, display } =>
                {
                    let refresh = matches!(entry, FileClass::Refresh { .. });
                    if dry_run == true
                    {
                        let (mark, verb) = if refresh == true
                        {
                            (Mark::Overwrite, "Would refresh")
                        }
                        else
                        {
                            (Mark::Create, "Would create")
                        };
                        self.ui.item(mark, &format!("{}: {}", verb, display.green()));
                    }
                    else
                    {
                        // An unedited file needs no LLM: the template is copied over it (SPEC-37).
                        crate::utils::write_file_with_mkdir(target, content)?;
                        let verb = if refresh == true
                        {
                            "Refreshed"
                        }
                        else
                        {
                            "Created"
                        };
                        self.ui.item(Mark::Ok, &format!("{} {}", verb, display.green()));

                        let sha = FileTracker::calculate_sha256_bytes(content.as_bytes());
                        file_tracker.record(target, sha, None, template_version, provenance);
                    }
                }
                | FileClass::Unchanged { .. } | FileClass::Identical { .. } | FileClass::Resync { .. } =>
                {}
                | FileClass::Diverged { target, template_content, user_content, user_changelog, provenance, display, is_main, template_sha } =>
                {
                    if dry_run == true
                    {
                        self.ui.line(&format!("  {} Would merge: {}", "→".yellow(), display.yellow()));
                        continue;
                    }

                    let (output_path, partial, merged) = match plan_diverged(target, preview, options.partials, &|path| path.exists())
                    {
                        | DivergedPlan::Skip { path, reason } =>
                        {
                            let rel = display_path(&path, workspace);
                            self.ui.item(Mark::Warn, &format!("{} {} {}", "Skipped:".yellow(), display.yellow(), format!("({}: {})", reason, rel).dimmed()));
                            continue;
                        }
                        | DivergedPlan::Resume { output, partial } =>
                        {
                            // The interrupted merge's output is taken as it is (--resume).
                            let merged = fs::read_to_string(&partial).map(Some).map_err(anyhow::Error::from);
                            (output, partial, merged)
                        }
                        | DivergedPlan::Merge { output, partial } =>
                        {
                            let llm = client.as_ref().expect("LlmClient required for diverged files");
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
                            let merged = response.map(|response| {
                                let truncated = accumulate_usage(&response, &mut total_input, &mut total_output, &mut truncated_count);
                                if truncated == true
                                {
                                    None
                                }
                                else
                                {
                                    Some(response.content)
                                }
                            });
                            (output, partial, merged)
                        }
                    };

                    let written = merged.and_then(|merged| match merged
                    {
                        | Some(upper) =>
                        {
                            let content = join_at_changelog(&upper, user_changelog.as_deref());
                            fs::write(&output_path, &content).map(|()| Some(content)).map_err(anyhow::Error::from)
                        }
                        | None => Ok(None)
                    });

                    let rel_partial = display_path(&partial, workspace);
                    self.ui.write("\r\x1b[2K");
                    match written
                    {
                        | Ok(Some(content)) =>
                        {
                            let _ = fs::remove_file(&partial);
                            if preview == true
                            {
                                self.ui.item(Mark::Ok, &format!("wrote {}", display_path(&output_path, workspace).yellow()));
                            }
                            else
                            {
                                self.ui.item(Mark::Ok, &format!("merged {}", display.yellow()));
                                let sha = FileTracker::calculate_sha256_bytes(content.as_bytes());
                                file_tracker.record(target, sha, Some(template_sha.clone()), template_version, provenance);
                            }
                        }
                        | Ok(None) =>
                        {
                            failed_count += 1;
                            self.ui.item(
                                Mark::Warn,
                                &format!("{} {} (truncated, partial saved: {})", display.yellow(), "hit max_tokens limit".red(), rel_partial.dimmed())
                            );
                        }
                        | Err(e) =>
                        {
                            failed_count += 1;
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

        // A failed or truncated merge fails the command, after the others were recorded (SPEC-37).
        if failed_count > 0
        {
            return Err(anyhow::anyhow!("{} file{} could not be merged; see the messages above", failed_count, plural(failed_count, "", "s")));
        }
        Ok(())
    }

    /// Records the SHA of every resynced file unless `dry_run`; true when any was recorded
    fn resync_unchanged(&self, classified: &[FileClass], tracker: &mut FileTracker, template_version: u32, dry_run: bool, verbose: bool) -> bool
    {
        let mut resynced = false;
        for class in classified
        {
            match class
            {
                | FileClass::Resync { target, sha, provenance, display } =>
                {
                    if dry_run == false
                    {
                        tracker.record(target, sha.clone(), None, template_version, provenance);
                        resynced = true;
                    }
                    if verbose == true
                    {
                        self.ui.line(&format!("  {} {} (unchanged, tracker updated)", "○".dimmed(), display.dimmed()));
                    }
                }
                | FileClass::Unchanged { display } if verbose == true => self.ui.line(&format!("  {} {} (unchanged)", "○".dimmed(), display.dimmed())),
                | _ =>
                {}
            }
        }
        resynced
    }

    /// Builds the LLM client from the model catalog and the configured or detected provider
    ///
    /// # Errors
    ///
    /// Returns an error if the model catalog is missing, no provider is configured or detected, or
    /// the provider cannot be set up (unknown name, missing API key)
    pub(super) fn llm_client(&self) -> Result<LlmClient>
    {
        let catalog = model_defaults::load_model_catalog_from_dir(&self.config_dir).map_err(|e| anyhow::anyhow!("{}\nRun: slopctl models --update", e))?;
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
        let config = self.effective_config()?;
        let provider =
            config.get("merge.provider").or_else(|| Provider::detect_from_env(catalog, self.env).map(|detected| detected.name().to_string())).ok_or_else(|| {
                anyhow::anyhow!(
                    "No LLM provider configured or auto-detected.\nSet an API key env var (OPENAI_API_KEY, ANTHROPIC_API_KEY, MISTRAL_API_KEY),\nor configure: \
                     slopctl config --set merge.provider openai\nSupported: openai, anthropic, ollama, mistral"
                )
            })?;
        let model = config.get("merge.model");

        Ok((provider, model))
    }
}

/// Classifies every entry in the content map as New, Unchanged, or Diverged.
/// When the changelog marker is present in both files, only the template half
/// is compared -- changelog-only differences are classified as Unchanged.
fn classify_files(content_map: &HashMap<PathBuf, ResolvedContent>, workspace: &Path) -> Result<Vec<FileClass>>
{
    let mut classified = Vec::with_capacity(content_map.len());

    for (target, resolved) in content_map
    {
        let display = display_path(target, workspace);
        let template_content = &resolved.content;
        let template_sha = FileTracker::calculate_sha256_bytes(template_content.as_bytes());
        let is_main = target.file_name().is_some_and(|n| n == AGENTS_MD);

        if target.exists() == false
        {
            classified.push(FileClass::New { target: target.clone(), content: template_content.clone(), provenance: resolved.provenance.clone(), display });
            continue;
        }

        // A file that is not readable text is not merged: the LLM would only see the template and replace it.
        let current_content = fs::read_to_string(target).map_err(|e| anyhow::anyhow!("Cannot read {} for merging: {}", display, e))?;
        let halves = split_at_changelog(template_content).zip(split_at_changelog(&current_content));
        if current_content == *template_content
        {
            classified.push(FileClass::Identical { target: target.clone(), provenance: resolved.provenance.clone(), display });
            continue;
        }
        if halves.is_some_and(|((tmpl_upper, _), (user_upper, _))| tmpl_upper == user_upper) == true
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
            provenance: resolved.provenance.clone(),
            display,
            is_main,
            template_sha
        });
    }

    classified.sort_by(|a, b| a.display().cmp(b.display()));

    Ok(classified)
}

/// Decides with the tracker which files really need the LLM (SPEC-37)
///
/// Only files the user changed are merged. A diverged file that is an unedited merge of the
/// current template is unchanged; one that is unedited since slopctl wrote it is refreshed with a
/// plain copy. An identical file whose tracker entry records another SHA gets its SHA recorded;
/// untracked identical files stay untracked, because nothing registers a user's file.
fn settle_tracked(classified: Vec<FileClass>, tracker: &FileTracker) -> Vec<FileClass>
{
    classified
        .into_iter()
        .map(|class| match class
        {
            | FileClass::Diverged { target, template_content, user_content, user_changelog, provenance, display, is_main, template_sha } =>
            {
                match tracker.check_modification(&target).ok()
                {
                    | Some(FileStatus::Merged) if tracker.is_current(&target, &template_sha) == true => FileClass::Unchanged { display },
                    | Some(FileStatus::Unmodified) =>
                    {
                        let content = join_at_changelog(&template_content, user_changelog.as_deref());
                        FileClass::Refresh { target, content, provenance, display }
                    }
                    | _ => FileClass::Diverged { target, template_content, user_content, user_changelog, provenance, display, is_main, template_sha }
                }
            }
            | FileClass::Identical { target, provenance, display } => match tracker.check_modification(&target).ok()
            {
                | Some(FileStatus::Modified | FileStatus::Merged) =>
                {
                    let sha = FileTracker::calculate_sha256(&target).unwrap_or_default();
                    FileClass::Resync { target, sha, provenance, display }
                }
                | _ => FileClass::Unchanged { display }
            },
            | other => other
        })
        .collect()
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

    vec![ChatMessage::system(MERGE_SYSTEM_PROMPT), ChatMessage::user(user_body)]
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

/// Where the merge of one diverged file goes, or why it is skipped
#[derive(Debug, PartialEq, Eq)]
enum DivergedPlan
{
    /// Merge into `output` (the target, or its `.merged` sidecar in preview), streaming into `partial`
    Merge
    {
        output: PathBuf, partial: PathBuf
    },
    /// Use the `partial` an interrupted merge left as the result for `output` (`--resume`)
    Resume
    {
        output: PathBuf, partial: PathBuf
    },
    /// A leftover of an earlier run is in the way; it is never overwritten
    Skip
    {
        path: PathBuf, reason: &'static str
    }
}

/// Plans the merge of a diverged `target`; `exists` says which paths are already on disk
fn plan_diverged(target: &Path, preview: bool, partials: PartialHandling, exists: &dyn Fn(&Path) -> bool) -> DivergedPlan
{
    let output = if preview == true
    {
        with_suffix(target, ".merged")
    }
    else
    {
        target.to_path_buf()
    };
    let partial = with_suffix(target, ".partial");
    if preview == true && exists(&output) == true
    {
        DivergedPlan::Skip { path: output, reason: ".merged already exists" }
    }
    else if exists(&partial) == true && partials == PartialHandling::Stop
    {
        DivergedPlan::Skip { path: partial, reason: ".partial exists from previous run; use --resume to keep it or --discard-partial to merge again" }
    }
    else if exists(&partial) == true && partials == PartialHandling::Resume
    {
        DivergedPlan::Resume { output, partial }
    }
    else
    {
        // A new merge creates the partial afresh, which also discards a leftover one.
        DivergedPlan::Merge { output, partial }
    }
}

/// Returns `path` with `suffix` appended to its file name, e.g. the `.merged` sidecar or `.partial` recovery file
fn with_suffix(path: &Path, suffix: &str) -> PathBuf
{
    let mut extended = path.as_os_str().to_owned();
    extended.push(suffix);
    PathBuf::from(extended)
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
    let truncated = response.is_truncated();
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
