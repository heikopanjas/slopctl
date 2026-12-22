use super::*;

fn sha(text: &str) -> String
{
    FileTracker::calculate_sha256_bytes(text.as_bytes())
}

fn part(key: &str, body: &str, section: Option<&str>, begin: usize, end: usize) -> Part
{
    Part { key: key.to_string(), body: body.to_string(), sha: sha(body), section: section.map(str::to_string), begin, end }
}

#[test]
fn test_fence_wraps_the_trimmed_body_and_parse_reads_it_back()
{
    let fenced = fence("languages/rpp-hint.md", "\n## Rust++\n\nUse the skill.\n\n");
    assert_eq!(fenced, "<!-- {fragment languages/rpp-hint.md} -->\n## Rust++\n\nUse the skill.\n<!-- {/fragment} -->");

    let document = format!("# Title\n\n<!-- {{languages}} -->\n\n{}\n\nUser text.\n", fenced);
    let parts = parse(&document);
    assert_eq!(parts.problems, Vec::new());
    assert_eq!(parts.sections, vec![("languages".to_string(), 2)]);
    assert_eq!(parts.parts, vec![part("languages/rpp-hint.md", "## Rust++\n\nUse the skill.\n", Some("languages"), 4, 8)]);
    assert_eq!(parts.parts[0].sha, body_sha("\n## Rust++\n\nUse the skill.\n\n"), "body_sha hashes what fence writes");
    assert_eq!(parts.shas(), BTreeMap::from([("languages/rpp-hint.md".to_string(), sha("## Rust++\n\nUse the skill.\n"))]));
}

#[test]
fn test_parse_reads_crlf_and_indented_fences_like_lf()
{
    let lf = parse("<!-- {fragment a} -->\nbody\n<!-- {/fragment} -->\n");
    let crlf = parse("  <!-- {fragment a} -->\r\nbody\r\n<!-- {/fragment} -->  \r\n");
    assert_eq!(crlf, lf);
    assert_eq!(lf.parts[0].sha, sha("body\n"));
    assert_eq!(lf.parts[0].section, None, "a part above every section marker belongs to none");
}

#[test]
fn test_parse_keeps_an_empty_fragment_and_ignores_lines_that_only_look_like_fences()
{
    let parts = parse("<!-- {fragment } -->\n<!-- {fragment empty} -->\n<!-- {/fragment} -->\n<!-- {languages} -->\n<!-- { } -->\n<!-- {a b} -->\n");
    assert_eq!(parts.parts, vec![part("empty", "", None, 1, 2)]);
    assert_eq!(parts.sections, vec![("languages".to_string(), 3)], "only a one-word name is a section marker");
    assert_eq!(parts.problems, Vec::new(), "a begin line without a key is plain text");
}

#[test]
fn test_parse_reports_every_broken_fence()
{
    let document = "\
<!-- {/fragment} -->
<!-- {fragment first} -->
one
<!-- {fragment second} -->
two
<!-- {/fragment} -->
<!-- {fragment second} -->
again
<!-- {/fragment} -->
<!-- {fragment last} -->
never closed
";
    let parts = parse(document);
    assert_eq!(parts.parts, vec![part("second", "two\n", None, 3, 5)], "the first of two same keys counts");
    assert_eq!(parts.problems, vec![
        PartProblem::StrayEnd(1),
        PartProblem::Nested("first".to_string()),
        PartProblem::Duplicate("second".to_string()),
        PartProblem::Unclosed("last".to_string())
    ]);
}

#[test]
fn test_part_problems_describe_themselves()
{
    assert_eq!(PartProblem::Unclosed("a".to_string()).describe(), "fragment 'a' is not closed by '<!-- {/fragment} -->'");
    assert_eq!(PartProblem::Nested("a".to_string()).describe(), "a fragment starts inside fragment 'a', which is not closed");
    assert_eq!(PartProblem::StrayEnd(3).describe(), "line 3 closes a fragment that was never opened");
    assert_eq!(PartProblem::Duplicate("a".to_string()).describe(), "fragment 'a' appears more than once; only the first counts");
}

/// A document with two sections: `languages` with parts `a` and `b`, `integration` with none
const DOCUMENT: &str = "\
# Title

<!-- {languages} -->

<!-- {fragment a} -->
## A
<!-- {/fragment} -->

<!-- {fragment b} -->
## B
<!-- {/fragment} -->

My own notes.

<!-- {integration} -->

## Git Workflow
Use git.
";

