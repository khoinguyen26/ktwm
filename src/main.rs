use std::process::ExitCode;

use ktwm::cli::RunOptions;
use ktwm::list;

const USAGE: &str = "\
usage: ktwm [--dry-run] [--exit-after SECS] | list [--rects] [--all] | recover | --help | --version

  ktwm             tile windows until Alt+Shift+Q; restores every window on exit
      --dry-run    print where windows would go instead of moving them
      --exit-after SECS
                   quit (and restore) after SECS seconds
  ktwm list        show monitors and how each visible top-level window is classified;
                   read-only, moves nothing
      --rects      also show each window's visible frame
      --all        include hidden windows
  ktwm recover     after a crash: bring back windows ktwm left parked off-screen
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["-h" | "--help"] => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        ["-V" | "--version"] => {
            println!("ktwm {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["list", flags @ ..] => match list::Options::parse(flags) {
            Ok(options) => run_list(options),
            Err(message) => usage_error(&message),
        },
        ["recover"] => run_recover(),
        flags => match RunOptions::parse(flags) {
            Ok(options) => run(options),
            Err(message) => usage_error(&message),
        },
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("ktwm: {message}\n\n{USAGE}");
    ExitCode::from(2)
}

#[cfg(windows)]
fn run_list(options: list::Options) -> ExitCode {
    use ktwm::engine::{Context, Rect, classify, off_screen};
    use ktwm::win32;

    win32::set_dpi_awareness();
    let monitors = win32::monitors();
    let monitor_rows: Vec<list::MonitorRow> = monitors
        .iter()
        .map(|m| list::MonitorRow {
            primary: m.primary,
            bounds: m.bounds,
            work_area: m.work_area,
        })
        .collect();
    let bounds: Vec<Rect> = monitors.iter().map(|m| m.bounds).collect();
    let rows: Vec<list::Row> = win32::scan(&monitors)
        .into_iter()
        .map(|w| list::Row {
            window: w.id,
            decision: classify(&w.facts, Context::Scan),
            maximized: w.facts.maximized,
            monitor: monitors
                .iter()
                .position(|m| m.id == w.monitor)
                .map(|i| i + 1)
                .filter(|_| !off_screen(w.facts.frame, &bounds)),
            exe: w.exe,
            frame: w.facts.frame,
            class: w.facts.class,
        })
        .collect();
    print!("{}", list::render(&monitor_rows, &rows, options));
    ExitCode::SUCCESS
}

#[cfg(windows)]
fn run_recover() -> ExitCode {
    use ktwm::win32;

    if win32::is_running() {
        eprintln!("ktwm: ktwm is running; quit it with Alt+Shift+Q, which restores every window");
        return ExitCode::FAILURE;
    }
    win32::set_dpi_awareness();
    let recovered = win32::recover();
    println!(
        "ktwm: brought back {} windows from the recovery file and {} other off-screen windows",
        recovered.from_file, recovered.off_screen
    );
    ExitCode::SUCCESS
}

#[cfg(windows)]
fn run(options: RunOptions) -> ExitCode {
    match ktwm::win32::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("ktwm: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn run(_options: RunOptions) -> ExitCode {
    eprintln!("ktwm: needs Windows");
    ExitCode::FAILURE
}

#[cfg(not(windows))]
fn run_recover() -> ExitCode {
    eprintln!("ktwm: `recover` needs Windows");
    ExitCode::FAILURE
}

#[cfg(not(windows))]
fn run_list(_options: list::Options) -> ExitCode {
    eprintln!("ktwm: `list` needs Windows");
    ExitCode::FAILURE
}
