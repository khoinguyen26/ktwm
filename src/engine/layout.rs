//! Tiling layouts: pure arithmetic from a monitor's work area and each window's known minimum
//! size to one rect per window. See `docs/controls.md` › Layout for the user-facing description.
//!
//! - 1 window fills the area.
//! - 2–3 windows: **master/stack**. The master takes the left [`MasterRatio`] of the width; the
//!   rest share the right column, top to bottom.
//! - 4 or more ([`ROWS_FROM`]): **two rows** of equal height. The top row holds half the windows
//!   (rounded down), the bottom row the rest: 4 → 2+2, 5 → 2+3, 6 → 3+3.
//!
//! Lengths are split as evenly as possible, except that a window with a known minimum size gets
//! at least that, taken from its neighbours, whenever all the minimums fit.

use super::geometry::{Rect, Size};

/// Default space between windows, and between windows and the work-area edge, in pixels.
pub const DEFAULT_GAP: i32 = 8;

/// From this many windows on, the layout is two rows instead of master/stack.
pub const ROWS_FROM: usize = 4;

/// The master column's share of the usable width, in whole percent, kept within
/// [`MasterRatio::MIN`]..=[`MasterRatio::MAX`]. Whole percent keeps the arithmetic exact. Only
/// the master/stack layout (2–3 windows) uses it.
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

/// Tunables for [`tile`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LayoutParams {
    pub ratio: MasterRatio,
    /// Pixels between windows and around the edge. Negative values are treated as 0.
    pub gap: i32,
}

impl Default for LayoutParams {
    fn default() -> Self {
        Self {
            ratio: MasterRatio::DEFAULT,
            gap: DEFAULT_GAP,
        }
    }
}

/// Tiles one window per entry of `minimums` (each window's known minimum visible size; zero for
/// none) into `area`, a monitor's work area.
///
/// Returns one rect per window in layout order: index 0 is the master (left column, or top-left
/// cell), then the stack top to bottom, or the rows left to right. Gaps separate windows from
/// each other and from the edge, and the rects cover the area exactly up to them: no pixel is
/// lost to rounding.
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
    let mut rects = place(area, gap, params.ratio, minimums);
    if gap > 0 && !rects.iter().all(|r| r.is_visible()) {
        rects = place(area, 0, params.ratio, minimums);
    }
    for r in &mut rects {
        r.w = r.w.max(1);
        r.h = r.h.max(1);
    }
    rects
}

fn place(area: Rect, gap: i32, ratio: MasterRatio, minimums: &[Size]) -> Vec<Rect> {
    let inner = area.inset(gap);
    match minimums.len() {
        1 => vec![inner],
        n if n < ROWS_FROM => master_stack(inner, gap, ratio, minimums),
        _ => two_rows(inner, gap, minimums),
    }
}

fn master_stack(inner: Rect, gap: i32, ratio: MasterRatio, minimums: &[Size]) -> Vec<Rect> {
    let (master, stack) = minimums.split_at(1);
    let stack_min_w = stack.iter().map(|m| m.w).max().unwrap_or(0);
    let (master_w, stack_w) = split_ratio(inner.w, gap, ratio, master[0].w, stack_min_w);
    let stack_x = inner.x + master_w + gap;

    let mut rects = Vec::with_capacity(minimums.len());
    rects.push(Rect::new(inner.x, inner.y, master_w, inner.h));
    let heights: Vec<i32> = stack.iter().map(|m| m.h).collect();
    let mut y = inner.y;
    for h in distribute(inner.h, gap, &heights) {
        rects.push(Rect::new(stack_x, y, stack_w, h));
        y += h + gap;
    }
    rects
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

/// Splits `total` pixels between two parts separated by `gap`: the first gets `ratio` of it,
/// moved only as far as needed to respect both minimums, when both fit.
fn split_ratio(total: i32, gap: i32, ratio: MasterRatio, min_a: i32, min_b: i32) -> (i32, i32) {
    let usable = total - gap;
    let mut a = usable * i32::from(ratio.percent()) / 100;
    if min_a.max(0) + min_b.max(0) <= usable {
        a = a.clamp(min_a.max(0), usable - min_b.max(0));
    }
    (a, usable - a)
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
