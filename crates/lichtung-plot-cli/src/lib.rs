//! The shared command implementation used by the native executable and
//! Python's installed console entry point, and the opt-in [`LocalLatex`]
//! producer for inline graphics.

use std::{error::Error, ffi::OsString, io::Write};

mod args;
mod composite;
mod fonts;
mod latex;
mod publication;
mod recipes;

pub use latex::{LocalLatex, LocalLatexError};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HELP: &str = "\
Lichtung Plot — native scientific rendering

Usage: lichtung-plot COMMAND [OPTIONS]

Commands:
  fonts list [--json]
  fonts check FAMILY... [--json]
  fonts check --all [--json]
  composite BASE --overlay FILE [PLACEMENT OPTIONS] ... -o OUT
  run FILE [--action image|pages|animation|layout] [-o PATH]
  template TASK [--input-mode MODE] [-o FILE]
  check FILE
  publication-report RECIPE (--preset PRESET --columns N | --width-mm MM) [OPTIONS]

Use COMMAND --help for command options. Use --version for the package version.
";

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
struct ContextError {
    message: String,
    #[source]
    source: Box<dyn Error>,
}

fn context<T, E: Error + 'static>(
    result: std::result::Result<T, E>,
    message: impl Into<String>,
) -> Result<T> {
    result.map_err(|source| {
        Box::new(ContextError {
            message: message.into(),
            source: Box::new(source),
        }) as Box<dyn Error>
    })
}

fn usage(message: impl Into<String>) -> Box<dyn Error> {
    message.into().into()
}

fn command(args: &mut args::Arguments, stdout: &mut dyn Write) -> Result<()> {
    let Some(command) = args.next_word()? else {
        return Err(usage("a command is required; use --help"));
    };
    match command.as_str() {
        "--help" | "-h" => {
            args.finish()?;
            stdout.write_all(HELP.as_bytes())?;
        }
        "--version" | "-V" => {
            args.finish()?;
            writeln!(stdout, "lichtung-plot {VERSION}")?;
        }
        "fonts" => fonts::command(args, stdout)?,
        "composite" => composite::command(args, stdout)?,
        "run" => recipes::run(args, stdout)?,
        "template" => recipes::template(args, stdout)?,
        "publication-report" => publication::command(args, stdout)?,
        "check" => recipes::check(args, stdout)?,
        _ => return Err(usage(format!("unknown command {command:?}; use --help"))),
    }
    Ok(())
}

fn report(error: &dyn Error, stderr: &mut dyn Write) -> std::io::Result<()> {
    writeln!(stderr, "lichtung-plot: {error}")?;
    let mut cause = error.source();
    while let Some(error) = cause {
        writeln!(stderr, "  caused by: {error}")?;
        cause = error.source();
    }
    stderr.flush()
}

/// Execute a command with its actual native arguments (excluding `argv[0]`)
/// and borrowed output streams. Valid font support reports are successful,
/// even when a requested family is absent or unavailable.
pub fn run(arguments: Vec<OsString>, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let mut arguments = args::Arguments::new(arguments);
    match command(&mut arguments, stdout).and_then(|()| Ok(stdout.flush()?)) {
        Ok(()) => 0,
        Err(error) => {
            let _ = report(error.as_ref(), stderr);
            1
        }
    }
}
