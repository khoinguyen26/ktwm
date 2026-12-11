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

impl Label {
    /// How many squares wide its cell is: one for a number, two for `RDP`.
    #[must_use]
    pub const fn squares(self) -> i32 {
        if self.workspace.is_remote() { 2 } else { 1 }
    }
}

/// Lays out `labels` on a bar at `rect` (from [`split`]): cells as tall as the bar, square for a
/// number and two squares wide for `RDP` ([`Label::squares`]), side by side, the group centered in
/// the bar. Labels that do not fit with at least `inset` pixels to spare at each end (the layout
/// gap) are left out, from the end.
#[must_use]
pub fn place(rect: Rect, labels: &[Label], inset: i32) -> Bar {
    let side = rect.h.max(0);
    let room = rect.w - 2 * inset.max(0);
    let mut widths = Vec::with_capacity(labels.len());
    let mut used = 0;
    for label in labels {
        let width = side * label.squares();
        if side == 0 || used + width > room {
            break;
        }
        used += width;
        widths.push(width);
    }
    let mut x = (rect.w - used) / 2;
    let cells = widths
        .into_iter()
        .map(|width| {
            let cell = Rect::new(x, 0, width, side);
            x += width;
            cell
        })
        .collect();
    Bar { rect, cells }
}

/// How a label is drawn (`docs/design/clickable-bar.md` › Hover and press).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Look {
    /// Grey text on the bar.
    Plain,
    /// The pointer is over it: white text on a dim block.
    Hover,
    /// The left button is down on it and the pointer still over it: a brighter block. Releasing
    /// now clicks it.
    Pressed,
    /// The workspace the monitor shows: white text on the brightest block, whatever the mouse
    /// does (clicking it does nothing).
    Shown,
}

/// How `label` is drawn when the pointer is over the label `hovered` (if any) and the left button
/// went down on the label `pressed` (if any) of the same bar. While the button is down only the
/// pressed label lights up, and only while the pointer is still over it: sliding off shows that
/// releasing will not click.
#[must_use]
pub fn look(label: Label, hovered: Option<Workspace>, pressed: Option<Workspace>) -> Look {
    let under = hovered == Some(label.workspace);
    if label.shown {
        Look::Shown
    } else if pressed.is_some() {
        if under && pressed == hovered {
            Look::Pressed
        } else {
            Look::Plain
        }
    } else if under {
        Look::Hover
    } else {
        Look::Plain
    }
}

/// The workspace whose cell holds the point `(x, y)`, relative to the bar's top-left corner, as
/// the bar receives a click. `cells` pairs each placed cell with its label. A cell covers its
/// left and top edges but not its right and bottom ones, so cells side by side never share a
/// pixel.
#[must_use]
pub fn hit(cells: &[(Rect, Label)], x: i32, y: i32) -> Option<Workspace> {
    cells
        .iter()
        .find(|(cell, _)| x >= cell.x && x < cell.right() && y >= cell.y && y < cell.bottom())
        .map(|(_, label)| label.workspace)
}

#[cfg(test)]
mod tests {
    use super::{BAR_HEIGHT, Label, Look, height_for_dpi, hit, labels, look, place, scale, split};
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

    /// `count` labels for workspaces 1, 2, 3...
    fn numbers(count: usize) -> Vec<Label> {
        (1..=9)
            .take(count)
            .map(|n| Label {
                workspace: ws(n),
                shown: false,
            })
            .collect()
    }

