//! Smart (AI-assisted) features for init and doctor commands

use std::fs;

use owo_colors::OwoColorize;

use super::TemplateManager;
use crate::{Result, llm::ChatMessage, template_engine::AGENTS_MD, ui::Mark};

/// Kind of issue detected by the smart doctor analysis
#[derive(Debug)]
pub enum SmartIssueKind
{
    /// Two or more instructions that directly conflict with each other
    Contradiction,
    /// A reference to a tool, version, or URL that may be outdated
    StaleReference,
    /// An instruction that is ambiguous or difficult to follow correctly
    UnclearInstruction
}

impl SmartIssueKind
{
    /// The indented report line for an issue of this kind with `description`
    pub fn report_line(&self, description: &str) -> String
    {
        match self
        {
            | Self::Contradiction => format!("  {} {} {}", "!".red(), "Contradiction:    ".red(), description.red()),
            | Self::StaleReference => format!("  {} {} {}", Mark::Warn.render(), "Stale reference:  ".yellow(), description.yellow()),
            | Self::UnclearInstruction => format!("  {} {} {}", Mark::Info.render(), "Unclear:          ".blue(), description.blue())
        }
    }
}

/// An issue detected by AI-assisted linting of instruction files
#[derive(Debug)]
pub struct SmartIssue
{
    pub kind:        SmartIssueKind,
    pub description: String
}

/// Parses the LLM JSON response into a list of SmartIssues
///
/// Extracts the JSON array from the response (tolerates surrounding prose),
/// deserializes each entry, and maps kind strings to `SmartIssueKind` variants.
/// Entries with unrecognized kinds or empty descriptions are silently skipped.
fn parse_smart_issues(response: &str) -> Result<Vec<SmartIssue>>
{
    let start = response.find('[').unwrap_or(0);
    let end = response.rfind(']').map(|i| i + 1).unwrap_or(response.len());
    let json_slice = &response[start..end];

    let raw: Vec<serde_json::Value> = serde_json::from_str(json_slice).map_err(|e| anyhow::anyhow!("Failed to parse smart issues JSON: {}", e))?;

    let mut issues: Vec<SmartIssue> = Vec::new();
    for item in raw
    {
        let kind_str = item["kind"].as_str().unwrap_or("").to_lowercase();
        let description = item["description"].as_str().unwrap_or("").to_string();

        let kind = match kind_str.as_str()
        {
            | "contradiction" => SmartIssueKind::Contradiction,
            | "stale_reference" => SmartIssueKind::StaleReference,
            | "unclear_instruction" => SmartIssueKind::UnclearInstruction,
            | _ => continue
        };

        if description.is_empty() == false
        {
            issues.push(SmartIssue { kind, description });
        }
    }

    Ok(issues)
}

impl TemplateManager
{
    /// Runs AI-assisted linting on the installed AGENTS.md
    ///
    /// Finds the installed AGENTS.md for the current workspace, reads its content,
    /// and asks the LLM to identify contradictions, stale references, and unclear
    /// instructions. Returns a list of detected issues.
    ///
    /// Provider and model are resolved from config (`merge.provider`/`merge.model`)
    /// or auto-detected from environment API keys.
    ///
    /// # Errors
    ///
    /// Returns an error if provider resolution, file reading, or the LLM call fails
    pub fn smart_doctor(&self) -> Result<Vec<SmartIssue>>
    {
        let client = self.llm_client()?;

        let workspace = &self.workspace;
        let tracker = self.open_tracker(false)?;

        // Find the installed AGENTS.md (category "main") or fall back to workspace root
        let agents_md_path = tracker.absolute_entries_by_category("main").next().map(|(path, _)| path).unwrap_or_else(|| workspace.join(AGENTS_MD));

        require!(agents_md_path.exists() == true, Err(anyhow::anyhow!("No AGENTS.md found in workspace. Run 'slopctl init' first.")));

        let content = fs::read_to_string(&agents_md_path)?;

        self.ui.info("Analyzing AGENTS.md with AI...");

        let messages = vec![
            ChatMessage::system(
                "You are a technical editor reviewing an AI coding assistant instruction file (AGENTS.md). Identify issues in exactly three categories: \
                 \"contradiction\" (two or more instructions that directly conflict), \"stale_reference\" (a tool name, version number, or URL that appears \
                 outdated), \"unclear_instruction\" (an instruction that is ambiguous or interpretable in multiple ways). Respond with a JSON array only — no other \
                 text. Each element must have exactly two string fields: \"kind\" (one of: contradiction, stale_reference, unclear_instruction) and \"description\" \
                 (a short explanation under 120 characters). If no issues are found, respond with an empty array: []"
            ),
            ChatMessage::user(format!("Review this AGENTS.md for issues:\n\n{}", content)),
        ];

        let response = client.chat(&messages)?;
        parse_smart_issues(&response.content)
    }
}

#[cfg(test)] mod tests;
