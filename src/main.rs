//! `ktwm.exe`: runs ktwm without a console window (`docs/design/tray.md`), for starting it with
//! Windows. It takes the run flags `--config PATH` and `--exit-after SECS`; errors to act on
//! appear in a message box, and its tray icon pauses or quits it. Everything that prints (the
//! CLI, `--dry-run`) stays in `ktwm-cli.exe`.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use ktwm::cli::RunOptions;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let options = match RunOptions::parse_windowless(&args) {
        Ok(options) => options,
        Err(message) => {
            ktwm::win32::show_error(&message);
            return ExitCode::from(2);
        }
    };
    // `run` reports the error that stops it in a message box.
    match ktwm::win32::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("ktwm: needs Windows");
    ExitCode::FAILURE
}
