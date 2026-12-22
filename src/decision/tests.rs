use std::collections::HashMap;

use super::*;
use crate::file_tracker::FileStatus::{Deleted, Modified, NotTracked, Unmodified};

const ANY: Option<bool> = None;
const YES: Option<bool> = Some(true);
const NO: Option<bool> = Some(false);

/// One table row: status, then `current`, `identical`, `adds_new_owners` and `force` (`None` means both), then the expected result
type Row<T> = (FileStatus, Option<bool>, Option<bool>, Option<bool>, Option<bool>, T);

/// One expanded combination: status, `current`, `identical`, `adds_new_owners`, `force`
type Combination = (FileStatus, bool, bool, bool, bool);

/// Every tracker status a file at an existing target can have
const STATUSES: [FileStatus; 4] = [NotTracked, Unmodified, Modified, Deleted];

/// The values a table cell stands for: `None` means both
fn values(cell: Option<bool>) -> Vec<bool>
{
    cell.map_or_else(|| vec![false, true], |value| vec![value])
}

/// Expands rows of `(status, current, identical, adds_new_owners, force, expected)` into every combination
/// and checks that the rows cover each combination of status and flags exactly once
fn expand<T: Copy>(rows: &[Row<T>]) -> HashMap<Combination, T>
{
    let mut table = HashMap::new();
    for &(status, current, identical, adds_new_owners, force, expected) in rows
    {
        for current in values(current)
        {
            for identical in values(identical)
            {
                for adds in values(adds_new_owners)
                {
                    for force in values(force)
                    {
                        assert!(table.insert((status, current, identical, adds, force), expected).is_none() == true, "rows overlap at {:?}", (status, current, identical, adds, force));
                    }
                }
            }
        }
    }
    assert_eq!(table.len(), STATUSES.len() * 16, "the rows must cover every status and flag combination");
    table
}

fn file(status: FileStatus, current: bool, identical: bool, adds_new_owners: bool) -> TargetState
{
    TargetState::File(FileFacts { status, current, identical, adds_new_owners })
}

#[test]
fn test_plan_install_covers_every_status_and_flag()
{
    use PlannedFileActionKind::{Copy, RefreshTracker, SkipModified};
    let rows: &[Row<std::result::Result<PlannedFileActionKind, InstallConflict>>] = &[
        // (status, current, identical, adds_new_owners, force) -> decision
        (NotTracked, ANY, YES, ANY, ANY, Ok(RefreshTracker)),
        // Regression (SPEC-41): init --force refused untracked files that update --force replaces.
        (NotTracked, ANY, NO, ANY, YES, Ok(Copy)),
        (NotTracked, ANY, NO, ANY, NO, Err(InstallConflict::Untracked)),
        (Unmodified, YES, ANY, ANY, ANY, Ok(RefreshTracker)),
        (Unmodified, NO, ANY, YES, ANY, Err(InstallConflict::OwnedElsewhere)),
        (Unmodified, NO, ANY, NO, ANY, Ok(Copy)),
        // A modified file is kept, its new owners recorded (decision with user, v27.0.0).
        (Modified, ANY, ANY, ANY, YES, Ok(Copy)),
        (Modified, ANY, ANY, ANY, NO, Ok(SkipModified)),
        (Deleted, ANY, ANY, ANY, ANY, Ok(Copy))
    ];
    for ((status, current, identical, adds, force), expected) in expand(rows)
    {
        assert_eq!(plan_install(&file(status, current, identical, adds), force, false), expected, "{:?}", (status, current, identical, adds, force));
    }
}

#[test]
fn test_plan_install_for_skills_never_conflicts_on_owners_or_untracked_copies()
{
    use PlannedFileActionKind::{Copy, RefreshTracker, SkipModified, SkipUntracked};
    // Skill owners only record who needs a copy (SPEC 10.2), so `adds_new_owners` never matters.
    let rows: &[Row<std::result::Result<PlannedFileActionKind, InstallConflict>>] = &[
        // (status, current, identical, adds_new_owners, force) -> decision
        (NotTracked, ANY, YES, ANY, ANY, Ok(RefreshTracker)),
        (NotTracked, ANY, NO, ANY, YES, Ok(Copy)),
        (NotTracked, ANY, NO, ANY, NO, Ok(SkipUntracked)),
        (Unmodified, YES, ANY, ANY, ANY, Ok(RefreshTracker)),
        (Unmodified, NO, ANY, ANY, ANY, Ok(Copy)),
        (Modified, ANY, ANY, ANY, YES, Ok(Copy)),
        (Modified, ANY, ANY, ANY, NO, Ok(SkipModified)),
        (Deleted, ANY, ANY, ANY, ANY, Ok(Copy))
    ];
    for ((status, current, identical, adds, force), expected) in expand(rows)
    {
        assert_eq!(plan_install(&file(status, current, identical, adds), force, true), expected, "{:?}", (status, current, identical, adds, force));
    }
}

