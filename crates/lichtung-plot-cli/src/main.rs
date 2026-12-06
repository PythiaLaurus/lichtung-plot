use std::{io, process::ExitCode};

fn main() -> ExitCode {
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let arguments = std::env::args_os().skip(1).collect();
    ExitCode::from(lichtung_plot_cli::run(arguments, &mut stdout, &mut stderr))
}
