//! Fenced parts of a document: the fragments slopctl writes into AGENTS.md
//!
//! Each fragment sits between a begin line naming its key and an end line, so slopctl can find
//! what it wrote among the user's own text. The tracker records the SHA of each part's body
//! (`FileMetadata.parts`); the begin and end lines are not part of the body.

use std::collections::BTreeMap;

use crate::file_tracker::FileTracker;

/// Start of a fragment's begin line, followed by the key and [`BEGIN_SUFFIX`]
const BEGIN_PREFIX: &str = "<!-- {fragment ";

/// End of a fragment's begin line
const BEGIN_SUFFIX: &str = "} -->";

/// The line that ends a fragment
pub(crate) const FRAGMENT_END: &str = "<!-- {/fragment} -->";

/// Wraps a fragment body in its begin and end lines
///
/// The body is trimmed and ends with one newline, the form [`parse`] reads back.
pub(crate) fn fence(key: &str, body: &str) -> String
{
    format!("{}{}{}\n{}\n{}", BEGIN_PREFIX, key, BEGIN_SUFFIX, body.trim(), FRAGMENT_END)
}

/// One complete fragment found in a document
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Part
{
    pub key: String,
    /// SHA-256 of the body with CRLF line endings read as LF
    pub sha: String
}

/// A fence that does not form a complete fragment
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PartProblem
{
    /// A begin line without an end line before the end of the document
    Unclosed(String),
    /// A begin line inside the open fragment `.0`, which is dropped
    Nested(String),
    /// An end line, at this 1-based line number, with no open fragment
    StrayEnd(usize),
    /// A second fragment with a key already seen; only the first counts
    Duplicate(String)
}

impl PartProblem
{
    /// Explanation for reports, e.g. `fragment 'x' is never closed`
    pub(crate) fn describe(&self) -> String
    {
        match self
        {
            | Self::Unclosed(key) => format!("fragment '{}' is not closed by '{}'", key, FRAGMENT_END),
            | Self::Nested(key) => format!("a fragment starts inside fragment '{}', which is not closed", key),
            | Self::StrayEnd(line) => format!("line {} closes a fragment that was never opened", line),
            | Self::Duplicate(key) => format!("fragment '{}' appears more than once; only the first counts", key)
        }
    }
}

/// Every fragment of a document, in order, and the fences that do not form one
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Parts
{
    pub parts:    Vec<Part>,
    pub problems: Vec<PartProblem>
}

impl Parts
{
    /// The SHA of each fragment by key, as the tracker records it
    pub(crate) fn shas(&self) -> BTreeMap<String, String>
    {
        self.parts.iter().map(|part| (part.key.clone(), part.sha.clone())).collect()
    }
}

/// Key of a begin line, compared trimmed like every marker line; `None` for any other line
fn begin_key(line: &str) -> Option<&str>
{
    line.trim().strip_prefix(BEGIN_PREFIX)?.strip_suffix(BEGIN_SUFFIX).filter(|key| key.is_empty() == false)
}

/// Finds the fragments of a document
///
/// Fence lines are compared trimmed. A begin line inside an open fragment
/// drops the open one and starts a new one; an end line without an open fragment is a problem and
/// otherwise ignored.
pub(crate) fn parse(content: &str) -> Parts
{
    // CRLF is read as LF, so a part keeps its SHA when an editor changes the line endings.
    let content = content.replace("\r\n", "\n");
    let mut found = Parts::default();
    let mut open: Option<(&str, String)> = None;

    for (index, line) in content.split_inclusive('\n').enumerate()
    {
        if let Some(key) = begin_key(line)
        {
            if let Some((previous, _)) = open.replace((key, String::new()))
            {
                found.problems.push(PartProblem::Nested(previous.to_string()));
            }
        }
        else if line.trim() == FRAGMENT_END
        {
            match open.take()
            {
                | Some((key, _)) if found.parts.iter().any(|part| part.key == key) == true => found.problems.push(PartProblem::Duplicate(key.to_string())),
                | Some((key, body)) => found.parts.push(Part { key: key.to_string(), sha: FileTracker::calculate_sha256_bytes(body.as_bytes()) }),
                | None => found.problems.push(PartProblem::StrayEnd(index + 1))
            }
        }
        else if let Some((_, body)) = open.as_mut()
        {
            body.push_str(line);
        }
    }

    found.problems.extend(open.map(|(key, _)| PartProblem::Unclosed(key.to_string())));
    found
}

#[cfg(test)] mod tests;
