use super::{GRID_FROM, LayoutMode, LayoutParams, MasterRatio, distribute, tile, turn};
use crate::engine::{Rect, Size};

const FHD: Rect = Rect::new(0, 0, 1920, 1080);

fn params(percent: u8, gap: i32) -> LayoutParams {
    LayoutParams {
        ratio: MasterRatio::new(percent),
        gap,
        ..LayoutParams::default()
    }
}

/// `count` windows with no known minimums.
fn plain(count: usize) -> Vec<Size> {
    vec![Size::default(); count]
}

fn tiled(count: usize) -> Vec<Rect> {
    tile(FHD, LayoutParams::default(), &plain(count))
}

const DWINDLE: LayoutParams = LayoutParams {
    mode: LayoutMode::Dwindle,
    ratio: MasterRatio::DEFAULT,
    gap: 8,
};

// counts and shapes

#[test]
fn no_windows_no_rects() {
    assert!(tiled(0).is_empty());
}

#[test]
fn one_window_fills_the_area_inside_the_gap() {
    assert_eq!(tiled(1), [Rect::new(8, 8, 1904, 1064)]);
    assert_eq!(tile(FHD, params(55, 0), &plain(1)), [FHD]);
}

#[test]
fn two_windows_split_side_by_side() {
    // Usable width 1920 - 3 gaps = 1896; 50% of it is 948 each.
    assert_eq!(
        tiled(2),
        [Rect::new(8, 8, 948, 1064), Rect::new(964, 8, 948, 1064)]
    );
}

#[test]
fn third_window_splits_the_right_half_top_and_bottom() {
    assert_eq!(
        tiled(3),
        [
            Rect::new(8, 8, 948, 1064),
            Rect::new(964, 8, 948, 528),
            Rect::new(964, 544, 948, 528),
        ]
    );
}

#[test]
fn four_windows_make_a_two_by_two_grid() {
    // 1904 - 1 gap = 1896 wide, 1064 - 1 gap = 1056 high.
    assert_eq!(
        tiled(4),
        [
            Rect::new(8, 8, 948, 528),
            Rect::new(964, 8, 948, 528),
            Rect::new(8, 544, 948, 528),
            Rect::new(964, 544, 948, 528),
        ]
    );
}

#[test]
fn five_windows_put_two_on_top_and_three_below() {
    // Bottom row: 1904 - 2 gaps = 1888 = 630 + 629 + 629.
    assert_eq!(
        tiled(5),
        [
            Rect::new(8, 8, 948, 528),
            Rect::new(964, 8, 948, 528),
            Rect::new(8, 544, 630, 528),
            Rect::new(646, 544, 629, 528),
            Rect::new(1283, 544, 629, 528),
        ]
    );
}

#[test]
fn grid_rows_hold_half_the_windows_on_top() {
    for (count, top) in [(4, 2), (5, 2), (6, 3), (7, 3), (10, 5)] {
        let rects = tiled(count);
        let on_top = rects.iter().filter(|r| r.y == 8).count();
        assert_eq!(on_top, top, "{count} windows");
    }
}

#[test]
fn portrait_monitor_splits_top_and_bottom_first() {
    let area = Rect::new(0, 0, 1080, 1920);
    assert_eq!(
        tile(area, params(50, 0), &plain(3)),
        [
            Rect::new(0, 0, 1080, 960),
            Rect::new(0, 960, 540, 960),
            Rect::new(540, 960, 540, 960),
        ]
    );
}

#[test]
fn dwindle_mode_keeps_splitting_from_four_windows() {
    // The bottom-right tile is 948 × 528, wider than tall: 948 - 1 gap = 940 = 470 + 470. The
    // fifth window then splits the 470 × 528 last tile top and bottom: 520 = 260 + 260.
    let rects = tile(FHD, DWINDLE, &plain(5));
    assert_eq!(rects[..2], tiled(3)[..2]);
    assert_eq!(
        rects[2..],
        [
            Rect::new(964, 544, 470, 528),
            Rect::new(1442, 544, 470, 260),
            Rect::new(1442, 812, 470, 260),
        ]
    );
}

#[test]
fn dwindle_mode_gives_each_window_half_of_what_is_left() {
    let params = LayoutParams { gap: 0, ..DWINDLE };
    let areas: Vec<i32> = tile(FHD, params, &plain(6))
        .iter()
        .map(|r| r.w * r.h)
        .collect();
    let whole = 1920 * 1080;
    assert_eq!(
        areas,
        [
            whole / 2,
            whole / 4,
            whole / 8,
            whole / 16,
            whole / 32,
            whole / 32
        ]
    );
}

