use std::process::ExitCode;

use ktwm::list;

const USAGE: &str = "\
usage: ktwm [list [--rects] [--all]] | --help | --version

  ktwm             start tiling (not implemented yet)
  ktwm list        show monitors and how each visible top-level window is classified;
                   read-only, moves nothing
      --rects      also show each window's visible frame
      --all        include hidden windows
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
        [] => {
            eprintln!("ktwm: tiling is not implemented yet; try `ktwm list`");
            ExitCode::FAILURE
        }
        [other, ..] => usage_error(&format!("unknown argument {other:?}")),
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("ktwm: {message}\n\n{USAGE}");
    ExitCode::from(2)
}

#[cfg(windows)]
fn run_list(options: list::Options) -> ExitCode {
    use ktwm::engine::{Context, classify};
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
    let rows: Vec<list::Row> = win32::scan(&monitors)
        .into_iter()
        .map(|w| list::Row {
            window: w.id,
            decision: classify(&w.facts, Context::Scan),
            maximized: w.facts.maximized,
            monitor: monitors
                .iter()
                .position(|m| m.id == w.monitor)
                .map(|i| i + 1),
            exe: w.exe,
            frame: w.facts.frame,
            class: w.facts.class,
        })
        .collect();
    print!("{}", list::render(&monitor_rows, &rows, options));
    ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn run_list(_options: list::Options) -> ExitCode {
    eprintln!("ktwm: `list` needs Windows");
    ExitCode::FAILURE
}
