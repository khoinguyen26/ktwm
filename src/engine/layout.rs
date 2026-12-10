//! Tiling layouts: pure arithmetic from a monitor's work area and each window's known minimum
//! size to one rect per window. See `docs/controls.md` › Layout for the user-facing description.
//!
//! The default [`LayoutMode::Auto`] picks by window count:
//!
//! - 1–3 windows: **dwindle**. The first window fills the area, and each further window splits
//!   the last tile in two along its longer side, taking the right or bottom part. The first split
//!   gives the master (window 0) [`MasterRatio`] of the area; every later split is even.
//! - 4 or more ([`GRID_FROM`]): a **grid** of two lines across the area's shorter side (two rows
//!   on a landscape monitor, two columns on a portrait one). The first line holds half the
//!   windows (rounded down), the second the rest: 4 → 2+2, 5 → 2+3, 6 → 3+3.
//!
//! [`LayoutMode::Dwindle`] (`Alt+Shift+T`) uses dwindle at every count.
//!
//! Lengths are split evenly (by the ratio for the first dwindle split), except that a window with
//! a known minimum gets at least that, taken from its neighbours, whenever all the minimums fit.
//! Minimums move where a split falls but never turn it: the direction of every split comes from
//! the area alone.

use std::fmt;

use super::geometry::{Rect, Size};

/// Default space between windows, and between windows and the work-area edge, in pixels.
pub const DEFAULT_GAP: i32 = 8;

/// From this many windows on, the layout is a grid instead of dwindle.
pub const GRID_FROM: usize = 4;

/// The master's share of the first split (of the area's longer side), in whole percent, kept
/// within [`MasterRatio::MIN`]..=[`MasterRatio::MAX`]. Whole percent keeps the arithmetic exact.
/// Only dwindle uses it (2–3 windows, or any count in [`LayoutMode::Dwindle`]).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct MasterRatio(u8);

impl MasterRatio {
    pub const MIN: u8 = 20;
    pub const MAX: u8 = 80;
    /// How much `Alt+Shift+H` / `Alt+Shift+L` change the ratio.
    pub const STEP: u8 = 5;
    pub const DEFAULT: Self = Self(50);

    /// A ratio of `percent`, clamped into `MIN..=MAX`.
    #[must_use]
    pub const fn new(percent: u8) -> Self {
        if percent < Self::MIN {
            Self(Self::MIN)
        } else if percent > Self::MAX {
            Self(Self::MAX)
        } else {
            Self(percent)
        }
    }

    #[must_use]
    pub const fn percent(self) -> u8 {
        self.0
    }

    /// One step larger, stopping at `MAX`.
    #[must_use]
    pub const fn grow(self) -> Self {
        Self::new(self.0.saturating_add(Self::STEP))
    }

    /// One step smaller, stopping at `MIN`.
    #[must_use]
    pub const fn shrink(self) -> Self {
        Self::new(self.0.saturating_sub(Self::STEP))
    }
}

impl Default for MasterRatio {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Which layout [`tile`] uses. `Alt+Shift+T` steps to the [`next`](Self::next) one, on every
/// monitor at once.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum LayoutMode {
    /// Dwindle for 1–3 windows, a grid from [`GRID_FROM`] on.
    #[default]
    Auto,
    /// Dwindle at every window count.
    Dwindle,
}

impl LayoutMode {
    /// The mode `Alt+Shift+T` switches to, wrapping.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Dwindle,
            Self::Dwindle => Self::Auto,
        }
    }
}

/// How ktwm reports the mode when it changes.
impl fmt::Display for LayoutMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Auto => "dwindle for 1-3 windows, grid from 4",
            Self::Dwindle => "dwindle",
        })
    }
}

/// Tunables for [`tile`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LayoutParams {
    pub mode: LayoutMode,
    pub ratio: MasterRatio,
    /// Pixels between windows and around the edge. Negative values are treated as 0.
    pub gap: i32,
}

impl Default for LayoutParams {
    fn default() -> Self {
        Self {
            mode: LayoutMode::Auto,
            ratio: MasterRatio::DEFAULT,
            gap: DEFAULT_GAP,
        }
    }
}