#[test]
fn modes_agree_below_the_grid() {
    for count in 1..GRID_FROM {
        assert_eq!(tile(FHD, DWINDLE, &plain(count)), tiled(count), "{count}");
    }
}

#[test]
fn layout_mode_cycles() {
    assert_eq!(LayoutMode::default(), LayoutMode::Auto);
    assert_eq!(LayoutMode::Auto.next(), LayoutMode::Dwindle);
    assert_eq!(LayoutMode::Dwindle.next(), LayoutMode::Auto);
}

#[test]
fn portrait_monitor_grid_has_two_columns() {
    let area = Rect::new(0, 0, 1080, 1920);
    assert_eq!(
        tile(area, params(50, 0), &plain(5)),
        [
            Rect::new(0, 0, 540, 960),
            Rect::new(0, 960, 540, 960),
            Rect::new(540, 0, 540, 640),
            Rect::new(540, 640, 540, 640),
            Rect::new(540, 1280, 540, 640),
        ]
    );
}

#[test]
fn follows_the_work_area_of_any_monitor() {
    // A monitor left of the primary, with the taskbar at the top.
    let area = Rect::new(-2560, 48, 2560, 1392);
    assert_eq!(
        tile(area, params(50, 0), &plain(2)),
        [
            Rect::new(-2560, 48, 1280, 1392),
            Rect::new(-1280, 48, 1280, 1392)
        ]
    );
}

#[test]
fn ratio_changes_the_master_width() {
    assert_eq!(tile(FHD, params(20, 0), &plain(2))[0].w, 384);
    assert_eq!(tile(FHD, params(80, 0), &plain(2))[0].w, 1536);
}

#[test]
fn ratio_moves_only_the_first_split() {
    let rects = tile(FHD, params(20, 0), &plain(3));
    // The master gets 384 of 1920; the 1536 × 1080 rest is wider than tall, so it splits evenly
    // side by side.
    assert_eq!(
        rects,
        [
            Rect::new(0, 0, 384, 1080),
            Rect::new(384, 0, 768, 1080),
            Rect::new(1152, 0, 768, 1080),
        ]
    );
}

#[test]
fn ratio_does_not_affect_the_grid() {
    assert_eq!(
        tile(FHD, params(20, 8), &plain(GRID_FROM)),
        tile(FHD, params(80, 8), &plain(GRID_FROM))
    );
}

#[test]
fn negative_gap_counts_as_zero() {
    for count in [3, 5] {
        assert_eq!(
            tile(FHD, params(55, -10), &plain(count)),
            tile(FHD, params(55, 0), &plain(count))
        );
    }
}

#[test]
fn gaps_are_dropped_when_they_leave_no_room() {
    // 10 px tall: gaps of 8 leave nothing, so the layout goes gapless.
    let area = Rect::new(0, 0, 100, 10);
    assert_eq!(
        tile(area, params(50, 8), &plain(2)),
        tile(area, params(50, 0), &plain(2))
    );
}

#[test]
fn every_rect_is_at_least_one_pixel_when_crowded() {
    let rects = tile(Rect::new(0, 0, 40, 20), LayoutParams::default(), &plain(50));
    assert_eq!(rects.len(), 50);
    assert!(rects.iter().all(|r| r.w >= 1 && r.h >= 1));
}

// minimum sizes

#[test]
fn stack_window_gets_its_minimum_height() {
    let mut minimums = plain(3);
    minimums[1].h = 700;
    let rects = tile(FHD, LayoutParams::default(), &minimums);
    // 1064 - 1 gap = 1056 = 700 + 356.
    assert_eq!(rects[1], Rect::new(964, 8, 948, 700));
    assert_eq!(rects[2], Rect::new(964, 716, 948, 356));
}

#[test]
fn tall_window_makes_its_whole_row_taller() {
    let mut minimums = plain(5);
    minimums[3].h = 600;
    let rects = tile(FHD, LayoutParams::default(), &minimums);
    assert_eq!(rects[0].h, 456, "top row gives way");
    assert!(rects[2..].iter().all(|r| r.h == 600 && r.y == 472));
}

#[test]
fn wide_window_takes_width_from_its_row() {
    let mut minimums = plain(5);
    minimums[2].w = 800;
    let rects = tile(FHD, LayoutParams::default(), &minimums);
    // 1888 = 800 + 544 + 544.
    let widths: Vec<i32> = rects[2..].iter().map(|r| r.w).collect();
    assert_eq!(widths, [800, 544, 544]);
    assert_eq!(rects[4].right(), 1912);
}