#[test]
fn test_document_finds_unfenced_text_and_headings_outside_parts()
{
    let document = Document::new(DOCUMENT);
    assert_eq!(document.find_unfenced("\n## Git Workflow\nUse git.\n"), Some((16, 17)));
    assert_eq!(document.find_unfenced("## A"), None, "text inside a part is not unfenced");
    assert_eq!(document.find_unfenced("## Git Workflow\nUse svn."), None);
    assert_eq!(document.find_unfenced(""), None, "an empty body matches nothing");
    assert!(document.has_unfenced_heading("intro\n## Git Workflow\nUse svn.") == true);
    assert!(document.has_unfenced_heading("## A\nother") == false, "a heading inside a part does not count");
    assert!(document.has_unfenced_heading("no heading") == false);
}

#[test]
fn test_has_unfenced_heading_matches_extended_headings_by_their_leading_words()
{
    let document = Document::new("## **Commit Protocol (CRITICAL)**\n### semantic-versioning protocol\n## GitHub Actions\n#\n");
    assert!(document.has_unfenced_heading("## Commit Protocol\nAsk first.") == true, "an extended heading is the same section");
    assert!(document.has_unfenced_heading("# Semantic Versioning") == true, "level, case and punctuation do not matter");
    assert!(document.has_unfenced_heading("## Git\nUse git.") == false, "GitHub is no copy of Git");
    assert!(document.has_unfenced_heading("## Commit Protocol Details") == false, "the file heading must start with every word");
    assert!(document.has_unfenced_heading("##\n## Commit Protocol") == false, "an empty first heading matches nothing");
}

#[test]
fn test_document_anchors_new_parts_after_the_last_kept_part_of_their_section()
{
    let document = Document::new(DOCUMENT);
    assert_eq!(document.anchor("languages", &|_| false), Some(10), "after part b");
    assert_eq!(document.anchor("languages", &|part| part.key == "b"), Some(6), "after part a when b goes");
    assert_eq!(document.anchor("languages", &|_| true), Some(2), "after the marker when every part goes");
    assert_eq!(document.anchor("integration", &|_| false), Some(14));
    assert_eq!(document.anchor("mission", &|_| false), None, "no marker, no anchor");
}

#[test]
fn test_document_renders_edits_and_leaves_every_other_line_alone()
{
    let document = Document::new(DOCUMENT);
    let mut edits = Edits::default();
    assert!(edits.is_empty() == true);
    assert_eq!(document.render(&edits), DOCUMENT, "no edits, no change");

    let a = document.parts.get("a").expect("part a");
    let b = document.parts.get("b").expect("part b");
    edits.refresh(a, "## A\nnew");
    edits.insert(a.end, "c", "## C");
    edits.remove(b, &document);
    edits.register("git", document.find_unfenced("## Git Workflow\nUse git.").expect("unfenced"), "## Git Workflow\nUse git.");
    edits.insert(14, "d", "## D");
    assert!(edits.is_empty() == false);

    assert_eq!(
        document.render(&edits),
        "\
# Title

<!-- {languages} -->

<!-- {fragment a} -->
## A
new
<!-- {/fragment} -->

<!-- {fragment c} -->
## C
<!-- {/fragment} -->

My own notes.

<!-- {integration} -->

<!-- {fragment d} -->
## D
<!-- {/fragment} -->

<!-- {fragment git} -->
## Git Workflow
Use git.
<!-- {/fragment} -->
"
    );
}

#[test]
fn test_document_keeps_crlf_and_ends_an_unterminated_last_line_before_an_insert()
{
    let document = Document::new("<!-- {languages} -->\r\n\r\nMine\r\n");
    let mut edits = Edits::default();
    edits.insert(0, "a", "## A");
    assert_eq!(document.render(&edits), "<!-- {languages} -->\r\n\r\n<!-- {fragment a} -->\r\n## A\r\n<!-- {/fragment} -->\r\n\r\nMine\r\n");

    let document = Document::new("<!-- {languages} -->");
    let mut edits = Edits::default();
    edits.insert(0, "a", "## A");
    assert_eq!(document.render(&edits), "<!-- {languages} -->\n\n<!-- {fragment a} -->\n## A\n<!-- {/fragment} -->\n");
}

#[test]
fn test_document_removes_a_part_without_a_blank_line_above()
{
    let document = Document::new("<!-- {fragment a} -->\nA\n<!-- {/fragment} -->\nrest\n");
    let mut edits = Edits::default();
    edits.remove(document.parts.get("a").expect("part a"), &document);
    assert_eq!(document.render(&edits), "rest\n");
}
