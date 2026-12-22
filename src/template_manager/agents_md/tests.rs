use super::*;
use crate::test_support::{capturing_ui, strip_ansi};

fn skips(sync: &PartSync) -> Vec<String>
{
    sync_skips(sync, Path::new("/ws/AGENTS.md"), Path::new("/ws")).iter().map(|line| strip_ansi(line)).collect()
}

fn fragment(category: &str, key: &str, text: &str) -> MainFragment
{
    MainFragment { category: category.to_string(), key: key.to_string(), text: text.to_string() }
}

/// An AGENTS.md as `init` writes it for `fragments`, plus the parts it records
fn installed(fragments: &[MainFragment], notes: &str) -> (String, BTreeMap<String, String>)
{
    let mut content = String::new();
    for section in ["languages", "integration"]
    {
        content.push_str(&format!("<!-- {{{}}} -->\n", section));
        for fragment in fragments.iter().filter(|fragment| fragment.category == section)
        {
            content.push_str(&format!("\n{}\n", parts::fence(&fragment.key, &fragment.text)));
        }
        content.push('\n');
    }
    content.push_str(notes);
    let recorded = parts::parse(&content).shas();
    (content, recorded)
}

fn actions(sync: &PartSync) -> Vec<(&str, PartAction)>
{
    sync.actions.iter().map(|(key, action)| (key.as_str(), *action)).collect()
}

#[test]
fn test_plan_sync_refreshes_inserts_and_removes_parts_and_keeps_the_users_text()
{
    let old = [fragment("languages", "rpp.md", "## Rust++\nold"), fragment("integration", "dropped.md", "## Dropped")];
    let (content, recorded) = installed(&old, "My notes.\n");
    let catalog = [fragment("languages", "rpp.md", "## Rust++\nnew"), fragment("integration", "git.md", "## Git")];

    let sync = plan_sync(&content, &recorded, &catalog, false, false);
    assert_eq!(actions(&sync), vec![("rpp.md", PartAction::Refresh), ("git.md", PartAction::Insert), ("dropped.md", PartAction::Remove)]);
    let written = sync.content.clone().expect("the file changes");
    assert_eq!(
        written,
        "<!-- {languages} -->\n\n<!-- {fragment rpp.md} -->\n## Rust++\nnew\n<!-- {/fragment} -->\n\n<!-- {integration} -->\n\n<!-- {fragment git.md} -->\n## Git\n<!-- {/fragment} \
         -->\n\nMy notes.\n"
    );
    assert_eq!(sync.parts, parts::parse(&written).shas(), "the record matches what was written");
    assert!(sync.changes(&recorded) == true);
}

#[test]
fn test_plan_sync_keeps_edited_and_deleted_parts_unless_forced()
{
    let old = [fragment("languages", "rpp.md", "## Rust++\nold"), fragment("languages", "gone.md", "## Gone"), fragment("integration", "git.md", "## Git")];
    let (content, recorded) = installed(&old, "");
    let edited = content.replace("## Rust++\nold", "## Rust++\nmine").replace("## Gone", "## Gone, mine");
    let deleted = edited.replace(&format!("\n{}\n", parts::fence("git.md", "## Git")), "");
    let catalog = [fragment("languages", "rpp.md", "## Rust++\nnew"), fragment("integration", "git.md", "## Git\nnew")];

    let kept = plan_sync(&deleted, &recorded, &catalog, false, false);
    assert_eq!(actions(&kept), vec![("rpp.md", PartAction::KeepEdited), ("git.md", PartAction::LeaveDeleted), ("gone.md", PartAction::KeepEdited)]);
    assert_eq!(kept.content, None);
    assert!(kept.changes(&recorded) == false);
    assert_eq!(skips(&kept), vec![
        "AGENTS.md: section 'rpp.md' (skipped - you edited it; 'slopctl diff' shows the template, --force replaces or removes it)".to_string(),
        "AGENTS.md: section 'git.md' (skipped - you removed it; --force restores it)".to_string(),
        "AGENTS.md: section 'gone.md' (skipped - you edited it; 'slopctl diff' shows the template, --force replaces or removes it)".to_string()
    ]);

    let forced = plan_sync(&deleted, &recorded, &catalog, true, false);
    assert_eq!(actions(&forced), vec![("rpp.md", PartAction::Refresh), ("git.md", PartAction::Insert), ("gone.md", PartAction::Remove)]);
    let written = forced.content.expect("forced changes write the file");
    assert!(written.contains("## Rust++\nnew") == true && written.contains("## Git") == true && written.contains("Gone") == false, "{written}");
}

