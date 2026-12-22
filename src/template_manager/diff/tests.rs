use std::collections::BTreeMap;

use super::*;
use crate::template_manager::agents_md::plan_sync;

fn fragment(category: &str, key: &str, text: &str) -> MainFragment
{
    MainFragment { category: category.to_string(), key: key.to_string(), text: text.to_string() }
}

#[test]
fn test_main_changes_name_unfenced_copies_and_missing_sections() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let target = dir.path().join("AGENTS.md");
    let content = "<!-- {integration} -->\n\n## Git\nMy own git rules.\n";
    fs::write(&target, content)?;
    let fragments = [fragment("integration", "git.md", "## Git\nUse git."), fragment("mission", "mission", "## Mission\nShip it.")];
    let plan = MainPlan::Sync(plan_sync(content, &BTreeMap::new(), &fragments, true, false));

    let changes = main_changes(&plan, &target, &fragments, dir.path())?;
    assert_eq!(changes, vec![
        Change {
            label:    "AGENTS.md (section 'git.md', a copy without fence lines is in the file)".to_string(),
            current:  String::new(),
            template: "## Git\nUse git.\n".to_string()
        },
        Change {
            label:    "AGENTS.md (section 'mission', the file has no marker for its section)".to_string(),
            current:  String::new(),
            template: "## Mission\nShip it.\n".to_string()
        }
    ]);
    assert_eq!(main_changes(&MainPlan::UpToDate, &target, &fragments, dir.path())?, Vec::new());
    Ok(())
}

#[test]
fn test_unified_writes_a_plain_diff_from_workspace_to_template()
{
    let change = Change { label: "a.md".to_string(), current: "one\ntwo\n".to_string(), template: "one\nthree\n".to_string() };
    assert_eq!(unified(&change), "--- a/a.md\n+++ b/a.md\n@@ -1,2 +1,2 @@\n one\n-two\n+three\n");
}
