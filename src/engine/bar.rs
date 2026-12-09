//! The workspace bar: a rounded bar across the top of each monitor's work area, listing the
//! shown workspace and every workspace that holds windows (`docs/controls.md` › Workspace bar).
//! Pure arithmetic; `src/win32/bar.rs` creates and paints the windows.
//!
//! The top of each work area is a **strip** kept free of tiles: one layout gap, then the bar.
//! The bar sits at the bottom of the strip, one gap in from each side, so it floats like a tile
//! of its own: one gap from the screen edges, one gap above the tiles, and lined up with them.
//! Its labels start at its left end.

use super::geometry::Rect;
use super::workspace::Workspace;

/// The bar's height at 100% scaling (96 DPI), in pixels.
pub const BAR_HEIGHT: i32 = 24;

/// Space between the bar's ends and its first and last label, at 96 DPI.
pub const BAR_PADDING: i32 = 4;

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

/// Splits a monitor's work area into the strip kept for the bar (the top `height` pixels) and
/// the area left to tile below it. The strip never takes more than the whole work area.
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

/// Places a bar `height` tall for `count` labels in `strip` (from [`split`]): across the strip
/// at its bottom, `margin` (the layout gap) in from each side, with square cells side by side
/// from `padding` in from its left end. Labels that do not fit are left out.
#[must_use]
pub fn place(strip: Rect, count: usize, height: i32, padding: i32, margin: i32) -> Bar {
    let side = height.clamp(0, strip.h.max(0));
    let padding = padding.max(0);
    let margin = margin.clamp(0, strip.w.max(0) / 2);
    let w = strip.w.max(0) - 2 * margin;
    let room = w - 2 * padding;
    let fit = if side > 0 && room > 0 { room / side } else { 0 };
    let n = i32::try_from(count).unwrap_or(i32::MAX).min(fit);
    Bar {
        rect: Rect::new(strip.x + margin, strip.bottom() - side, w, side),
        cells: (0..n)
            .map(|i| Rect::new(padding + i * side, 0, side, side))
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
    fn strip_takes_the_top_and_tiles_get_the_rest() {
        let work = Rect::new(-1920, 100, 1920, 1032);
        let (strip, tiles) = split(work, 32);
        assert_eq!(strip, Rect::new(-1920, 100, 1920, 32));
        assert_eq!(tiles, Rect::new(-1920, 132, 1920, 1000));
        assert_eq!(tiles.bottom(), work.bottom());
    }

    #[test]
    fn strip_never_exceeds_the_work_area() {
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
    fn bar_spans_the_strip_one_gap_in_with_labels_from_the_left() {
        // Strip: an 8 px gap above a 24 px bar.
        let strip = Rect::new(1920, 0, 1920, 32);
        let bar = place(strip, 3, 24, 4, 8);
        assert_eq!(bar.rect, Rect::new(1928, 8, 1904, 24));
        assert_eq!(
            bar.cells,
            vec![
                Rect::new(4, 0, 24, 24),
                Rect::new(28, 0, 24, 24),
                Rect::new(52, 0, 24, 24),
            ]
        );
        assert_eq!(bar.rect.bottom(), strip.bottom());
    }

    #[test]
    fn bar_lines_up_with_the_tiles() {
        // The tiles below are inset by the same gap, so their outer edges match the bar's.
        let work = Rect::new(0, 0, 1920, 1160);
        let (strip, tiles) = split(work, 8 + 24);
        let bar = place(strip, 1, 24, 4, 8).rect;
        let inner = tiles.inset(8);
        assert_eq!((bar.x, bar.right()), (inner.x, inner.right()));
        assert_eq!(inner.y - bar.bottom(), 8);
    }

    #[test]
    fn bar_keeps_its_width_as_labels_change() {
        let strip = Rect::new(0, 0, 1000, 32);
        assert_eq!(
            place(strip, 1, 24, 4, 8).rect,
            place(strip, 9, 24, 4, 8).rect
        );
    }

    #[test]
    fn labels_that_do_not_fit_are_dropped() {
        let bar = place(Rect::new(0, 0, 76, 32), 9, 24, 4, 8);
        assert_eq!(bar.rect.w, 60);
        assert_eq!(bar.cells.len(), 2);
        assert!(
            place(Rect::new(0, 0, 1920, 0), 3, 24, 4, 8)
                .cells
                .is_empty()
        );
        assert_eq!(place(Rect::new(0, 0, 10, 32), 3, 24, 4, 8).rect.w, 0);
    }
}
