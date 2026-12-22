//! Fenced parts of a document: the fragments slopctl writes into AGENTS.md
//!
//! Each fragment sits between a begin line naming its key and an end line, so slopctl can find
//! what it wrote among the user's own text. The tracker records the SHA of each part's body
//! (`FileMetadata.parts`); the begin and end lines are not part of the body. [`Document`] edits
//! parts in place and never changes a byte outside the lines it replaces.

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
/// The body is trimmed and ends with one newline, the form [`parse`] reads back and [`body_sha`] hashes.
pub(crate) fn fence(key: &str, body: &str) -> String
{
    format!("{}{}{}\n{}\n{}", BEGIN_PREFIX, key, BEGIN_SUFFIX, body.trim(), FRAGMENT_END)
}

/// SHA-256 of a fragment body as [`fence`] writes it, the SHA [`parse`] reports for an unedited part
pub(crate) fn body_sha(body: &str) -> String
{
    FileTracker::calculate_sha256_bytes(format!("{}\n", body.trim()).as_bytes())
}

/// One complete fragment found in a document
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Part
{
    pub key:     String,
    /// The lines between the fences, with CRLF line endings read as LF
    pub body:    String,
    /// SHA-256 of the body
    pub sha:     String,
    /// Name of the last section marker (`<!-- {languages} -->`) above the part, if any
    pub section: Option<String>,
    /// 0-based line of the begin line
    pub begin:   usize,
    /// 0-based line of the end line
    pub end:     usize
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

/// Every fragment and section marker of a document, in order, and the fences that do not form a fragment
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Parts
{
    pub parts:    Vec<Part>,
    /// Section markers with their 0-based line
    pub sections: Vec<(String, usize)>,
    pub problems: Vec<PartProblem>
}

impl Parts
{
    /// The SHA of each fragment by key, as the tracker records it
    pub(crate) fn shas(&self) -> BTreeMap<String, String>
    {
        self.parts.iter().map(|part| (part.key.clone(), part.sha.clone())).collect()
    }

    /// The part with this key
    pub(crate) fn get(&self, key: &str) -> Option<&Part>
    {
        self.parts.iter().find(|part| part.key == key)
    }
}

/// Key of a begin line, compared trimmed like every marker line; `None` for any other line
fn begin_key(line: &str) -> Option<&str>
{
    line.trim().strip_prefix(BEGIN_PREFIX)?.strip_suffix(BEGIN_SUFFIX).filter(|key| key.is_empty() == false)
}

/// Name of a section marker line such as `<!-- {languages} -->`; fences and other comments are not markers
fn section_name(line: &str) -> Option<&str>
{
    line.trim().strip_prefix("<!-- {")?.strip_suffix("} -->").filter(|name| name.contains(char::is_whitespace) == false)
}

/// Finds the fragments and section markers of a document
///
/// Fence lines are compared trimmed. A begin line inside an open fragment drops the open one and
/// starts a new one; an end line without an open fragment is a problem and otherwise ignored.
pub(crate) fn parse(content: &str) -> Parts
{
    // CRLF is read as LF, so a part keeps its SHA when an editor changes the line endings.
    let content = content.replace("\r\n", "\n");
    let mut found = Parts::default();
    let mut open: Option<(&str, usize, String)> = None;

    for (index, line) in content.split_inclusive('\n').enumerate()
    {
        if let Some(key) = begin_key(line)
        {
            if let Some((previous, ..)) = open.replace((key, index, String::new()))
            {
                found.problems.push(PartProblem::Nested(previous.to_string()));
            }
        }
        else if line.trim() == FRAGMENT_END
        {
            match open.take()
            {
                | Some((key, ..)) if found.get(key).is_some() == true => found.problems.push(PartProblem::Duplicate(key.to_string())),
                | Some((key, begin, body)) =>
                {
                    let section = found.sections.last().map(|(name, _)| name.clone());
                    let sha = FileTracker::calculate_sha256_bytes(body.as_bytes());
                    found.parts.push(Part { key: key.to_string(), body, sha, section, begin, end: index });
                }
                | None => found.problems.push(PartProblem::StrayEnd(index + 1))
            }
        }
        else if let Some((_, _, body)) = open.as_mut()
        {
            body.push_str(line);
        }
        else if let Some(name) = section_name(line)
        {
            found.sections.push((name.to_string(), index));
        }
    }

    found.problems.extend(open.map(|(key, ..)| PartProblem::Unclosed(key.to_string())));
    found
}

/// The lowercase words of a Markdown heading line, without its `#` marks and punctuation; `None` for any other line
fn heading_words(line: &str) -> Option<Vec<String>>
{
    let text = line.trim().strip_prefix('#')?;
    Some(text.split(|c: char| c.is_alphanumeric() == false).filter(|word| word.is_empty() == false).map(str::to_lowercase).collect())
}

/// Changes to the lines of a [`Document`]: whole parts replaced or removed, new parts inserted
#[derive(Debug, Default)]
pub(crate) struct Edits
{
    /// First line to replace, mapped to the last replaced line and the replacement text
    replace: BTreeMap<usize, (usize, String)>,
    /// Line after which new parts go, in insertion order
    insert:  BTreeMap<usize, Vec<String>>
}

impl Edits
{
    /// Replaces a part, fences included, with `key`'s fenced `body`
    pub(crate) fn refresh(&mut self, part: &Part, body: &str)
    {
        self.replace.insert(part.begin, (part.end, format!("{}\n", fence(&part.key, body))));
    }

    /// Fences the unfenced lines `first..=last` under `key`
    pub(crate) fn register(&mut self, key: &str, (first, last): (usize, usize), body: &str)
    {
        self.replace.insert(first, (last, format!("{}\n", fence(key, body))));
    }

    /// Removes a part, together with the blank line above it when there is one
    pub(crate) fn remove(&mut self, part: &Part, document: &Document)
    {
        let first = part.begin.checked_sub(1).filter(|above| document.lines[*above].trim().is_empty() == true).unwrap_or(part.begin);
        self.replace.insert(first, (part.end, String::new()));
    }

    /// Drops the begin and end lines of a part, keeping its body as plain text
    pub(crate) fn unfence(&mut self, part: &Part)
    {
        self.replace.insert(part.begin, (part.end, part.body.clone()));
    }

    /// Inserts `key`'s fenced `body` after `line`, separated by a blank line
    pub(crate) fn insert(&mut self, line: usize, key: &str, body: &str)
    {
        self.insert.entry(line).or_default().push(fence(key, body));
    }

    /// True when nothing changes
    pub(crate) fn is_empty(&self) -> bool
    {
        self.replace.is_empty() == true && self.insert.is_empty() == true
    }
}

/// A document split into lines for editing its parts
#[derive(Debug)]
pub(crate) struct Document
{
    /// The lines with LF endings; the last one may have none
    lines:     Vec<String>,
    /// The document used CRLF line endings, which rendering restores
    crlf:      bool,
    pub parts: Parts
}

impl Document
{
    /// Splits `content` into lines and finds its parts
    pub(crate) fn new(content: &str) -> Self
    {
        let text = content.replace("\r\n", "\n");
        Self { lines: text.split_inclusive('\n').map(str::to_string).collect(), crlf: content.contains("\r\n"), parts: parse(&text) }
    }

    /// True when `line` lies inside a part, fences included
    fn in_part(&self, line: usize) -> bool
    {
        self.parts.parts.iter().any(|part| part.begin <= line && line <= part.end)
    }

    /// The first run of lines outside every part that equals the trimmed `body`, as (first, last) line
    pub(crate) fn find_unfenced(&self, body: &str) -> Option<(usize, usize)>
    {
        let wanted: Vec<&str> = body.trim().lines().collect();
        let count = wanted.len().max(1);
        (0..self.lines.len().saturating_sub(count - 1)).map(|first| (first, first + count - 1)).find(|&(first, last)| {
            (first..=last).all(|line| self.in_part(line) == false) == true && self.lines[first..=last].iter().map(|line| line.trim_end_matches('\n')).eq(wanted.iter().copied()) == true
        })
    }

    /// True when a heading outside every part starts with the words of the first Markdown heading of `body`
    ///
    /// Users extend headings (`## Commit Protocol` becomes `## Commit Protocol (CRITICAL)`), so a
    /// heading counts as the fragment's when its words begin with the fragment heading's words;
    /// level, case, emphasis and punctuation do not matter, and `GitHub` is no copy of `Git`.
    pub(crate) fn has_unfenced_heading(&self, body: &str) -> bool
    {
        let wanted = body.lines().find_map(heading_words).filter(|words| words.is_empty() == false);
        wanted.is_some_and(|wanted| {
            self.lines.iter().enumerate().any(|(line, text)| self.in_part(line) == false && heading_words(text).is_some_and(|words| words.starts_with(&wanted)) == true)
        })
    }

    /// Line a new part of `section` goes after: the last part of that section that is kept, else the section marker
    pub(crate) fn anchor(&self, section: &str, removed: &dyn Fn(&Part) -> bool) -> Option<usize>
    {
        let last_part = self.parts.parts.iter().filter(|part| part.section.as_deref() == Some(section) && removed(part) == false).map(|part| part.end).last();
        last_part.or_else(|| self.parts.sections.iter().find(|(name, _)| name == section).map(|&(_, line)| line))
    }

    /// The document with `edits` applied, in its original line endings
    pub(crate) fn render(&self, edits: &Edits) -> String
    {
        let mut out = String::new();
        let mut line = 0;
        while line < self.lines.len()
        {
            let last = match edits.replace.get(&line)
            {
                | Some((last, text)) =>
                {
                    out.push_str(text);
                    *last
                }
                | None =>
                {
                    out.push_str(&self.lines[line]);
                    line
                }
            };
            for text in edits.insert.get(&last).into_iter().flatten()
            {
                if out.ends_with('\n') == false
                {
                    out.push('\n');
                }
                out.push_str(&format!("\n{}\n", text));
            }
            line = last + 1;
        }
        if self.crlf == true
        {
            out.replace('\n', "\r\n")
        }
        else
        {
            out
        }
    }
}

#[cfg(test)] mod tests;
