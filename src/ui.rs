//! Output sink for every user-facing line
//!
//! Commands never print directly: they write through a [`Ui`], which production builds on
//! stdout/stderr and tests build on in-memory buffers so they can assert messages.

use std::{
    cell::{RefCell, RefMut},
    io::{self, Write},
    rc::Rc
};

use owo_colors::OwoColorize;

/// Closing line of every dry run
pub const DRY_RUN_COMPLETE: &str = "Dry run complete. No files were modified.";

/// Status symbol in front of a message or list entry
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark
{
    /// `→` in blue
    Info,
    /// `✓` in green
    Ok,
    /// `!` in yellow
    Warn,
    /// `✗` in red
    Fail,
    /// `○` in yellow
    Skip,
    /// `●` in green
    Create,
    /// `●` in yellow
    Overwrite,
    /// `●` in red
    Delete
}

impl Mark
{
    /// Returns the colored symbol
    ///
    /// The single place symbols get their color, so a future `NO_COLOR` switch plugs in here.
    pub fn render(self) -> String
    {
        match self
        {
            | Self::Info => "→".blue().to_string(),
            | Self::Ok => "✓".green().to_string(),
            | Self::Warn => "!".yellow().to_string(),
            | Self::Fail => "✗".red().to_string(),
            | Self::Skip => "○".yellow().to_string(),
            | Self::Create => "●".green().to_string(),
            | Self::Overwrite => "●".yellow().to_string(),
            | Self::Delete => "●".red().to_string()
        }
    }
}

/// Shared handle to one output stream
type Stream = Rc<RefCell<Box<dyn Write>>>;

/// Destination for user-facing output: one stream for results, one for errors and warnings
///
/// Cloning is cheap and shares the streams, so the template manager, engine and download manager
/// all write to the same place. Write errors (e.g. a closed pipe in `slopctl status | head`) are
/// ignored: output is best effort and never turns into a failure or a panic.
#[derive(Clone)]
pub struct Ui
{
    out: Stream,
    err: Stream
}

impl Ui
{
    /// Creates a sink on the given result and error streams
    pub fn new(out: Box<dyn Write>, err: Box<dyn Write>) -> Self
    {
        Self { out: Rc::new(RefCell::new(out)), err: Rc::new(RefCell::new(err)) }
    }

    /// The terminal: stdout for results, stderr for errors; created once, in `app::run_from_args`
    pub fn stdio() -> Self
    {
        Self::new(Box::new(io::stdout()), Box::new(io::stderr()))
    }

    /// Prints `text` and a newline
    pub fn line(&self, text: &str)
    {
        emit(&self.out, &format!("{}\n", text), false);
    }

    /// Prints `text` in bold, a section title
    pub fn heading(&self, text: &str)
    {
        self.line(&text.bold().to_string());
    }

    /// Prints an empty line
    pub fn blank(&self)
    {
        self.line("");
    }

    /// Prints `→ text`
    pub fn info(&self, text: &str)
    {
        self.marked(Mark::Info, text);
    }

    /// Prints `✓ text`
    pub fn ok(&self, text: &str)
    {
        self.marked(Mark::Ok, text);
    }

    /// Prints `! text`
    pub fn warn(&self, text: &str)
    {
        self.marked(Mark::Warn, text);
    }

    /// Prints `✗ text`
    pub fn fail(&self, text: &str)
    {
        self.marked(Mark::Fail, text);
    }

    /// Prints `<mark> text`
    pub fn marked(&self, mark: Mark, text: &str)
    {
        self.line(&format!("{} {}", mark.render(), text));
    }

    /// Prints a list entry, indented by two spaces: `  <mark> text`
    pub fn item(&self, mark: Mark, text: &str)
    {
        self.line(&format!("  {} {}", mark.render(), text));
    }

    /// Prints the closing line of a dry run, after an empty line
    pub fn dry_run_complete(&self)
    {
        self.blank();
        self.ok(DRY_RUN_COMPLETE);
    }

    /// Prints that the user declined a confirmation
    pub fn cancelled(&self)
    {
        self.fail("Operation cancelled");
    }

    /// Starts a one-line progress message, `→ text`, without a newline; [`Self::done`] ends it
    pub fn progress(&self, text: &str)
    {
        emit(&self.out, &format!("{} {}", Mark::Info.render(), text), true);
    }

    /// Ends a progress line with `✓` on success or `✗` on failure
    pub fn done(&self, success: bool)
    {
        let mark = if success == true
        {
            Mark::Ok
        }
        else
        {
            Mark::Fail
        };
        self.line(&mark.render());
    }

    /// Writes `text` as is and flushes, for output that redraws its own line
    pub fn write(&self, text: &str)
    {
        emit(&self.out, text, true);
    }

    /// Prints `✗ text` to the error stream
    pub fn error(&self, text: &str)
    {
        emit(&self.err, &format!("{} {}\n", Mark::Fail.render(), text), false);
    }

    /// Prints `→ text` to the error stream, a hint that follows an error
    pub fn hint(&self, text: &str)
    {
        emit(&self.err, &format!("{} {}\n", Mark::Info.render(), text), false);
    }

    /// Prints each warning as `! warning` to the error stream
    pub fn warnings(&self, warnings: &[String])
    {
        for warning in warnings
        {
            emit(&self.err, &format!("{} {}\n", Mark::Warn.render(), warning), false);
        }
    }

    /// The result stream itself, for writers that need `&mut dyn Write` (shell completions)
    ///
    /// Do not hold it across another call on this sink: the stream is borrowed until it is dropped.
    pub fn stdout(&self) -> RefMut<'_, Box<dyn Write>>
    {
        self.out.borrow_mut()
    }
}

/// Writes `text` to `stream`, optionally flushing; the one place output errors are ignored
fn emit(stream: &Stream, text: &str, flush: bool)
{
    let mut stream = stream.borrow_mut();
    let _ = stream.write_all(text.as_bytes());
    if flush == true
    {
        let _ = stream.flush();
    }
}

#[cfg(test)] mod tests;
