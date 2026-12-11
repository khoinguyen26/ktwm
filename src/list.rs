//! `ktwm-cli list`: a read-only report of the monitors and every top-level window, with how ktwm
//! classifies each one. Pure formatting; `main.rs` gathers the rows through `win32`. Windows are
//! identified by handle, executable, and class name, never by title.

use std::path::PathBuf;

use crate::cli::config_path;
use crate::engine::{Decision, IgnoreReason, Rect, RuleId, WindowId};

/// One monitor, in the order ktwm numbers them (primary first).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonitorRow {
    pub primary: bool,
    pub bounds: Rect,
    pub work_area: Rect,
}

/// One top-level window.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub window: WindowId,
    /// As startup would classify it ([`Context::Scan`](crate::engine::Context::Scan)).
    pub decision: Decision,
    /// Currently maximized: a `tile` decision then means ktwm will un-maximize it.
    pub maximized: bool,
    /// 1-based index into the monitor list; `None` when the window is entirely off every
    /// monitor (shown as `off`), such as a window ktwm parked for a hidden workspace.
    pub monitor: Option<usize>,
    pub exe: Option<String>,
    pub class: String,
    pub frame: Rect,
    /// The app rule from the config file that applies to the window, if any.
    pub rule: Option<RuleId>,
}

/// `ktwm-cli list` flags.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Options {
    /// `--rects`: add each window's visible frame.
    pub rects: bool,
    /// `--all`: include hidden windows (usually hundreds of them).
    pub all: bool,
    /// `--config PATH`: match against this config file's rules instead of the default one.
    pub config: Option<PathBuf>,
}

impl Options {
    /// Parses the arguments after `list`.
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match *arg {
                "--rects" => options.rects = true,
                "--all" => options.all = true,
                "--config" => options.config = Some(config_path(args.next().copied())?),
                other => return Err(format!("unknown list option {other:?}")),
            }
        }
        Ok(options)
    }
}

/// The whole report: a monitor table, a window table (topmost first), and a summary line. The
/// `RULE` column appears when an app rule applies to a shown window.
#[must_use]
pub fn render(monitors: &[MonitorRow], rows: &[Row], options: &Options) -> String {
    let mut out = String::new();

    let monitor_cells = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let number = format!("{}{}", i + 1, if m.primary { " (primary)" } else { "" });
            vec![number, format_rect(m.bounds), format_rect(m.work_area)]
        })
        .collect();
    out.push_str(&table(&["MONITOR", "BOUNDS", "WORK AREA"], monitor_cells));
    out.push('\n');

    let shown: Vec<&Row> = rows
        .iter()
        .filter(|r| options.all || r.decision != Decision::Ignore(IgnoreReason::Hidden))
        .collect();
    let rules = shown.iter().any(|r| r.rule.is_some());
    let mut header = vec!["HWND", "DECISION", "MON", "EXE", "CLASS"];
    if rules {
        header.push("RULE");
    }
    if options.rects {
        header.push("FRAME");
    }
    let window_cells = shown
        .iter()
        .map(|r| {
            let mut cells = vec![
                r.window.to_string(),
                decision_label(r),
                r.monitor.map_or_else(|| "off".into(), |m| m.to_string()),
                r.exe.clone().unwrap_or_else(|| "?".into()),
                r.class.clone(),
            ];
            if rules {
                cells.push(r.rule.map_or_else(|| "-".into(), |id| id.to_string()));
            }
            if options.rects {
                cells.push(format_rect(r.frame));
            }
            cells
        })
        .collect();
    out.push_str(&table(&header, window_cells));
    out.push('\n');

    let count = |kind: fn(&Decision) -> bool| shown.iter().filter(|r| kind(&r.decision)).count();
    out.push_str(&format!(
        "{} shown: {} tile, {} float, {} ignore.",
        shown.len(),
        count(|d| matches!(d, Decision::Tile)),
        count(|d| matches!(d, Decision::Float(_))),
        count(|d| matches!(d, Decision::Ignore(_))),
    ));
    let hidden = rows.len() - shown.len();
    if hidden > 0 {
        let noun = if hidden == 1 { "window" } else { "windows" };
        out.push_str(&format!(
            " {hidden} hidden {noun} not shown (--all lists them)."
        ));
    }
    out.push('\n');
    out
}

/// `tile (unmaximize)` for a maximized window that startup would tile; otherwise the decision.
fn decision_label(row: &Row) -> String {
    if row.maximized && row.decision == Decision::Tile {
        "tile (unmaximize)".into()
    } else {
        row.decision.to_string()
    }
}

/// `x,y wxh`, such as `0,0 1920x1080`.
#[must_use]
pub fn format_rect(r: Rect) -> String {
    format!("{},{} {}x{}", r.x, r.y, r.w, r.h)
}

