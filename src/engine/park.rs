//! Parking: where the windows of hidden workspaces go, and the recovery file that lets
//! `ktwm-cli recover` bring them back after a crash (`docs/recovery.md`).

use super::geometry::Rect;
use super::model::WindowId;

/// Top-left corner for parked windows: just past the right edge of the virtual screen (the union
/// of `monitors`), level with its top. A window there shows on no monitor, whatever its size.
/// `None` without monitors.
#[must_use]
pub fn parking_spot(monitors: &[Rect]) -> Option<(i32, i32)> {
    let right = monitors.iter().map(|m| m.right()).max()?;
    let top = monitors.iter().map(|m| m.y).min()?;
    Some((right, top))
}

/// Whether no part of `rect` is on any of `monitors`.
#[must_use]
pub fn off_screen(rect: Rect, monitors: &[Rect]) -> bool {
    !monitors.iter().any(|m| m.overlaps(rect))
}

/// `WINDOWPLACEMENT.showCmd` values (the Win32 `SW_*` numbers) that restoring deals with.
pub const SW_SHOWNORMAL: u32 = 1;
pub const SW_SHOWMINIMIZED: u32 = 2;
pub const SW_SHOWMAXIMIZED: u32 = 3;
pub const SW_SHOWNOACTIVATE: u32 = 4;
pub const SW_SHOWMINNOACTIVE: u32 = 7;

/// A window's `WINDOWPLACEMENT`, as plain numbers.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SavedPlacement {
    pub flags: u32,
    pub show: u32,
    pub min: (i32, i32),
    pub max: (i32, i32),
    /// The restored (normal) position.
    pub normal: Rect,
}

impl SavedPlacement {
    /// The show command to restore with: the recorded state, without activating the window.
    /// Never `SW_SHOWNORMAL`: Windows replaces a process's first `SW_SHOWNORMAL` with the show
    /// state it was started with, so a ktwm started hidden (or from a "Minimized" shortcut) would
    /// hide (or minimize) the first window it restores. Never `SW_HIDE` either. Maximizing has no
    /// non-activating form; Windows does not replace it.
    #[must_use]
    pub const fn restore_show(&self) -> u32 {
        match self.show {
            SW_SHOWMAXIMIZED => SW_SHOWMAXIMIZED,
            SW_SHOWMINIMIZED | SW_SHOWMINNOACTIVE => SW_SHOWMINNOACTIVE,
            _ => SW_SHOWNOACTIVATE,
        }
    }
}

/// One line of the recovery file: a parked window, how to recognise it again, and where it was
/// before ktwm first moved it. Never a title (`docs/security-and-privacy.md`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParkedRecord {
    pub window: WindowId,
    pub pid: u32,
    pub exe: String,
    pub class: String,
    pub placement: SavedPlacement,
}

/// First line of the recovery file.
pub const HEADER: &str = "# ktwm parked windows v1: hwnd pid exe class flags show min_x min_y \
                          max_x max_y x y w h";

impl ParkedRecord {
    /// Tab-separated fields in [`HEADER`] order.
    #[must_use]
    pub fn to_line(&self) -> String {
        let p = &self.placement;
        let n = p.normal;
        [
            self.window.to_string(),
            self.pid.to_string(),
            clean(&self.exe),
            clean(&self.class),
            p.flags.to_string(),
            p.show.to_string(),
            p.min.0.to_string(),
            p.min.1.to_string(),
            p.max.0.to_string(),
            p.max.1.to_string(),
            n.x.to_string(),
            n.y.to_string(),
            n.w.to_string(),
            n.h.to_string(),
        ]
        .join("\t")
    }

    /// Parses a [`ParkedRecord::to_line`] line; `None` for anything else.
    #[must_use]
    pub fn from_line(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split('\t').collect();
        let [hwnd, pid, exe, class, rest @ ..] = fields.as_slice() else {
            return None;
        };
        let numbers: Vec<i64> = rest.iter().map(|f| f.parse().ok()).collect::<Option<_>>()?;
        let [flags, show, min_x, min_y, max_x, max_y, x, y, w, h] = numbers.as_slice() else {
            return None;
        };
        let int = |v: &i64| i32::try_from(*v).ok();
        let unsigned = |v: &i64| u32::try_from(*v).ok();
        let window = isize::from_str_radix(hwnd.strip_prefix("0x")?, 16).ok()?;
        Some(Self {
            window: WindowId(window),
            pid: pid.parse().ok()?,
            exe: (*exe).to_string(),
            class: (*class).to_string(),
            placement: SavedPlacement {
                flags: unsigned(flags)?,
                show: unsigned(show)?,
                min: (int(min_x)?, int(min_y)?),
                max: (int(max_x)?, int(max_y)?),
                normal: Rect::new(int(x)?, int(y)?, int(w)?, int(h)?),
            },
        })
    }
}

