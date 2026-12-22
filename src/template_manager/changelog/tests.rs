use super::*;
use crate::{
    template_engine::markers::CHANGELOG_MARKER,
    test_support::{RecordInstallation, capturing_ui}
};

/// A workspace with a changelog template and an installed copy, recorded as slopctl wrote it
struct Fixture
{
    dir:     tempfile::TempDir,
    tracker: FileTracker
}

impl Fixture
{
    fn new(installed: &str) -> anyhow::Result<Self>
    {
        let dir = tempfile::TempDir::new()?;
        fs::write(dir.path().join("template.md"), installed)?;
        fs::write(dir.path().join("UPDATES.md"), installed)?;
        let mut tracker = FileTracker::new(dir.path(), crate::test_support::fixed_now)?;
        tracker.record_installation(&dir.path().join("UPDATES.md"), head_sha(installed), 1, "none".into(), "all".into(), "integration".into());
        Ok(Self { dir, tracker })
    }

    fn target(&self) -> PathBuf
    {
        self.dir.path().join("UPDATES.md")
    }

    fn write(&self, name: &str, content: &str) -> anyhow::Result<()>
    {
        Ok(fs::write(self.dir.path().join(name), content)?)
    }

    fn plan(&self, force: bool) -> anyhow::Result<HeadSync>
    {
        plan_head(&self.tracker, &self.target(), &self.dir.path().join("template.md"), force)
    }
}

fn log(head: &str) -> String
{
    format!("{head}{CHANGELOG_MARKER}\n\n- entry\n")
}

#[test]
fn test_plan_head_refreshes_the_header_of_an_unedited_file_without_a_record() -> anyhow::Result<()>
{
    let fixture = Fixture::new(&log("# Log\n\n"))?;
    fixture.write("template.md", &log("# New log\n\n"))?;
    let sync = fixture.plan(false)?;
    assert_eq!(sync.action, PartAction::Refresh, "an unedited file has an unedited header");
    assert_eq!(sync.content.as_deref(), Some(log("# New log\n\n").as_str()));

    let mut tracker = fixture.tracker;
    assert!(sync.changes(&tracker) == true);
    apply_head(&mut tracker, &sync)?;
    assert_eq!(fs::read_to_string(fixture.dir.path().join("UPDATES.md"))?, log("# New log\n\n"));
    assert_eq!(
        tracker.get_metadata(&fixture.dir.path().join("UPDATES.md")).map(|metadata| metadata.parts.clone()),
        Some(BTreeMap::from([(HEAD_KEY.to_string(), head_sha("# New log\n\n"))]))
    );
    Ok(())
}

#[test]
fn test_plan_head_records_a_matching_header_and_keeps_an_edited_one() -> anyhow::Result<()>
{
    let mut fixture = Fixture::new(&log("# Log\n\n"))?;
    // The log grew, so the file is edited; its header still matches and gets recorded.
    fixture.write("UPDATES.md", &format!("{}- more\n", log("# Log\n\n")))?;
    let sync = fixture.plan(false)?;
    assert_eq!(sync.action, PartAction::Resync);
    assert!(sync.content.is_none() == true && sync.changes(&fixture.tracker) == true);
    apply_head(&mut fixture.tracker, &sync)?;
    assert!(fixture.plan(false)?.changes(&fixture.tracker) == false, "recorded now");

    // An edited header is kept, and replaced with --force; the log below stays.
    fixture.write("UPDATES.md", &format!("{}- more\n", log("# Our log\n\n")))?;
    fixture.write("template.md", &log("# New log\n\n"))?;
    let kept = fixture.plan(false)?;
    assert_eq!(kept.action, PartAction::KeepEdited);
    assert!(kept.changes(&fixture.tracker) == false);
    let forced = fixture.plan(true)?;
    assert_eq!(forced.content.as_deref(), Some(format!("{}- more\n", log("# New log\n\n")).as_str()));
    Ok(())
}

#[test]
fn test_plan_head_without_a_record_or_an_unedited_file_counts_the_header_as_edited() -> anyhow::Result<()>
{
    let fixture = Fixture::new(&log("# Log\n\n"))?;
    fixture.write("UPDATES.md", &format!("{}- more\n", log("# Older log\n\n")))?;
    assert_eq!(fixture.plan(false)?.action, PartAction::KeepEdited, "nothing says slopctl wrote this header");
    Ok(())
}

#[test]
fn test_plan_head_keeps_crlf_and_reads_a_template_without_a_marker_as_all_header() -> anyhow::Result<()>
{
    let fixture = Fixture::new(&log("# Log\n\n"))?;
    fixture.write("UPDATES.md", &log("# Log\n\n").replace('\n', "\r\n"))?;
    fixture.write("template.md", "# New log\n")?;
    let sync = fixture.plan(true)?;
    assert_eq!(sync.content.as_deref(), Some(format!("# New log\n{CHANGELOG_MARKER}\n\n- entry\n").replace('\n', "\r\n").as_str()));
    Ok(())
}

#[test]
fn test_plan_head_reports_a_missing_template() -> anyhow::Result<()>
{
    let fixture = Fixture::new(&log("# Log\n\n"))?;
    fs::remove_file(fixture.dir.path().join("template.md"))?;
    assert!(fixture.plan(false).is_err() == true);
    Ok(())
}

#[test]
fn test_report_head_names_only_a_replaced_header() -> anyhow::Result<()>
{
    let fixture = Fixture::new(&log("# Log\n\n"))?;
    fixture.write("template.md", &log("# New log\n\n"))?;
    let (ui, captured) = capturing_ui();
    report_head(&ui, &fixture.plan(false)?, fixture.dir.path(), true);
    report_head(&ui, &fixture.plan(false)?, fixture.dir.path(), false);
    fixture.write("template.md", &log("# Log\n\n"))?;
    report_head(&ui, &fixture.plan(false)?, fixture.dir.path(), false);
    assert_eq!(captured.out.text(), "  ● UPDATES.md: part above the changelog marker would be refreshed\n  ● UPDATES.md: part above the changelog marker refreshed\n");
    Ok(())
}
