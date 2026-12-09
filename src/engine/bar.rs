//! The workspace bar: a dock across the top of each monitor's work area, edge to edge, listing
//! the shown workspace and every workspace that holds windows (`docs/controls.md` › Workspace
//! bar). Pure arithmetic; `src/win32/bar.rs` creates and paints the windows.
//!
//! The bar takes the top of the work area ([`split`]); the tiles keep their usual gap below it.
//! Its labels sit side by side in the middle of the bar.

use super::geometry::Rect;
use super::workspace::Workspace;

/// The bar's height at 100% scaling (96 DPI), in pixels.
pub const BAR_HEIGHT: i32 = 24;

/// The DPI at which sizes are given: 100% scaling.
const BASE_DPI: u32 = 96;

/// The bar's height on a monitor of `dpi`, rounded to the nearest pixel. A DPI of 0 (unknown)
/// counts as 100%.
#[must_use]
pub fn height_for_dpi(dpi: u32) -> i32 {
    scale(BAR_HEIGHT, dpi)
}

/// `px` at 96 DPI scaled to `dpi`, rounded to the nearest pixel; 0 (unknown) means 96.
#[must_use]
pub fn scale(px: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { BASE_DPI } else { dpi };
    let scaled = (i64::from(px) * i64::from(dpi) + i64::from(BASE_DPI / 2)) / i64::from(BASE_DPI);
    i32::try_from(scaled).unwrap_or(i32::MAX)
}

/// Splits a monitor's work area into the bar (the top `height` pixels, edge to edge) and the area
/// left to tile below it. The bar never takes more than the whole work area.
#[must_use]
pub fn split(work_area: Rect, height: i32) -> (Rect, Rect) {
    let height = height.clamp(0, work_area.h.max(0));
    let bar = Rect::new(work_area.x, work_area.y, work_area.w, height);
    let tiles = Rect::new(
        work_area.x,
        work_area.y + height,
        work_area.w,
        work_area.h - height,
    );
    (bar, tiles)
}

/// One workspace number on the bar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Label {
    pub workspace: Workspace,
    /// The workspace the monitor shows: drawn highlighted.
    pub shown: bool,
}

/// The labels for one monitor: the shown workspace and every occupied one, in number order.
#[must_use]
pub fn labels(shown: Workspace, occupied: &[Workspace]) -> Vec<Label> {
    Workspace::all()
        .filter(|ws| *ws == shown || occupied.contains(ws))
        .map(|workspace| Label {
            workspace,
            shown: workspace == shown,
        })
        .collect()
}

/// Where a monitor's bar goes and where its labels go inside it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bar {
    /// The bar, in screen coordinates.
    pub rect: Rect,
    /// One square cell per label, relative to the bar's top-left corner.
    pub cells: Vec<Rect>,
}

/// Lays out `count` labels on a bar at `rect` (from [`split`]): square cells as tall as the bar,
/// side by side, the group centered in the bar. Labels that do not fit with at least `inset`
/// pixels to spare at each end (the layout gap) are left out.
#[must_use]
pub fn place(rect: Rect, count: usize, inset: i32) -> Bar {
    let side = rect.h.max(0);
    let room = rect.w - 2 * inset.max(0);
    let fit = if side > 0 && room > 0 { room / side } else { 0 };
    let n = i32::try_from(count).unwrap_or(i32::MAX).min(fit);
    let start = (rect.w - n * side) / 2;
    Bar {
        rect,
        cells: (0..n)
            .map(|i| Rect::new(start + i * side, 0, side, side))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::{BAR_HEIGHT, Label, height_for_dpi, labels, place, scale, split};
    use crate::engine::{Rect, Workspace};

    fn ws(n: u8) -> Workspace {
        Workspace::from_number(n).unwrap_or_default()
    }

    #[test]
    fn height_scales_with_dpi() {
        assert_eq!(height_for_dpi(96), BAR_HEIGHT);
        assert_eq!(height_for_dpi(0), BAR_HEIGHT);
        assert_eq!(height_for_dpi(120), 30);
        assert_eq!(height_for_dpi(144), 36);
        assert_eq!(height_for_dpi(168), 42);
        assert_eq!(scale(9, 120), 11); // 11.25 rounds down
        assert_eq!(scale(10, 120), 13); // 12.5 rounds up
    }

    #[test]
    fn bar_takes_the_top_edge_to_edge_and_tiles_get_the_rest() {
        let work = Rect::new(-1920, 100, 1920, 1032);
        let (bar, tiles) = split(work, 24);
        assert_eq!(bar, Rect::new(-1920, 100, 1920, 24));
        assert_eq!(tiles, Rect::new(-1920, 124, 1920, 1008));
        assert_eq!(tiles.bottom(), work.bottom());
    }

    #[test]
    fn bar_never_exceeds_the_work_area() {
        let work = Rect::new(0, 0, 800, 20);
        assert_eq!(split(work, 24), (work, Rect::new(0, 20, 800, 0)));
        assert_eq!(split(work, -5), (Rect::new(0, 0, 800, 0), work));
    }

    #[test]
    fn labels_list_the_shown_and_occupied_workspaces_in_order() {
        let got = labels(ws(4), &[ws(7), ws(2), ws(4)]);
        let want = vec![
            Label {
                workspace: ws(2),
                shown: false,
            },
            Label {
                workspace: ws(4),
                shown: true,
            },
            Label {
                workspace: ws(7),
                shown: false,
            },
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn an_empty_shown_workspace_still_gets_a_label() {
        let got = labels(ws(9), &[ws(1)]);
        let numbers: Vec<(u8, bool)> = got
            .iter()
            .map(|l| (l.workspace.number(), l.shown))
            .collect();
        assert_eq!(numbers, vec![(1, false), (9, true)]);
        assert_eq!(labels(ws(1), &[]).len(), 1);
    }

    #[test]
    fn labels_are_centered_in_the_bar() {
        let bar = place(Rect::new(1920, 0, 1920, 24), 3, 8);
        assert_eq!(bar.rect, Rect::new(1920, 0, 1920, 24));
        assert_eq!(
            bar.cells,
            vec![
                Rect::new(924, 0, 24, 24),
                Rect::new(948, 0, 24, 24),
                Rect::new(972, 0, 24, 24),
            ]
        );
    }

    #[test]
    fn labels_stay_centered_as_the_list_changes() {
        let rect = Rect::new(0, 0, 1000, 24);
        for count in 1..=9 {
            let cells = place(rect, count, 8).cells;
            let (first, last) = (cells[0], cells[count - 1]);
            assert!(
                (first.x - (rect.w - last.right())).abs() <= 1,
                "{count} labels"
            );
        }
    }

    #[test]
    fn labels_that_do_not_fit_are_dropped() {
        assert_eq!(place(Rect::new(0, 0, 64, 24), 9, 8).cells.len(), 2);
        assert!(place(Rect::new(0, 0, 1920, 0), 3, 8).cells.is_empty());
        assert!(place(Rect::new(0, 0, 10, 24), 3, 8).cells.is_empty());
    }
}