    #[test]
    fn labels_are_centered_in_the_bar() {
        let bar = place(Rect::new(1920, 0, 1920, 24), &numbers(3), 8);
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
            let cells = place(rect, &numbers(count), 8).cells;
            let (first, last) = (cells[0], cells[count - 1]);
            assert!(
                (first.x - (rect.w - last.right())).abs() <= 1,
                "{count} labels"
            );
        }
    }

    #[test]
    fn labels_that_do_not_fit_are_dropped() {
        assert_eq!(
            place(Rect::new(0, 0, 64, 24), &numbers(9), 8).cells.len(),
            2
        );
        assert!(
            place(Rect::new(0, 0, 1920, 0), &numbers(3), 8)
                .cells
                .is_empty()
        );
        assert!(
            place(Rect::new(0, 0, 10, 24), &numbers(3), 8)
                .cells
                .is_empty()
        );
    }

    #[test]
    fn the_remote_workspace_comes_last_in_a_double_cell() {
        let got = labels(Workspace::REMOTE, &[ws(2)]);
        let shown: Vec<(String, bool)> = got
            .iter()
            .map(|l| (l.workspace.to_string(), l.shown))
            .collect();
        assert_eq!(shown, vec![("2".into(), false), ("RDP".into(), true)]);
        let bar = place(Rect::new(0, 0, 1000, 24), &got, 8);
        assert_eq!(
            bar.cells,
            vec![Rect::new(464, 0, 24, 24), Rect::new(488, 0, 48, 24)]
        );
        // Room for one square only: RDP is dropped rather than squeezed.
        assert_eq!(place(Rect::new(0, 0, 60, 24), &got, 8).cells.len(), 1);
    }

    #[test]
    fn a_click_finds_the_label_under_it() {
        let got = labels(ws(4), &[ws(2), Workspace::REMOTE]);
        let bar = place(Rect::new(0, 0, 1000, 24), &got, 8);
        let cells: Vec<(Rect, Label)> = bar.cells.into_iter().zip(got).collect();
        // Cells: 2 at 452..476, 4 at 476..500, RDP at 500..548.
        assert_eq!(hit(&cells, 452, 0), Some(ws(2)));
        assert_eq!(hit(&cells, 475, 23), Some(ws(2)));
        assert_eq!(hit(&cells, 476, 12), Some(ws(4)));
        assert_eq!(hit(&cells, 547, 12), Some(Workspace::REMOTE));
    }

    #[test]
    fn a_click_beside_the_labels_finds_nothing() {
        let got = labels(ws(1), &[]);
        let bar = place(Rect::new(0, 0, 1000, 24), &got, 8);
        let cells: Vec<(Rect, Label)> = bar.cells.into_iter().zip(got).collect();
        // One cell at 488..512.
        assert_eq!(hit(&cells, 488, 12), Some(ws(1)));
        assert_eq!(hit(&cells, 500, 24), None);
        assert_eq!(hit(&cells, 500, -1), None);
        assert_eq!(hit(&cells, 487, 12), None);
        assert_eq!(hit(&cells, 512, 12), None);
        assert_eq!(hit(&[], 0, 0), None);
    }

    #[test]
    fn hovering_lights_up_the_label_under_the_pointer() {
        let two = Label {
            workspace: ws(2),
            shown: false,
        };
        assert_eq!(look(two, None, None), Look::Plain);
        assert_eq!(look(two, Some(ws(2)), None), Look::Hover);
        assert_eq!(look(two, Some(ws(3)), None), Look::Plain);
    }

    #[test]
    fn a_pressed_label_lights_up_only_while_the_pointer_stays_on_it() {
        let two = Label {
            workspace: ws(2),
            shown: false,
        };
        assert_eq!(look(two, Some(ws(2)), Some(ws(2))), Look::Pressed);
        // Slid off the bar, or onto another label: releasing will not click.
        assert_eq!(look(two, None, Some(ws(2))), Look::Plain);
        assert_eq!(look(two, Some(ws(3)), Some(ws(2))), Look::Plain);
        // Pressed elsewhere and slid onto this one: no hover either.
        assert_eq!(look(two, Some(ws(2)), Some(ws(3))), Look::Plain);
    }

    #[test]
    fn the_shown_workspace_ignores_the_mouse() {
        let shown = Label {
            workspace: ws(4),
            shown: true,
        };
        assert_eq!(look(shown, None, None), Look::Shown);
        assert_eq!(look(shown, Some(ws(4)), None), Look::Shown);
        assert_eq!(look(shown, Some(ws(4)), Some(ws(4))), Look::Shown);
    }
}
