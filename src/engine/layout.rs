//! Master/stack layout: pure arithmetic from a window count and a monitor's work area to one rect
//! per window. See `docs/controls.md` › Layout for the user-facing description.

use super::geometry::Rect;

/// Default space between windows, and between windows and the work-area edge, in pixels.
pub const DEFAULT_GAP: i32 = 8;

/// The master column's share of the usable width, in whole percent, kept within
/// [`MasterRatio::MIN`]..=[`MasterRatio::MAX`]. Whole percent keeps the arithmetic exact.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct MasterRatio(u8);

impl MasterRatio {
    pub const MIN: u8 = 20;
    pub const MAX: u8 = 80;
    /// How much `Alt+Shift+H` / `Alt+Shift+L` change the ratio.
    pub const STEP: u8 = 5;
    pub const DEFAULT: Self = Self(55);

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

/// Tunables for [`master_stack`].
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

/// Tiles `count` windows into `area` (a monitor's work area).
///
/// Returns one rect per window in layout order: index 0 is the master (left column), the rest
/// are the stack (right column) from top to bottom. One window fills the area. Gaps separate
/// windows from each other and from the edge, and the rects cover the area exactly up to them: no
/// pixel is lost to rounding.
///
/// If the gaps leave a window no room, the layout is recomputed without gaps. Every rect is at
/// least 1×1 even when `count` exceeds what the area can hold; those tiny rects may overlap.
#[must_use]
pub fn master_stack(count: usize, area: Rect, params: LayoutParams) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let gap = params.gap.max(0);
    let mut rects = place(count, area, gap, params.ratio);
    if gap > 0 && !rects.iter().all(|r| r.is_visible()) {
        rects = place(count, area, 0, params.ratio);
    }
    for r in &mut rects {
        r.w = r.w.max(1);
        r.h = r.h.max(1);
    }
    rects
}

fn place(count: usize, area: Rect, gap: i32, ratio: MasterRatio) -> Vec<Rect> {
    let inner = area.inset(gap);
    if count == 1 {
        return vec![inner];
    }

    let usable_w = inner.w - gap;
    let master_w = usable_w * i32::from(ratio.percent()) / 100;
    let stack_w = usable_w - master_w;
    let stack_x = inner.x + master_w + gap;

    let mut rects = Vec::with_capacity(count);
    rects.push(Rect::new(inner.x, inner.y, master_w, inner.h));
    let mut y = inner.y;
    for h in split(inner.h, count - 1, gap) {
        rects.push(Rect::new(stack_x, y, stack_w, h));
        y += h + gap;
    }
    rects
}

/// Splits `total` pixels into `parts` lengths separated by `gap`, giving the remainder to the
/// first parts so the lengths plus gaps add up to `total` exactly (when it is large enough).
fn split(total: i32, parts: usize, gap: i32) -> Vec<i32> {
    let n = i32::try_from(parts).unwrap_or(i32::MAX);
    let available = total
        .saturating_sub(gap.saturating_mul(n.saturating_sub(1)))
        .max(0);
    let base = available / n;
    let extra = available % n;
    (0..n).map(|i| base + i32::from(i < extra)).collect()
}

#[cfg(test)]
mod tests {
    use super::{LayoutParams, MasterRatio, master_stack, split};
    use crate::engine::Rect;

    const FHD: Rect = Rect::new(0, 0, 1920, 1080);

    fn params(percent: u8, gap: i32) -> LayoutParams {
        LayoutParams {
            ratio: MasterRatio::new(percent),
            gap,
        }
    }

    #[test]
    fn no_windows_no_rects() {
        assert!(master_stack(0, FHD, LayoutParams::default()).is_empty());
    }

    #[test]
    fn one_window_fills_the_area_inside_the_gap() {
        assert_eq!(
            master_stack(1, FHD, LayoutParams::default()),
            [Rect::new(8, 8, 1904, 1064)]
        );
        assert_eq!(master_stack(1, FHD, params(55, 0)), [FHD]);
    }

    #[test]
    fn two_windows_split_master_and_stack() {
        // Usable width 1920 - 3 gaps = 1896; 55% of it is 1042.8, rounded down.
        assert_eq!(
            master_stack(2, FHD, LayoutParams::default()),
            [Rect::new(8, 8, 1042, 1064), Rect::new(1058, 8, 854, 1064)]
        );
    }

    #[test]
    fn stack_windows_share_the_column_height() {
        assert_eq!(
            master_stack(3, FHD, LayoutParams::default()),
            [
                Rect::new(8, 8, 1042, 1064),
                Rect::new(1058, 8, 854, 528),
                Rect::new(1058, 544, 854, 528),
            ]
        );
    }

    #[test]
    fn stack_remainder_goes_to_the_top_windows() {
        // 1064 - 2 gaps = 1048 = 350 + 349 + 349.
        let rects = master_stack(4, FHD, LayoutParams::default());
        let heights: Vec<i32> = rects[1..].iter().map(|r| r.h).collect();
        assert_eq!(heights, [350, 349, 349]);
        assert_eq!(rects[3].bottom(), 1080 - 8);
    }

