use super::*;
use crate::test_support::capturing_ui;

/// Writer whose every write and flush fails, like a closed pipe
struct FailingWriter;

impl Write for FailingWriter
{
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize>
    {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }

    fn flush(&mut self) -> io::Result<()>
    {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }
}

#[test]
fn test_mark_render_colors_every_symbol()
{
    let expected = [
        (Mark::Info, "→".blue().to_string()),
        (Mark::Ok, "✓".green().to_string()),
        (Mark::Warn, "!".yellow().to_string()),
        (Mark::Fail, "✗".red().to_string()),
        (Mark::Skip, "○".yellow().to_string()),
        (Mark::Create, "●".green().to_string()),
        (Mark::Overwrite, "●".yellow().to_string()),
        (Mark::Delete, "●".red().to_string())
    ];
    for (mark, rendered) in expected
    {
        assert_eq!(mark.render(), rendered, "{:?}", mark);
    }
}

#[test]
fn test_stdout_methods_write_marked_lines()
{
    let (ui, captured) = capturing_ui();
    ui.line("plain");
    ui.heading("Title:");
    ui.blank();
    ui.info("info");
    ui.ok("ok");
    ui.warn("warn");
    ui.fail("fail");
    ui.marked(Mark::Skip, "skipped");
    ui.item(Mark::Delete, "entry");
    ui.dry_run_complete();
    ui.cancelled();

    assert_eq!(
        captured.out.text(),
        "plain\nTitle:\n\n→ info\n✓ ok\n! warn\n✗ fail\n○ skipped\n  ● entry\n\n✓ Dry run complete. No files were modified.\n✗ Operation cancelled\n"
    );
    assert!(captured.err.raw().is_empty() == true, "stdout methods never write to stderr");
    assert_eq!(captured.out.raw().lines().nth(1), Some("Title:".bold().to_string().as_str()), "headings are bold");
    assert_eq!(captured.out.raw().lines().nth(3), Some(format!("{} info", "→".blue()).as_str()), "marks keep their color");
}

#[test]
fn test_progress_and_done_share_one_line()
{
    let (ui, captured) = capturing_ui();
    ui.progress("Downloading a... ");
    ui.done(true);
    ui.progress("Downloading b... ");
    ui.done(false);
    ui.write("\rraw");

    assert_eq!(captured.out.text(), "→ Downloading a... ✓\n→ Downloading b... ✗\n\rraw");
}

#[test]
fn test_stderr_methods_write_to_the_error_stream()
{
    let (ui, captured) = capturing_ui();
    ui.error("failed");
    ui.hint("try this");
    ui.warnings(&["first".to_string(), "second".to_string()]);

    assert_eq!(captured.err.text(), "✗ failed\n→ try this\n! first\n! second\n");
    assert!(captured.out.raw().is_empty() == true, "stderr methods never write to stdout");
}

#[test]
fn test_stdout_hands_out_the_result_stream()
{
    let (ui, captured) = capturing_ui();
    write!(ui.stdout(), "direct").expect("write to the captured stream");
    ui.line(" and more");

    assert_eq!(captured.out.text(), "direct and more\n");
}

#[test]
fn test_clones_share_the_streams()
{
    let (ui, captured) = capturing_ui();
    let clone = ui.clone();
    ui.line("one");
    clone.line("two");

    assert_eq!(captured.out.text(), "one\ntwo\n");
}

#[test]
fn test_write_errors_are_ignored()
{
    let ui = Ui::new(Box::new(FailingWriter), Box::new(FailingWriter));
    ui.line("lost");
    ui.write("lost and flushed");
    ui.error("lost too");
}