/// Tiles one window per entry of `minimums` (each window's known minimum visible size; zero for
/// none) into `area`, a monitor's work area.
///
/// Returns one rect per window in layout order: index 0 is the master (the left or top part of
/// the first split, or the first cell of the grid), then each later window in the part left over
/// by the one before, or along the grid's first line and then its second. Gaps separate windows
/// from each other and from the edge, and the rects cover the area exactly up to them: no pixel
/// is lost to rounding.
///
/// If the gaps leave a window no room, the layout is recomputed without gaps. Every rect is at
/// least 1×1 even when there are more windows than the area can hold; those tiny rects may
/// overlap.
#[must_use]
pub fn tile(area: Rect, params: LayoutParams, minimums: &[Size]) -> Vec<Rect> {
    if minimums.is_empty() {
        return Vec::new();
    }
    let gap = params.gap.max(0);
    let mut rects = place(area, gap, params, minimums);
    if gap > 0 && !rects.iter().all(|r| r.is_visible()) {
        rects = place(area, 0, params, minimums);
    }
    for r in &mut rects {
        r.w = r.w.max(1);
        r.h = r.h.max(1);
    }
    rects
}

/// Which way a split cuts a region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Axis {
    /// Side by side: the split divides the width.
    Width,
    /// One above the other: the split divides the height.
    Height,
}

impl Axis {
    /// Splits along the longer side; a square splits side by side.
    const fn of(region: Rect) -> Self {
        if region.w >= region.h {
            Self::Width
        } else {
            Self::Height
        }
    }

    const fn length(self, size: Size) -> i32 {
        match self {
            Self::Width => size.w,
            Self::Height => size.h,
        }
    }
}

/// An even split, for every split after the first.
const HALF: u8 = 50;

fn place(area: Rect, gap: i32, params: LayoutParams, minimums: &[Size]) -> Vec<Rect> {
    let inner = area.inset(gap);
    if params.mode == LayoutMode::Dwindle || minimums.len() < GRID_FROM {
        dwindle(inner, gap, params.ratio, minimums)
    } else if Axis::of(inner) == Axis::Width {
        two_rows(inner, gap, minimums)
    } else {
        // Two columns: the two-row grid of the area turned on its side, turned back.
        let turned: Vec<Size> = minimums.iter().map(|m| Size::new(m.h, m.w)).collect();
        two_rows(turn(inner), gap, &turned)
            .into_iter()
            .map(turn)
            .collect()
    }
}

/// `r` mirrored across the diagonal: x and y swap, and so do width and height.
const fn turn(r: Rect) -> Rect {
    Rect::new(r.y, r.x, r.h, r.w)
}

fn dwindle(inner: Rect, gap: i32, ratio: MasterRatio, minimums: &[Size]) -> Vec<Rect> {
    let percents: Vec<u8> = (0..minimums.len().saturating_sub(1))
        .map(|i| if i == 0 { ratio.percent() } else { HALF })
        .collect();

    // The direction of each split, from the area alone.
    let mut axes = Vec::with_capacity(percents.len());
    let mut region = inner;
    for &percent in &percents {
        let axis = Axis::of(region);
        axes.push(axis);
        region = cut(region, axis, gap, percent, 0, 0).1;
    }

    // needs[i]: the least size of the region holding windows i.., from the last window back.
    let mut needs = vec![Size::default(); minimums.len()];
    let mut need = Size::default();
    for (i, m) in minimums.iter().enumerate().rev() {
        let m = Size::new(m.w.max(0), m.h.max(0));
        need = match axes.get(i) {
            None => m,
            Some(Axis::Width) => Size::new(
                m.w.saturating_add(gap).saturating_add(need.w),
                m.h.max(need.h),
            ),
            Some(Axis::Height) => Size::new(
                m.w.max(need.w),
                m.h.saturating_add(gap).saturating_add(need.h),
            ),
        };
        needs[i] = need;
    }

    let mut rects = Vec::with_capacity(minimums.len());
    let mut region = inner;
    for (i, (&axis, &percent)) in axes.iter().zip(&percents).enumerate() {
        let (first, rest) = cut(
            region,
            axis,
            gap,
            percent,
            axis.length(minimums[i]),
            axis.length(needs[i + 1]),
        );
        rects.push(first);
        region = rest;
    }
    rects.push(region);
    rects
}