#[test]
fn later_minimums_move_earlier_splits() {
    let minimums = [Size::default(), Size::new(600, 0), Size::new(1000, 0)];
    let rects = tile(FHD, params(20, 8), &minimums);
    // At 20% the 1517 × 1064 rest splits side by side. Windows 1 and 2 need 600 + 8 + 1000 =
    // 1608 there, so the master gives way: 1896 - 1608 = 288.
    let widths: Vec<i32> = rects.iter().map(|r| r.w).collect();
    assert_eq!(widths, [288, 600, 1000]);
}

#[test]
fn minimums_never_turn_a_split() {
    // Window 1 needs 1100 px of width, so the master gives way to 1896 - 1100 = 796 and the
    // rest becomes 1100 × 1064, wider than tall. It still splits top and bottom, as it does
    // without the minimum.
    let minimums = [Size::default(), Size::new(1100, 0), Size::default()];
    assert_eq!(
        tile(FHD, LayoutParams::default(), &minimums),
        [
            Rect::new(8, 8, 796, 1064),
            Rect::new(812, 8, 1100, 528),
            Rect::new(812, 544, 1100, 528),
        ]
    );
}

#[test]
fn master_minimum_width_overrides_the_ratio() {
    let minimums = [Size::new(500, 0), Size::default()];
    assert_eq!(tile(FHD, params(20, 8), &minimums)[0].w, 500);
}

#[test]
fn stack_minimum_width_narrows_the_master() {
    let minimums = [Size::default(), Size::new(0, 0), Size::new(600, 0)];
    let rects = tile(FHD, params(80, 8), &minimums);
    // Usable 1896; 80% would leave the stack 380, so the master gives way to 1296.
    assert_eq!((rects[0].w, rects[1].w), (1296, 600));
}

#[test]
fn minimums_that_cannot_all_fit_are_ignored() {
    let minimums = [Size::default(), Size::new(0, 700), Size::new(0, 700)];
    assert_eq!(tile(FHD, LayoutParams::default(), &minimums), tiled(3));
}

#[test]
fn distribute_shares_evenly_then_honours_minimums() {
    assert_eq!(distribute(100, 0, &[0, 0, 0]), [34, 33, 33]);
    assert_eq!(distribute(100, 5, &[0, 0, 0]), [30, 30, 30]);
    assert_eq!(distribute(10, 8, &[0, 0, 0, 0]), [0, 0, 0, 0]);
    // 500 is bumped first; then 300 no longer fits the shrunken share and is bumped too.
    assert_eq!(distribute(1000, 0, &[0, 500, 300]), [200, 500, 300]);
    assert_eq!(distribute(1000, 0, &[600, 600]), [500, 500], "cannot fit");
}

// invariants

const AREAS: [Rect; 5] = [
    FHD,
    Rect::new(0, 0, 1920, 1032),
    Rect::new(1920, 0, 2560, 1392),
    Rect::new(-1080, -300, 1080, 1872),
    Rect::new(0, 0, 3440, 1392),
];

/// For realistic monitors and counts: rects stay inside the gaps, never overlap, keep the gap
/// between neighbours, and fill the area exactly, in the shape of their layout.
#[test]
fn layout_invariants_hold() {
    for area in AREAS {
        for gap in [0, 1, 8, 15] {
            for percent in (MasterRatio::MIN..=MasterRatio::MAX).step_by(5) {
                for count in 1..=12 {
                    let rects = tile(area, params(percent, gap), &plain(count));
                    let case = format!("{area:?} gap={gap} ratio={percent} count={count}");
                    check_inside_and_apart(&rects, area.inset(gap), &case);
                    if count < GRID_FROM {
                        check_dwindle(&rects, area.inset(gap), gap, &case);
                    } else {
                        check_grid(&rects, area.inset(gap), gap, &case);
                    }
                }
                // Dwindle tiles halve with each window: up to 9, they keep their gaps.
                for count in 1..=9 {
                    let dwindle = LayoutParams {
                        mode: LayoutMode::Dwindle,
                        ..params(percent, gap)
                    };
                    let rects = tile(area, dwindle, &plain(count));
                    let case = format!("dwindle {area:?} gap={gap} ratio={percent} count={count}");
                    check_inside_and_apart(&rects, area.inset(gap), &case);
                    check_dwindle(&rects, area.inset(gap), gap, &case);
                }
            }
        }
    }
}