/// Left-aligned columns two spaces apart, no trailing spaces.
fn table(header: &[&str], rows: Vec<Vec<String>>) -> String {
    let mut widths: Vec<usize> = header.iter().map(|h| h.chars().count()).collect();
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let header_row: Vec<String> = header.iter().map(|h| (*h).to_owned()).collect();
    let mut out = String::new();
    for row in std::iter::once(header_row).chain(rows) {
        let mut line = String::new();
        for (cell, width) in row.iter().zip(&widths) {
            line.push_str(&format!("{cell:<width$}  "));
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{MonitorRow, Options, Row, format_rect, render};
    use crate::engine::{Decision, FloatReason, IgnoreReason, Rect, RuleId, WindowId};

    fn row(id: isize, decision: Decision, exe: Option<&str>, class: &str) -> Row {
        Row {
            window: WindowId(id),
            decision,
            maximized: false,
            monitor: Some(1),
            exe: exe.map(str::to_owned),
            class: class.into(),
            frame: Rect::new(0, 0, 800, 600),
            rule: None,
        }
    }

    fn sample() -> (Vec<MonitorRow>, Vec<Row>) {
        let monitors = vec![
            MonitorRow {
                primary: true,
                bounds: Rect::new(0, 0, 1920, 1080),
                work_area: Rect::new(0, 0, 1920, 1032),
            },
            MonitorRow {
                primary: false,
                bounds: Rect::new(1920, 0, 2560, 1440),
                work_area: Rect::new(1920, 0, 2560, 1392),
            },
        ];
        let rows = vec![
            row(0x10, Decision::Tile, Some("notepad.exe"), "Notepad"),
            row(
                0x20,
                Decision::Float(FloatReason::Owned),
                Some("notepad.exe"),
                "#32770",
            ),
            row(
                0x30,
                Decision::Ignore(IgnoreReason::Shell),
                None,
                "Shell_TrayWnd",
            ),
            row(
                0x40,
                Decision::Ignore(IgnoreReason::Hidden),
                Some("x.exe"),
                "Hidden",
            ),
        ];
        (monitors, rows)
    }

    #[test]
    fn report_lists_monitors_windows_and_a_summary() {
        let (monitors, rows) = sample();
        let expected = "\
MONITOR      BOUNDS            WORK AREA
1 (primary)  0,0 1920x1080     0,0 1920x1032
2            1920,0 2560x1440  1920,0 2560x1392

HWND        DECISION        MON  EXE          CLASS
0x00000010  tile            1    notepad.exe  Notepad
0x00000020  float (owned)   1    notepad.exe  #32770
0x00000030  ignore (shell)  1    ?            Shell_TrayWnd

3 shown: 1 tile, 1 float, 1 ignore. 1 hidden window not shown (--all lists them).
";
        assert_eq!(render(&monitors, &rows, &Options::default()), expected);
    }

    #[test]
    fn maximized_windows_to_tile_are_marked() {
        let (monitors, mut rows) = sample();
        rows[0].maximized = true;
        let out = render(&monitors, &rows, &Options::default());
        assert!(out.contains("0x00000010  tile (unmaximize)  1    notepad.exe"));
        assert!(out.contains("1 tile, 1 float"), "still counted as tile");
    }

    #[test]
    fn all_includes_hidden_windows() {
        let (monitors, rows) = sample();
        let out = render(
            &monitors,
            &rows,
            &Options {
                all: true,
                ..Options::default()
            },
        );
        assert!(out.contains("ignore (hidden)"));
        assert!(out.contains("4 shown: 1 tile, 1 float, 2 ignore.\n"));
        assert!(!out.contains("not shown"));
    }

    #[test]
    fn rects_adds_a_frame_column() {
        let (monitors, rows) = sample();
        let out = render(
            &monitors,
            &rows,
            &Options {
                rects: true,
                ..Options::default()
            },
        );
        assert!(out.contains("CLASS          FRAME\n"));
        assert!(out.contains("Notepad        0,0 800x600\n"));
    }

    #[test]
    fn options_parse() {
        assert_eq!(Options::parse(&[]), Ok(Options::default()));
        assert_eq!(
            Options::parse(&["--all", "--rects"]),
            Ok(Options {
                all: true,
                rects: true,
                config: None,
            })
        );
        assert_eq!(
            Options::parse(&["--config", "rules.toml"]).map(|o| o.config),
            Ok(Some(PathBuf::from("rules.toml")))
        );
        assert!(Options::parse(&["--config"]).is_err());
        assert!(Options::parse(&["--bogus"]).is_err());
    }

    #[test]
    fn a_rule_column_appears_when_a_rule_applies() {
        let (monitors, mut rows) = sample();
        rows[0].rule = Some(RuleId(1));
        rows[0].decision = Decision::Float(FloatReason::Rule);
        let out = render(&monitors, &rows, &Options::default());
        assert!(out.contains("CLASS          RULE\n"), "{out}");
        assert!(
            out.contains("0x00000010  float (rule)    1    notepad.exe  Notepad        2\n"),
            "{out}"
        );
        assert!(out.contains("Shell_TrayWnd  -\n"), "{out}");
    }

    #[test]
    fn off_screen_windows_show_off_for_their_monitor() {
        let (monitors, mut rows) = sample();
        rows[0].monitor = None;
        let out = render(&monitors, &rows[..1], &Options::default());
        let line = out.lines().find(|l| l.starts_with("0x00000010"));
        assert_eq!(
            line.map(|l| l.split_whitespace().nth(2)),
            Some(Some("off")),
            "{out}"
        );
    }

    #[test]
    fn rects_format_as_origin_and_size() {
        assert_eq!(
            format_rect(Rect::new(-1920, 48, 1920, 1032)),
            "-1920,48 1920x1032"
        );
    }
}