/// Cuts `region` in two along `axis`, `gap` apart: the first part (left or top) gets `percent`
/// of the usable length, moved only as far as needed to respect both minimums, when both fit.
fn cut(region: Rect, axis: Axis, gap: i32, percent: u8, min_a: i32, min_b: i32) -> (Rect, Rect) {
    let total = match axis {
        Axis::Width => region.w,
        Axis::Height => region.h,
    };
    let usable = total - gap;
    let (min_a, min_b) = (min_a.max(0), min_b.max(0));
    let mut a = usable * i32::from(percent) / 100;
    if min_a.saturating_add(min_b) <= usable {
        a = a.clamp(min_a, usable - min_b);
    }
    let b = usable - a;
    let Rect { x, y, w, h } = region;
    match axis {
        Axis::Width => (Rect::new(x, y, a, h), Rect::new(x + a + gap, y, b, h)),
        Axis::Height => (Rect::new(x, y, w, a), Rect::new(x, y + a + gap, w, b)),
    }
}

fn two_rows(inner: Rect, gap: i32, minimums: &[Size]) -> Vec<Rect> {
    let (top, bottom) = minimums.split_at(minimums.len() / 2);
    let rows = [top, bottom];
    let row_minimums: Vec<i32> = rows
        .iter()
        .map(|row| row.iter().map(|m| m.h).max().unwrap_or(0))
        .collect();

    let mut rects = Vec::with_capacity(minimums.len());
    let mut y = inner.y;
    for (row, h) in rows
        .into_iter()
        .zip(distribute(inner.h, gap, &row_minimums))
    {
        let widths: Vec<i32> = row.iter().map(|m| m.w).collect();
        let mut x = inner.x;
        for w in distribute(inner.w, gap, &widths) {
            rects.push(Rect::new(x, y, w, h));
            x += w + gap;
        }
        y += h + gap;
    }
    rects
}

/// Splits `total` pixels into one length per entry of `minimums`, separated by `gap`.
///
/// Lengths are as equal as possible (the remainder goes to the first ones), except that every
/// length is at least its minimum: parts whose minimum exceeds their share get exactly their
/// minimum and the rest is shared again among the others. The lengths plus gaps add up to
/// `total` exactly. When the minimums together do not fit, they are ignored: an even split keeps
/// every window on screen, overlapping where apps refuse to shrink.
pub(super) fn distribute(total: i32, gap: i32, minimums: &[i32]) -> Vec<i32> {
    let n = minimums.len();
    if n == 0 {
        return Vec::new();
    }
    let parts = i32::try_from(n).unwrap_or(i32::MAX);
    let available = total
        .saturating_sub(gap.saturating_mul(parts.saturating_sub(1)))
        .max(0);
    let needed: i64 = minimums.iter().map(|&m| i64::from(m.max(0))).sum();
    if needed > i64::from(available) {
        return even(available, n);
    }

    let mut lengths: Vec<Option<i32>> = vec![None; n];
    loop {
        let fixed: i32 = lengths.iter().flatten().sum();
        let free: Vec<usize> = (0..n).filter(|&i| lengths[i].is_none()).collect();
        if free.is_empty() {
            break;
        }
        let shares = even(available - fixed, free.len());
        let bumped: Vec<usize> = free
            .iter()
            .zip(&shares)
            .filter(|&(&i, &share)| minimums[i] > share)
            .map(|(&i, _)| i)
            .collect();
        if bumped.is_empty() {
            for (&i, share) in free.iter().zip(shares) {
                lengths[i] = Some(share);
            }
            break;
        }
        for i in bumped {
            lengths[i] = Some(minimums[i]);
        }
    }
    lengths.into_iter().map(|l| l.unwrap_or(0)).collect()
}

/// `total` split into `parts` lengths differing by at most one, the longer ones first.
fn even(total: i32, parts: usize) -> Vec<i32> {
    let n = i32::try_from(parts).unwrap_or(i32::MAX).max(1);
    let total = total.max(0);
    let (base, extra) = (total / n, total % n);
    (0..n).map(|i| base + i32::from(i < extra)).collect()
}

#[cfg(test)]
mod tests;