#[test]
fn test_plan_install_handles_missing_directory_and_changelog_targets()
{
    for force in [false, true]
    {
        for skill in [false, true]
        {
            assert_eq!(plan_install(&TargetState::Missing, force, skill), Ok(PlannedFileActionKind::Copy));
            assert_eq!(plan_install(&TargetState::Directory, force, skill), Err(InstallConflict::Directory));
            assert_eq!(plan_install(&TargetState::Symlink, force, skill), Ok(PlannedFileActionKind::SkipSymlink), "--force never writes through a link");
            assert_eq!(plan_install(&TargetState::ChangelogProtected, force, skill), Ok(PlannedFileActionKind::SkipChangelog), "--force never overrides changelog protection");
        }
    }
}

#[test]
fn test_classify_refresh_covers_every_status_and_flag()
{
    use RefreshBucket::{Customized, Refresh, SkipModified, SkipUntracked, UpToDate};
    let rows: &[Row<RefreshBucket>] = &[
        // (status, current, identical, adds_new_owners, force) -> bucket; ownership and identity do not matter to update
        (Unmodified, YES, ANY, ANY, ANY, UpToDate),
        (Unmodified, NO, ANY, ANY, ANY, Refresh),
        (Modified, ANY, ANY, ANY, YES, Refresh),
        // An edit is reported only while the template changed since the recorded SHA.
        (Modified, YES, ANY, ANY, NO, Customized),
        (Modified, NO, ANY, ANY, NO, SkipModified),
        (NotTracked, ANY, ANY, ANY, YES, Refresh),
        (NotTracked, ANY, ANY, ANY, NO, SkipUntracked),
        (Deleted, ANY, ANY, ANY, ANY, Refresh)
    ];
    for ((status, current, identical, adds, force), expected) in expand(rows)
    {
        assert_eq!(classify_refresh(&file(status, current, identical, adds), force), Ok(expected), "{:?}", (status, current, force));
    }
}

#[test]
fn test_classify_refresh_handles_missing_directory_and_changelog_targets()
{
    for force in [false, true]
    {
        assert_eq!(classify_refresh(&TargetState::Missing, force), Ok(RefreshBucket::Refresh));
        assert_eq!(classify_refresh(&TargetState::Directory, force), Err(InstallConflict::Directory));
        assert_eq!(classify_refresh(&TargetState::Symlink, force), Ok(RefreshBucket::SkipSymlink), "--force never writes through a link");
        assert_eq!(classify_refresh(&TargetState::ChangelogProtected, force), Ok(RefreshBucket::SkipChangelog));
    }
}

#[test]
fn test_keeps_edit_names_the_actions_that_keep_the_users_text()
{
    use PartAction::{Forget, Insert, KeepCustomized, KeepEdited, KeepUnfenced, LeaveDeleted, Refresh, Register, Remove, Resync, StayDeleted, Unchanged};
    assert!([KeepEdited, KeepCustomized].iter().all(|action| action.keeps_edit() == true));
    let others = [Unchanged, Insert, Register, Refresh, Resync, Remove, Forget, LeaveDeleted, StayDeleted, KeepUnfenced];
    assert!(others.iter().all(|action| action.keeps_edit() == false));
}

#[test]
fn test_install_conflicts_name_the_target()
{
    let target = Path::new("/ws/.rpp.toml");
    for conflict in [InstallConflict::Directory, InstallConflict::Untracked, InstallConflict::OwnedElsewhere]
    {
        assert!(conflict.describe(target, &[]).starts_with("target '/ws/.rpp.toml' ") == true, "{:?}", conflict);
    }
    assert_eq!(
        InstallConflict::OwnedElsewhere.describe(target, &["language 'Rust++'".to_string()]),
        "target '/ws/.rpp.toml' is already installed for language 'Rust++' from a different template; both cannot own this file: fix the catalog, or remove it first"
    );
}

