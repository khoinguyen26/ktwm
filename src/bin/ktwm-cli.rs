//! `ktwm-cli.exe`: the console program (`docs/design/tray.md`): the CLI commands, and runs of the
//! window manager that print what they do. `ktwm.exe` (`src/main.rs`) runs it without a console.

use std::process::ExitCode;

use std::path::{Path, PathBuf};

use ktwm::cli::RunOptions;
use ktwm::engine::Rules;
use ktwm::{config, list};

const USAGE: &str = "\
usage: ktwm-cli [--dry-run] [--exit-after SECS] [--config PATH]
       ktwm-cli list [--rects] [--all] [--config PATH]
       ktwm-cli config check [PATH] | config path
       ktwm-cli recover | --help | --version

  ktwm-cli         tile windows until Alt+Shift+Q, printing what ktwm does; restores every
                   window on exit (ktwm.exe does the same without a console)
      --dry-run    print where windows would go instead of moving them
      --exit-after SECS
                   quit (and restore) after SECS seconds
      --config PATH
                   read this config file instead of %APPDATA%\\ktwm\\config.toml
  ktwm-cli list    show monitors and how each visible top-level window is classified;
                   read-only, moves nothing
      --rects      also show each window's visible frame
      --all        include hidden windows
      --config PATH
                   use this config file's app rules
  ktwm-cli config check [PATH]
                   check the config file (or PATH) and print its rules; moves nothing
  ktwm-cli config path
                   where ktwm looks for the config file
  ktwm-cli recover after a crash: bring back windows ktwm left parked off-screen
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
        ["config", "check"] => config_check(config::default_path()),
        ["config", "check", path] => config_check(Some(PathBuf::from(path))),
        ["config", "path"] => match config::default_path() {
            Some(path) => {
                println!("{}", path.display());
                ExitCode::SUCCESS
            }
            None => {
                eprintln!("ktwm: APPDATA is not set, so there is no config file");
                ExitCode::FAILURE
            }
        },
        ["recover"] => run_recover(),
        flags => match RunOptions::parse(flags) {
            Ok(options) => run(options),
            Err(message) => usage_error(&message),
        },
    }
}

/// `ktwm-cli config check`: reads the config file at `path` and prints its rules, or what is wrong.
fn config_check(path: Option<PathBuf>) -> ExitCode {
    let Some(path) = path else {
        eprintln!("ktwm: APPDATA is not set, so there is no config file");
        return ExitCode::FAILURE;
    };
    match config::load(&path) {
        Ok(Some(rules)) => {
            println!("{}: {}", path.display(), config::count(&rules));
            for (id, rule) in rules.iter() {
                println!("  {id}  {rule}");
            }
            ExitCode::SUCCESS
        }
        Ok(None) => {
            eprintln!("ktwm: no config file at {}", path.display());
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("ktwm: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The app rules `ktwm-cli list` matches windows against: from `--config` or the default file.
/// Problems are reported, and the list is shown without rules.
fn list_rules(explicit: Option<&Path>) -> Rules {
    let Some(path) = explicit
        .map(Path::to_path_buf)
        .or_else(config::default_path)
    else {
        return Rules::NONE;
    };
    match config::load(&path) {
        Ok(Some(rules)) => rules,
        Ok(None) if explicit.is_some() => {
            eprintln!(
                "ktwm: no config file at {}; listing without app rules",
                path.display()
            );
            Rules::NONE
        }
        Ok(None) => Rules::NONE,
        Err(e) => {
            eprintln!("ktwm: {e}; listing without app rules");
            Rules::NONE
        }
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("ktwm: {message}\n\n{USAGE}");
    ExitCode::from(2)
}

#[cfg(windows)]
fn run_list(options: list::Options) -> ExitCode {
    use ktwm::engine::{Context, Decision, FloatReason, Rect, classify, off_screen};
    use ktwm::win32;

    let rules = list_rules(options.config.as_deref());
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
        .map(|w| {
            let decision = classify(&w.facts, Context::Scan, &rules);
            // Rules only apply to windows past the ignore rules and that are not owned dialogs.
            let rule = match decision {
                Decision::Ignore(_) | Decision::Float(FloatReason::Owned) => None,
                _ => rules.find(&w.facts).map(|(id, _)| id),
            };
            list::Row {
                window: w.id,
                decision,
                rule,
                maximized: w.facts.maximized,
                monitor: monitors
                    .iter()
                    .position(|m| m.id == w.monitor)
                    .map(|i| i + 1)
                    .filter(|_| !off_screen(w.facts.frame, &bounds)),
                exe: w.exe,
                frame: w.facts.frame,
                class: w.facts.class,
            }
        })
        .collect();
    print!("{}", list::render(&monitor_rows, &rows, &options));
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
    // `run` prints the error that stops it.
    match ktwm::win32::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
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