/// Feasible minimums are always met, without breaking the other invariants.
#[test]
fn minimums_are_met_whenever_they_fit() {
    let mut seed: u32 = 0x2545_f491;
    let mut next = |below: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        i32::try_from(seed % u32::try_from(below).unwrap_or(1)).unwrap_or(0)
    };
    for area in AREAS {
        for count in 2..=8 {
            for _ in 0..50 {
                // Under 200 px, so they always fit: at most four windows share a line of the
                // grid (4 × 199 + gaps < 1064, the shortest side of any area here).
                let minimums: Vec<Size> = (0..count)
                    .map(|_| Size::new(next(200) * next(2), next(200) * next(2)))
                    .collect();
                let rects = tile(area, LayoutParams::default(), &minimums);
                let case = format!("{area:?} {minimums:?}");
                check_inside_and_apart(&rects, area.inset(8), &case);
                for (r, m) in rects.iter().zip(&minimums) {
                    assert!(r.w >= m.w && r.h >= m.h, "{case}: {r:?} below {m:?}");
                }
            }
        }
    }
}

fn check_inside_and_apart(rects: &[Rect], inner: Rect, case: &str) {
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
}

/// Each window and the rects after it split the region they share along its longer side,
/// `gap` apart, and the first region is `inner`.
fn check_dwindle(rects: &[Rect], inner: Rect, gap: i32, case: &str) {
    assert_eq!(bounds(rects), inner, "{case}: fills the area");
    for i in 0..rects.len() - 1 {
        let (r, region, rest) = (rects[i], bounds(&rects[i..]), bounds(&rects[i + 1..]));
        if region.w >= region.h {
            assert_eq!(
                (rest.x, rest.y, rest.h),
                (r.right() + gap, r.y, r.h),
                "{case}: window {i} beside the rest"
            );
        } else {
            assert_eq!(
                (rest.x, rest.y, rest.w),
                (r.x, r.bottom() + gap, r.w),
                "{case}: window {i} above the rest"
            );
        }
    }
}

/// Two rows on a landscape area; on a portrait one, two columns: two rows once turned.
fn check_grid(rects: &[Rect], inner: Rect, gap: i32, case: &str) {
    if inner.w >= inner.h {
        check_rows(rects, inner, gap, case);
    } else {
        let turned: Vec<Rect> = rects.iter().map(|&r| turn(r)).collect();
        check_rows(&turned, turn(inner), gap, case);
    }
}

fn check_rows(rects: &[Rect], inner: Rect, gap: i32, case: &str) {
    let (top, bottom) = rects.split_at(rects.len() / 2);
    for row in [top, bottom] {
        assert!(
            row.iter().all(|r| r.y == row[0].y && r.h == row[0].h),
            "{case}: row"
        );
        assert_eq!(row[0].x, inner.x, "{case}: row starts at the left edge");
        for pair in row.windows(2) {
            assert_eq!(pair[1].x, pair[0].right() + gap, "{case}: column gap");
        }
        assert_eq!(
            row[row.len() - 1].right(),
            inner.right(),
            "{case}: row reaches the right"
        );
    }
    check_column(&[top[0], bottom[0]], inner, gap, case);
}

/// Rects stacked top to bottom that fill `inner`'s height exactly, `gap` apart.
fn check_column(column: &[Rect], inner: Rect, gap: i32, case: &str) {
    assert_eq!(column[0].y, inner.y, "{case}: starts at the top");
    for pair in column.windows(2) {
        assert_eq!(pair[1].y, pair[0].bottom() + gap, "{case}: row gap");
    }
    assert_eq!(
        column[column.len() - 1].bottom(),
        inner.bottom(),
        "{case}: reaches the bottom"
    );
}

/// The smallest rect holding all of `rects`.
fn bounds(rects: &[Rect]) -> Rect {
    let left = rects.iter().map(|r| r.x).min().unwrap_or(0);
    let top = rects.iter().map(|r| r.y).min().unwrap_or(0);
    let right = rects.iter().map(|r| r.right()).max().unwrap_or(0);
    let bottom = rects.iter().map(|r| r.bottom()).max().unwrap_or(0);
    Rect::new(left, top, right - left, bottom - top)
}

#[test]
fn ratio_is_clamped_and_steps_by_five() {
    assert_eq!(MasterRatio::new(5).percent(), 20);
    assert_eq!(MasterRatio::new(95).percent(), 80);
    assert_eq!(MasterRatio::default().percent(), 50);
    assert_eq!(MasterRatio::default().grow().percent(), 55);
    assert_eq!(MasterRatio::default().shrink().percent(), 45);
    assert_eq!(MasterRatio::new(80).grow().percent(), 80);
    assert_eq!(MasterRatio::new(20).shrink().percent(), 20);
    assert_eq!(MasterRatio::new(78).grow().percent(), 80);
}
