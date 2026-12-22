use super::*;

fn sha(text: &str) -> String
{
    FileTracker::calculate_sha256_bytes(text.as_bytes())
}

#[test]
fn test_fence_wraps_the_trimmed_body_and_parse_reads_it_back()
{
    let fenced = fence("languages/rpp-hint.md", "\n## Rust++\n\nUse the skill.\n\n");
    assert_eq!(fenced, "<!-- {fragment languages/rpp-hint.md} -->\n## Rust++\n\nUse the skill.\n<!-- {/fragment} -->");

    let document = format!("# Title\n\n<!-- {{languages}} -->\n\n{}\n\nUser text.\n", fenced);
    let parts = parse(&document);
    assert_eq!(parts.problems, Vec::new());
    assert_eq!(parts.parts, vec![Part { key: "languages/rpp-hint.md".to_string(), sha: sha("## Rust++\n\nUse the skill.\n") }]);
    assert_eq!(parts.shas(), BTreeMap::from([("languages/rpp-hint.md".to_string(), sha("## Rust++\n\nUse the skill.\n"))]));
}

#[test]
fn test_parse_reads_crlf_and_indented_fences_like_lf()
{
    let lf = parse("<!-- {fragment a} -->\nbody\n<!-- {/fragment} -->\n");
    let crlf = parse("  <!-- {fragment a} -->\r\nbody\r\n<!-- {/fragment} -->  \r\n");
    assert_eq!(crlf, lf);
    assert_eq!(lf.parts[0].sha, sha("body\n"));
}

#[test]
fn test_parse_keeps_an_empty_fragment_and_ignores_lines_that_only_look_like_fences()
{
    let parts = parse("<!-- {fragment } -->\n<!-- {fragment empty} -->\n<!-- {/fragment} -->\n<!-- {languages} -->\n");
    assert_eq!(parts.parts, vec![Part { key: "empty".to_string(), sha: sha("") }]);
    assert_eq!(parts.problems, Vec::new(), "a begin line without a key and a section marker are plain text");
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
    assert_eq!(parts.parts, vec![Part { key: "second".to_string(), sha: sha("two\n") }], "the first of two same keys counts");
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