#[test]
fn test_inspect_target_reports_each_state() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let tracker = FileTracker::new(dir.path(), crate::test_support::fixed_now)?;
    let provenance = Provenance::new("Rust++", crate::file_tracker::AGENT_ALL, "language");
    let sha = FileTracker::calculate_sha256_bytes(b"template\n");

    assert_eq!(inspect_target(&tracker, &dir.path().join("missing.md"), &sha, &provenance)?, TargetState::Missing);
    assert_eq!(inspect_target(&tracker, dir.path(), &sha, &provenance)?, TargetState::Directory);
    std::fs::write(dir.path().join("UPDATES.md"), format!("# Log\n{}\n", crate::template_engine::markers::CHANGELOG_MARKER))?;
    assert_eq!(inspect_target(&tracker, &dir.path().join("UPDATES.md"), &sha, &provenance)?, TargetState::ChangelogProtected);

    std::fs::write(dir.path().join("copy.md"), "template\n")?;
    let facts = FileFacts { status: NotTracked, current: false, identical: true, adds_new_owners: true };
    assert_eq!(inspect_target(&tracker, &dir.path().join("copy.md"), &sha, &provenance)?, TargetState::File(facts));
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_inspect_target_reports_a_symlink_before_what_it_points_to() -> anyhow::Result<()>
{
    let dir = tempfile::TempDir::new()?;
    let tracker = FileTracker::new(dir.path(), crate::test_support::fixed_now)?;
    let provenance = Provenance::new("Rust++", crate::file_tracker::AGENT_ALL, "language");
    std::fs::write(dir.path().join("AGENTS.md"), "# Project\n")?;
    std::os::unix::fs::symlink("AGENTS.md", dir.path().join("CLAUDE.md"))?;
    std::os::unix::fs::symlink("nowhere.md", dir.path().join("dangling.md"))?;
    let sha = FileTracker::calculate_sha256_bytes(b"template\n");
    assert_eq!(inspect_target(&tracker, &dir.path().join("CLAUDE.md"), &sha, &provenance)?, TargetState::Symlink);
    assert_eq!(inspect_target(&tracker, &dir.path().join("dangling.md"), &sha, &provenance)?, TargetState::Symlink);
    Ok(())
}

/// One `plan_part` row: provided, fenced, recorded, edited, current, heading, reviewed, force (`None` means both), then the action
type PartRow = (Option<bool>, Option<bool>, Option<bool>, Option<bool>, Option<bool>, Option<bool>, Option<bool>, Option<bool>, PartAction);

#[test]
fn test_plan_part_covers_every_fact_and_flag()
{
    use PartAction::{Forget, Insert, KeepCustomized, KeepEdited, KeepUnfenced, LeaveDeleted, Refresh, Register, Remove, Resync, StayDeleted, Unchanged};
    let rows: &[PartRow] = &[
        // (provided, fenced, recorded, edited, current, heading, reviewed, force) -> action
        // A fenced part the catalog provides: refreshed while unedited, kept once edited, and
        // reported only while the template changed since the recorded SHA.
        (YES, YES, ANY, NO, YES, ANY, ANY, ANY, Unchanged),
        (YES, YES, ANY, YES, YES, ANY, ANY, ANY, Resync),
        (YES, YES, ANY, NO, NO, ANY, ANY, ANY, Refresh),
        (YES, YES, ANY, YES, NO, ANY, ANY, YES, Refresh),
        (YES, YES, ANY, YES, NO, ANY, YES, NO, KeepCustomized),
        (YES, YES, ANY, YES, NO, ANY, NO, NO, KeepEdited),
        // Provided but not fenced: deleted by the user, an unfenced copy, or new.
        (YES, NO, YES, ANY, ANY, ANY, YES, NO, StayDeleted),
        (YES, NO, YES, ANY, ANY, ANY, NO, NO, LeaveDeleted),
        (YES, NO, YES, ANY, ANY, ANY, ANY, YES, Insert),
        (YES, NO, NO, ANY, YES, ANY, ANY, ANY, Register),
        (YES, NO, NO, ANY, NO, YES, ANY, ANY, KeepUnfenced),
        (YES, NO, NO, ANY, NO, NO, ANY, ANY, Insert),
        // A fenced part the catalog dropped: removed unless the user edited it; a drop is always a template change.
        (NO, YES, ANY, YES, ANY, ANY, ANY, NO, KeepEdited),
        (NO, YES, ANY, YES, ANY, ANY, ANY, YES, Remove),
        (NO, YES, ANY, NO, ANY, ANY, ANY, ANY, Remove),
        // Gone from the file and the catalog: only the record goes.
        (NO, NO, ANY, ANY, ANY, ANY, ANY, ANY, Forget)
    ];

    let mut table = HashMap::new();
    for &(provided, fenced, recorded, edited, current, heading, reviewed, force, expected) in rows
    {
        for provided in values(provided)
        {
            for fenced in values(fenced)
            {
                for recorded in values(recorded)
                {
                    for edited in values(edited)
                    {
                        for current in values(current)
                        {
                            for heading in values(heading)
                            {
                                for reviewed in values(reviewed)
                                {
                                    for force in values(force)
                                    {
                                        let facts = PartFacts { provided, fenced, recorded, edited, current, heading, reviewed };
                                        assert!(table.insert((facts, force), expected).is_none() == true, "rows overlap at {:?}", (facts, force));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(table.len(), 256, "the rows must cover every fact and flag combination");
    for ((facts, force), expected) in table
    {
        assert_eq!(plan_part(&facts, force), expected, "{:?}", (facts, force));
    }
}