#[test]
fn test_plan_sync_keeps_edits_and_deletions_quietly_while_their_template_is_unchanged()
{
    let old = [fragment("languages", "rpp.md", "## Rust++\n[Describe it]"), fragment("integration", "git.md", "## Git")];
    let (content, recorded) = installed(&old, "");
    // Placeholders filled in, one section deleted; the catalog still ships what slopctl wrote.
    let edited = content.replace("[Describe it]", "A language.").replace(&format!("\n{}\n", parts::fence("git.md", "## Git")), "");

    let quiet = plan_sync(&edited, &recorded, &old, false, false);
    assert_eq!(actions(&quiet), Vec::new(), "no report and nothing to diff");
    assert_eq!((quiet.content, quiet.parts), (None, recorded.clone()));

    let forced = plan_sync(&edited, &recorded, &old, true, false);
    assert_eq!(actions(&forced), vec![("rpp.md", PartAction::Refresh), ("git.md", PartAction::Insert)], "--force still takes the template");

    // A template change brings both back.
    let changed = [fragment("languages", "rpp.md", "## Rust++\n[Describe it]\n[License]"), fragment("integration", "git.md", "## Git\nnew")];
    assert_eq!(actions(&plan_sync(&edited, &recorded, &changed, false, false)), vec![("rpp.md", PartAction::KeepEdited), ("git.md", PartAction::LeaveDeleted)]);
}

#[test]
fn test_plan_sync_registers_unfenced_copies_and_keeps_unfenced_variants()
{
    let content = "<!-- {languages} -->\n\n## Rust++\nUse it.\n\n<!-- {integration} -->\n\n## Git\nMy own git rules.\n";
    let catalog = [fragment("languages", "rpp.md", "## Rust++\nUse it."), fragment("integration", "git.md", "## Git\nUse git.")];

    let sync = plan_sync(content, &BTreeMap::new(), &catalog, true, false);
    assert_eq!(actions(&sync), vec![("rpp.md", PartAction::Register), ("git.md", PartAction::KeepUnfenced)], "--force never replaces an unfenced copy");
    let written = sync.content.clone().expect("registration fences the copy");
    assert!(written.contains(&parts::fence("rpp.md", "## Rust++\nUse it.")) == true && written.contains("My own git rules.") == true, "{written}");
    assert_eq!(sync.parts.keys().collect::<Vec<_>>(), ["rpp.md"]);
    assert_eq!(skips(&sync), vec![
        "AGENTS.md: section 'git.md' (skipped - a copy without fence lines is in the file; 'slopctl diff' shows the template, delete the copy or put the fence lines around it)"
            .to_string()
    ]);
}

#[test]
fn test_plan_sync_resyncs_forgets_and_reports_missing_sections()
{
    let (content, mut recorded) = installed(&[fragment("languages", "rpp.md", "## Rust++\nnew")], "");
    // The record is stale (an older slopctl, or an edit back to the template), and one key is gone everywhere.
    recorded.insert("rpp.md".to_string(), "stale".to_string());
    recorded.insert("old.md".to_string(), "sha".to_string());
    let catalog = [fragment("languages", "rpp.md", "## Rust++\nnew"), fragment("mission", "mission", "## Mission")];

    let sync = plan_sync(&content, &recorded, &catalog, false, false);
    assert_eq!(actions(&sync), vec![("mission", PartAction::Insert)], "resyncs and forgets are silent");
    assert_eq!(sync.content, None);
    assert_eq!(sync.no_section, vec![("mission".to_string(), "mission".to_string())]);
    assert_eq!(sync.parts, BTreeMap::from([("rpp.md".to_string(), parts::body_sha("## Rust++\nnew"))]));
    assert!(sync.changes(&recorded) == true, "only the record changes");
    assert_eq!(skips(&sync), vec!["AGENTS.md: section 'mission' (skipped - the file has no <!-- {mission} --> marker for it)".to_string()]);
}