    #[test]
    fn follows_the_work_area_of_any_monitor() {
        // A monitor left of the primary, with the taskbar at the top.
        let area = Rect::new(-2560, 48, 2560, 1392);
        let rects = master_stack(2, area, params(50, 0));
        assert_eq!(
            rects,
            [
                Rect::new(-2560, 48, 1280, 1392),
                Rect::new(-1280, 48, 1280, 1392)
            ]
        );
    }

    #[test]
    fn ratio_changes_the_master_width() {
        assert_eq!(master_stack(2, FHD, params(20, 0))[0].w, 384);
        assert_eq!(master_stack(2, FHD, params(80, 0))[0].w, 1536);
    }

    #[test]
    fn negative_gap_counts_as_zero() {
        assert_eq!(
            master_stack(3, FHD, params(55, -10)),
            master_stack(3, FHD, params(55, 0))
        );
    }

    #[test]
    fn gaps_are_dropped_when_they_leave_no_room() {
        // 10 px tall: gaps of 8 leave nothing, so the layout goes gapless.
        let area = Rect::new(0, 0, 100, 10);
        assert_eq!(
            master_stack(2, area, params(50, 8)),
            master_stack(2, area, params(50, 0))
        );
    }

    #[test]
    fn every_rect_is_at_least_one_pixel_when_crowded() {
        let rects = master_stack(50, Rect::new(0, 0, 40, 20), LayoutParams::default());
        assert_eq!(rects.len(), 50);
        assert!(rects.iter().all(|r| r.w >= 1 && r.h >= 1));
    }

    /// For realistic monitors and counts: rects stay in the area, never overlap, keep the gap
    /// between neighbors and at the edges, and fill the area exactly up to the gaps.
    #[test]
    fn layout_invariants_hold() {
        let areas = [
            FHD,
            Rect::new(0, 0, 1920, 1032),
            Rect::new(1920, 0, 2560, 1392),
            Rect::new(-1080, -300, 1080, 1872),
            Rect::new(0, 0, 3440, 1392),
        ];
        for area in areas {
            for gap in [0, 1, 8, 15] {
                for percent in (MasterRatio::MIN..=MasterRatio::MAX).step_by(5) {
                    for count in 1..=12 {
                        let rects = master_stack(count, area, params(percent, gap));
                        let case = format!("{area:?} gap={gap} ratio={percent} count={count}");
                        check_invariants(&rects, area, gap, count, &case);
                    }
                }
            }
        }
    }

    fn check_invariants(rects: &[Rect], area: Rect, gap: i32, count: usize, case: &str) {
        assert_eq!(rects.len(), count, "{case}");
        let inner = area.inset(gap);
        for (i, r) in rects.iter().enumerate() {
            assert!(r.is_visible(), "{case}: rect {i} {r:?} is empty");
            assert!(
                inner.contains(*r),
                "{case}: rect {i} {r:?} leaves {inner:?}"
            );
            for (j, other) in rects.iter().enumerate().skip(i + 1) {
                assert!(!r.overlaps(*other), "{case}: rects {i} and {j} overlap");
            }
        }
        let master = rects[0];
        assert_eq!(
            (master.x, master.y, master.h),
            (inner.x, inner.y, inner.h),
            "{case}"
        );
        if count == 1 {
            assert_eq!(master, inner, "{case}");
            return;
        }
        let stack = &rects[1..];
        for r in stack {
            assert_eq!(r.x, master.right() + gap, "{case}: column gap");
            assert_eq!(
                r.right(),
                inner.right(),
                "{case}: stack reaches the right edge"
            );
        }
        assert_eq!(stack[0].y, inner.y, "{case}: stack starts at the top");
        for pair in stack.windows(2) {
            assert_eq!(pair[1].y, pair[0].bottom() + gap, "{case}: row gap");
        }
        assert_eq!(
            stack[stack.len() - 1].bottom(),
            inner.bottom(),
            "{case}: stack reaches the bottom edge"
        );
    }

    #[test]
    fn split_adds_up_exactly() {
        assert_eq!(split(100, 3, 0), [34, 33, 33]);
        assert_eq!(split(100, 3, 5), [30, 30, 30]);
        assert_eq!(split(10, 4, 8), [0, 0, 0, 0]);
    }

    #[test]
    fn ratio_is_clamped_and_steps_by_five() {
        assert_eq!(MasterRatio::new(5).percent(), 20);
        assert_eq!(MasterRatio::new(95).percent(), 80);
        assert_eq!(MasterRatio::default().percent(), 55);
        assert_eq!(MasterRatio::default().grow().percent(), 60);
        assert_eq!(MasterRatio::default().shrink().percent(), 50);
        assert_eq!(MasterRatio::new(80).grow().percent(), 80);
        assert_eq!(MasterRatio::new(20).shrink().percent(), 20);
        assert_eq!(MasterRatio::new(78).grow().percent(), 80);
    }
}