/// The whole recovery file for `records`.
#[must_use]
pub fn to_file(records: &[ParkedRecord]) -> String {
    let mut text = String::from(HEADER);
    text.push('\n');
    for record in records {
        text.push_str(&record.to_line());
        text.push('\n');
    }
    text
}

/// The records in a recovery file. The header, blank lines and damaged lines are skipped, so a
/// partly written file still yields every complete line.
#[must_use]
pub fn from_file(text: &str) -> Vec<ParkedRecord> {
    text.lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(ParkedRecord::from_line)
        .collect()
}

/// A name with no tabs or line breaks, so it stays one field.
fn clean(name: &str) -> String {
    name.replace(['\t', '\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::{
        HEADER, ParkedRecord, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE,
        SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SavedPlacement, from_file, off_screen, parking_spot,
        to_file,
    };
    use crate::engine::{Rect, WindowId};

    const PRIMARY: Rect = Rect::new(0, 0, 1920, 1080);
    const LEFT_PORTRAIT: Rect = Rect::new(-1080, -400, 1080, 1920);
    const RIGHT_HIGH: Rect = Rect::new(1920, -200, 2560, 1440);

    #[test]
    fn parking_spot_is_past_every_monitor() {
        assert_eq!(parking_spot(&[PRIMARY]), Some((1920, 0)));
        let all = [PRIMARY, LEFT_PORTRAIT, RIGHT_HIGH];
        assert_eq!(parking_spot(&all), Some((4480, -400)));
        assert_eq!(parking_spot(&[]), None);
    }

    #[test]
    fn a_window_at_the_spot_is_off_screen_whatever_its_size() {
        let all = [PRIMARY, LEFT_PORTRAIT, RIGHT_HIGH];
        let Some((x, y)) = parking_spot(&all) else {
            panic!("no spot");
        };
        for (w, h) in [(1, 1), (800, 600), (5000, 3000)] {
            assert!(off_screen(Rect::new(x, y, w, h), &all), "{w}x{h}");
        }
    }

    #[test]
    fn windows_touching_a_monitor_are_on_screen() {
        assert!(!off_screen(Rect::new(1900, 500, 100, 100), &[PRIMARY]));
        assert!(
            off_screen(Rect::new(1920, 500, 100, 100), &[PRIMARY]),
            "edge only"
        );
        assert!(!off_screen(
            Rect::new(-500, -300, 100, 100),
            &[PRIMARY, LEFT_PORTRAIT]
        ));
    }

    fn record(window: isize, exe: &str) -> ParkedRecord {
        ParkedRecord {
            window: WindowId(window),
            pid: 4242,
            exe: exe.into(),
            class: "Chrome_WidgetWin_1".into(),
            placement: SavedPlacement {
                flags: 2,
                show: 3,
                min: (-1, -1),
                max: (-1, -1),
                normal: Rect::new(-1200, -300, 1432, 746),
            },
        }
    }

    #[test]
    fn records_round_trip_through_the_file() {
        let records = [record(0x1_085c, "chrome.exe"), record(0x7_08a8, "Code.exe")];
        let text = to_file(&records);
        assert!(text.starts_with(HEADER));
        assert_eq!(from_file(&text), records);
        assert_eq!(text.lines().nth(1).map(|l| l.split('\t').count()), Some(14));
    }

    #[test]
    fn names_cannot_break_the_line_format() {
        let odd = record(1, "we\tird\r\n.exe");
        let back = from_file(&to_file(std::slice::from_ref(&odd)));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].exe, "we ird  .exe");
    }

    /// Live runs 1-8: one window disappeared at nearly every other quit. ktwm had been started
    /// hidden, and Windows replaced the first `SW_SHOWNORMAL` it passed to `SetWindowPlacement`
    /// with the process's startup show state, `SW_HIDE` (a "Minimized" shortcut would minimize).
    #[test]
    fn restoring_never_hides_or_activates_a_normal_window() {
        let shown = |show| {
            SavedPlacement {
                show,
                ..SavedPlacement::default()
            }
            .restore_show()
        };
        assert_eq!(shown(SW_SHOWNORMAL), SW_SHOWNOACTIVATE);
        assert_eq!(shown(SW_SHOWMINIMIZED), SW_SHOWMINNOACTIVE);
        assert_eq!(
            shown(SW_SHOWMAXIMIZED),
            SW_SHOWMAXIMIZED,
            "maximizing always activates"
        );
        for odd in [0, 5, 9, 10, 99] {
            assert_eq!(shown(odd), SW_SHOWNOACTIVATE, "show command {odd}");
        }
    }

    #[test]
    fn damaged_lines_are_skipped() {
        let good = record(0x10, "a.exe").to_line();
        let cut = &good[..good.len() - 3];
        let text = format!("{HEADER}\r\n{good}\r\n\nnot a record\n0x11\t1\n{cut}");
        assert_eq!(from_file(&text), [record(0x10, "a.exe")]);
    }
}