#[test]
fn test_plan_sync_in_removal_mode_only_removes_dropped_parts()
{
    let old = [fragment("languages", "rpp.md", "## Rust++\nold"), fragment("languages", "cpp.md", "## CppScript")];
    let (content, recorded) = installed(&old, "");
    let remaining = [fragment("languages", "rpp.md", "## Rust++\nnew"), fragment("integration", "git.md", "## Git")];

    let sync = plan_sync(&content, &recorded, &remaining, false, true);
    assert_eq!(actions(&sync), vec![("cpp.md", PartAction::Remove)], "parts still provided are left for update");
    assert!(sync.content.expect("the dropped part goes").contains("## Rust++\nold") == true);
}

#[test]
fn test_plan_sync_leaves_a_file_with_broken_fences_alone()
{
    let content = "<!-- {languages} -->\n<!-- {fragment rpp.md} -->\nno end\n";
    let recorded = BTreeMap::from([("rpp.md".to_string(), "sha".to_string())]);
    let sync = plan_sync(content, &recorded, &[fragment("languages", "rpp.md", "## Rust++")], true, false);
    assert!(sync.broken == true && sync.content.is_none() == true && sync.actions.is_empty() == true);
    assert_eq!(sync.parts, recorded);
    assert_eq!(skips(&sync), vec!["AGENTS.md (skipped - broken fragment fences; 'slopctl doctor' names them)".to_string()]);
}

#[test]
fn test_report_main_names_each_change_done_or_planned()
{
    let (content, recorded) = installed(&[fragment("languages", "rpp.md", "## Rust++\nold"), fragment("languages", "gone.md", "## Gone")], "");
    let content = format!("{content}## Git\nUse git.\n");
    let catalog = [fragment("languages", "rpp.md", "## Rust++\nnew"), fragment("languages", "new.md", "## New"), fragment("integration", "git.md", "## Git\nUse git.")];
    let sync = MainPlan::Sync(plan_sync(&content, &recorded, &catalog, false, false));
    let dir = tempfile::TempDir::new().expect("temp dir");
    let target = dir.path().join("AGENTS.md");

    let (ui, captured) = capturing_ui();
    report_main(&ui, &sync, &target, dir.path(), false);
    report_main(&ui, &sync, &target, dir.path(), true);
    report_main(&ui, &MainPlan::Write(String::new()), &target, dir.path(), true);
    report_main(&ui, &MainPlan::Write(String::new()), &target, dir.path(), false);
    report_main(&ui, &MainPlan::UpToDate, &target, dir.path(), false);
    std::fs::write(&target, "").expect("write");
    report_main(&ui, &MainPlan::Write(String::new()), &target, dir.path(), true);
    report_main(&ui, &MainPlan::Skip(MainSkip::Symlink), &target, dir.path(), false);
    assert_eq!(
        captured.out.text(),
        "  ● AGENTS.md: section 'rpp.md' refreshed
  ● AGENTS.md: section 'new.md' added
  ✓ AGENTS.md: section 'git.md' now tracked
  ● AGENTS.md: section 'gone.md' removed
  ● AGENTS.md: section 'rpp.md' would be refreshed
  ● AGENTS.md: section 'new.md' would be added
  ✓ AGENTS.md: section 'git.md' would be tracked
  ● AGENTS.md: section 'gone.md' would be removed
  ● AGENTS.md (would be created)
  ✓ AGENTS.md
  ● AGENTS.md (would be regenerated)
"
    );
}

#[test]
fn test_main_plan_changes_only_when_it_writes_or_records()
{
    let recorded = BTreeMap::new();
    assert!(MainPlan::UpToDate.changes(&recorded) == false);
    assert!(MainPlan::Skip(MainSkip::Untracked).changes(&recorded) == false);
    assert!(MainPlan::Write(String::new()).changes(&recorded) == true);
    let line = |skip: MainSkip| strip_ansi(&skip.line(Path::new("/ws/AGENTS.md"), Path::new("/ws")));
    assert_eq!(line(MainSkip::Untracked), "AGENTS.md (skipped - not installed by slopctl, so slopctl leaves it alone; 'slopctl init --force' replaces it with a fresh assembly)");
    assert_eq!(line(MainSkip::Symlink), "AGENTS.md (skipped - a symbolic link; slopctl never writes through it)");
    assert_eq!(line(MainSkip::Changelog), "AGENTS.md (skipped - it holds a changelog marker, so slopctl leaves it alone)");
    assert!(MainPlan::Sync(PartSync::default()).changes(&recorded) == false);
}
