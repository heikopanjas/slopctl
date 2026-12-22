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
    // An exact unfenced copy only gets its fence lines, so it shows no change.
    let content = "<!-- {integration} -->\n\n## Git\nMy own git rules.\n\n## Rules\nBe kind.\n";
    fs::write(&target, content)?;
    let fragments =
        [fragment("integration", "git.md", "## Git\nUse git."), fragment("mission", "mission", "## Mission\nShip it."), fragment("integration", "rules.md", "## Rules\nBe kind.")];
    let plan = MainPlan::Sync(plan_sync(content, &BTreeMap::new(), &fragments, true, false));

    let changes = main_changes(&plan, &target, &fragments, dir.path())?;
    assert_eq!(changes, vec![
        Change {
            target:     target.clone(),
            label:      "AGENTS.md (section 'git.md', a copy without fence lines is in the file)".to_string(),
            current:    String::new(),
            template:   "## Git\nUse git.\n".to_string(),
            resolution: Resolution::Skip("a copy without fence lines is in the file; delete it or put the fence lines around it")
        },
        Change {
            target:     target.clone(),
            label:      "AGENTS.md (section 'mission', the file has no marker for its section)".to_string(),
            current:    String::new(),
            template:   "## Mission\nShip it.\n".to_string(),
            resolution: Resolution::Skip("the file has no marker for its section")
        }
    ]);
    assert_eq!(main_changes(&MainPlan::UpToDate, &target, &fragments, dir.path())?, Vec::new());
    Ok(())
}

#[test]
fn test_unified_writes_a_plain_diff_from_workspace_to_template()
{
    let change = Change {
        target:     PathBuf::from("a.md"),
        label:      "a.md".to_string(),
        current:    "one\ntwo\n".to_string(),
        template:   "one\nthree\n".to_string(),
        resolution: Resolution::Skip(UPDATE_TAKES_IT)
    };
    assert_eq!(unified(&change), "--- a/a.md\n+++ b/a.md\n@@ -1,2 +1,2 @@\n one\n-two\n+three\n");
}

#[test]
fn test_main_changes_record_reviewed_sections_and_unfence_dropped_ones() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let target = dir.path().join("AGENTS.md");
    let fenced = |key: &str, body: &str| parts::fence(key, body);
    let content = format!("<!-- {{languages}} -->\n\n{}\n\n{}\n", fenced("edited.md", "## Edited\nMine."), fenced("dropped.md", "## Dropped\nMine too."));
    fs::write(&target, &content)?;
    let fragments = [fragment("languages", "edited.md", "## Edited\nNew text."), fragment("languages", "deleted.md", "## Deleted\nNew text.")];
    let old = parts::body_sha("## Old\ntext");
    let recorded = BTreeMap::from([("edited.md".to_string(), old.clone()), ("dropped.md".to_string(), old.clone()), ("deleted.md".to_string(), old)]);
    let plan = MainPlan::Sync(plan_sync(&content, &recorded, &fragments, false, false));

    let resolutions: Vec<(String, Resolution)> = main_changes(&plan, &target, &fragments, dir.path())?.into_iter().map(|change| (change.label, change.resolution)).collect();
    assert_eq!(resolutions, vec![
        ("AGENTS.md (section 'edited.md')".to_string(), Resolution::Part("edited.md".to_string(), parts::body_sha("## Edited\nNew text."))),
        ("AGENTS.md (section 'deleted.md')".to_string(), Resolution::Part("deleted.md".to_string(), parts::body_sha("## Deleted\nNew text."))),
        ("AGENTS.md (section 'dropped.md')".to_string(), Resolution::Unfence("dropped.md".to_string()))
    ]);

    // Once the template is recorded, an edit and a deletion have nothing new to show.
    let reviewed = BTreeMap::from([("edited.md".to_string(), parts::body_sha("## Edited\nNew text.")), ("deleted.md".to_string(), parts::body_sha("## Deleted\nNew text."))]);
    let quiet = MainPlan::Sync(plan_sync(&content, &reviewed, &fragments, false, false));
    let labels: Vec<String> = main_changes(&quiet, &target, &fragments, dir.path())?.into_iter().map(|change| change.label).collect();
    assert_eq!(labels, vec!["AGENTS.md (section 'dropped.md')".to_string()], "a dropped section is always a template change");

    // An unedited section the template changed is the update's to take.
    let unedited = BTreeMap::from([("edited.md".to_string(), parts::body_sha("## Edited\nMine."))]);
    let refresh = MainPlan::Sync(plan_sync(&content, &unedited, &fragments[..1], false, false));
    assert_eq!(main_changes(&refresh, &target, &fragments, dir.path())?[0].resolution, Resolution::Skip(UPDATE_TAKES_IT));
    Ok(())
}
