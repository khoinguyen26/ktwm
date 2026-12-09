use super::{FloatToggle, Model, MonitorId, Placement, Seen, WindowId};
use crate::engine::classify::FloatReason;
use crate::engine::layout::{self, LayoutParams, MasterRatio};
use crate::engine::{Rect, Size, Workspace};

const M1: MonitorId = MonitorId(1);
const M2: MonitorId = MonitorId(2);
const LEFT: Rect = Rect::new(0, 0, 1920, 1032);
const RIGHT: Rect = Rect::new(1920, 0, 2560, 1392);

const fn w(n: isize) -> WindowId {
    WindowId(n)
}

fn ws(ns: &[isize]) -> Vec<WindowId> {
    ns.iter().map(|&n| w(n)).collect()
}

/// Two monitors, nothing tiled.
fn model() -> Model {
    let mut model = Model::new(LayoutParams::default());
    model.set_monitors(&[(M1, LEFT), (M2, RIGHT)]);
    model
}

/// Monitor 1 tiles windows 1, 2, 3 in that order.
fn three() -> Model {
    let mut model = model();
    for n in 1..=3 {
        assert!(model.add(w(n), M1));
    }
    model
}

fn tile(window: isize, monitor: MonitorId) -> Seen {
    Seen {
        window: w(window),
        monitor,
        tileable: true,
    }
}

fn skip(window: isize, monitor: MonitorId) -> Seen {
    Seen {
        window: w(window),
        monitor,
        tileable: false,
    }
}

#[test]
fn window_ids_print_as_hex_handles() {
    assert_eq!(w(0x1A_0B2C).to_string(), "0x001a0b2c");
}

// add / remove / suspend / move

#[test]
fn add_appends_to_the_stack() {
    let model = three();
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
    assert!(model.tiled(M2).is_empty());
    assert_eq!(model.monitor_of(w(2)), Some(M1));
}

#[test]
fn add_is_refused_for_tiled_windows_and_unknown_monitors() {
    let mut model = three();
    assert!(!model.add(w(1), M1));
    assert!(!model.add(w(1), M2));
    assert!(!model.add(w(9), MonitorId(99)));
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
}

#[test]
fn remove_forgets_a_window() {
    let mut model = three();
    assert!(model.remove(w(2)));
    assert!(!model.remove(w(2)));
    assert_eq!(model.tiled(M1), ws(&[1, 3]));
    assert!(!model.is_tiled(w(2)));
}

#[test]
fn knows_tiled_floating_and_suspended_windows() {
    let mut model = three();
    model.toggle_float(w(2), M1);
    model.suspend(w(3));
    assert!(model.knows(w(1)) && model.knows(w(2)) && model.knows(w(3)));
    assert!(!model.knows(w(9)));
    model.remove(w(3));
    assert!(!model.knows(w(3)));
}

#[test]
fn suspended_window_returns_to_its_place() {
    let mut model = three();
    assert!(model.suspend(w(1)));
    assert_eq!(model.tiled(M1), ws(&[2, 3]));
    assert!(model.add(w(1), M1));
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
}

#[test]
fn suspended_place_is_clamped_to_the_shorter_stack() {
    let mut model = three();
    model.suspend(w(3));
    model.remove(w(2));
    model.add(w(3), M1);
    assert_eq!(model.tiled(M1), ws(&[1, 3]));
}

#[test]
fn suspended_window_restored_elsewhere_joins_the_end() {
    let mut model = three();
    model.add(w(4), M2);
    model.suspend(w(1));
    model.add(w(1), M2);
    assert_eq!(model.tiled(M2), ws(&[4, 1]));
}

#[test]
fn removed_window_loses_its_suspended_place() {
    let mut model = three();
    model.suspend(w(1));
    model.remove(w(1));
    model.add(w(1), M1);
    assert_eq!(model.tiled(M1), ws(&[2, 3, 1]));
}

#[test]
fn move_to_joins_the_end_of_the_other_monitor() {
    let mut model = three();
    model.add(w(4), M2);
    assert!(model.move_to(w(1), M2));
    assert_eq!(model.tiled(M1), ws(&[2, 3]));
    assert_eq!(model.tiled(M2), ws(&[4, 1]));
    assert!(!model.move_to(w(1), M2), "already there");
    assert!(!model.move_to(w(2), MonitorId(99)), "unknown monitor");
    assert!(!model.move_to(w(9), M2), "not tiled");
    assert_eq!(model.tiled(M1), ws(&[2, 3]));
}

// sync

#[test]
fn first_sync_tiles_in_scan_order() {
    let mut model = model();
    let changed = model.sync(&[tile(5, M1), skip(6, M1), tile(4, M2), tile(7, M1)]);
    assert!(changed);
    assert_eq!(model.tiled(M1), ws(&[5, 7]));
    assert_eq!(model.tiled(M2), ws(&[4]));
}

#[test]
fn sync_keeps_order_and_reconciles_changes() {
    let mut model = three();
    let changed = model.sync(&[
        tile(3, M1),
        tile(1, M2), // dragged to the other monitor
        skip(2, M1), // minimized
        tile(8, M1), // new
    ]);
    assert!(changed);
    assert_eq!(model.tiled(M1), ws(&[3, 8]));
    assert_eq!(model.tiled(M2), ws(&[1]));

    // Window 2 is restored: it returns to its old place on monitor 1.
    model.sync(&[tile(1, M2), tile(2, M1), tile(3, M1), tile(8, M1)]);
    assert_eq!(model.tiled(M1), ws(&[2, 3, 8]));
}

#[test]
fn sync_forgets_windows_missing_from_the_scan() {
    let mut model = three();
    model.toggle_float(w(3), M1);
    assert!(model.sync(&[tile(1, M1)]));
    assert_eq!(model.tiled(M1), ws(&[1]));
    assert_eq!(model.float_reason(w(3)), None);
}

#[test]
fn unchanged_sync_reports_no_change() {
    let mut model = three();
    assert!(!model.sync(&[tile(1, M1), tile(2, M1), tile(3, M1)]));
}

// floating

#[test]
fn toggle_float_floats_then_tiles_again() {
    let mut model = three();
    assert_eq!(model.toggle_float(w(1), M1), FloatToggle::Floated);
    assert_eq!(model.tiled(M1), ws(&[2, 3]));
    assert_eq!(model.float_reason(w(1)), Some(FloatReason::User));

    assert_eq!(model.toggle_float(w(1), M2), FloatToggle::Tiled);
    assert_eq!(model.tiled(M2), ws(&[1]));
    assert_eq!(model.float_reason(w(1)), None);
}

#[test]
fn user_floated_window_stays_out_of_the_layout() {
    let mut model = three();
    model.toggle_float(w(2), M1);
    assert!(!model.add(w(2), M1));
    model.sync(&[tile(1, M1), tile(2, M1), tile(3, M1)]);
    assert_eq!(model.tiled(M1), ws(&[1, 3]));
}

#[test]
fn toggle_float_leaves_other_windows_alone() {
    let mut model = three();
    assert_eq!(model.toggle_float(w(9), M1), FloatToggle::Unchanged);
    model.mark_unmovable(w(1));
    assert_eq!(model.toggle_float(w(1), M1), FloatToggle::Unchanged);
    assert_eq!(model.float_reason(w(1)), Some(FloatReason::Unmovable));
}

#[test]
fn toggle_float_to_an_unknown_monitor_keeps_it_floating() {
    let mut model = three();
    model.toggle_float(w(1), M1);
    assert_eq!(
        model.toggle_float(w(1), MonitorId(99)),
        FloatToggle::Unchanged
    );
    assert_eq!(model.float_reason(w(1)), Some(FloatReason::User));
}

#[test]
fn unmovable_window_is_not_retried_until_destroyed() {
    let mut model = three();
    assert!(model.mark_unmovable(w(2)));
    model.sync(&[tile(1, M1), tile(2, M1), tile(3, M1)]);
    assert_eq!(model.tiled(M1), ws(&[1, 3]));

    model.remove(w(2)); // destroyed; a new window may reuse the handle
    assert!(model.add(w(2), M1));
}

// focus and swap

#[test]
fn focus_cycles_within_the_monitor() {
    let mut model = three();
    model.add(w(4), M2);
    assert_eq!(model.focus_next(w(1)), Some(w(2)));
    assert_eq!(model.focus_next(w(3)), Some(w(1)));
    assert_eq!(model.focus_prev(w(1)), Some(w(3)));
    assert_eq!(model.focus_prev(w(2)), Some(w(1)));
    assert_eq!(model.focus_next(w(4)), None, "alone on its monitor");
    assert_eq!(model.focus_next(w(9)), None, "not tiled");
}

#[test]
fn swap_with_master() {
    let mut model = three();
    assert!(model.swap_with_master(w(3)));
    assert_eq!(model.tiled(M1), ws(&[3, 2, 1]));
    assert!(
        model.swap_with_master(w(3)),
        "master swaps with the first stack window"
    );
    assert_eq!(model.tiled(M1), ws(&[2, 3, 1]));
}

#[test]
fn swap_needs_two_tiled_windows() {
    let mut model = model();
    model.add(w(1), M1);
    assert!(!model.swap_with_master(w(1)));
    assert!(!model.swap_with_master(w(9)));
}

// ratio and layout

#[test]
fn master_ratio_grows_and_shrinks_within_bounds() {
    let mut model = model();
    assert!(model.grow_master());
    assert_eq!(model.params().ratio.percent(), 60);
    assert!(model.shrink_master());
    assert!(model.shrink_master());
    assert_eq!(model.params().ratio.percent(), 50);

    let mut model = Model::new(LayoutParams {
        ratio: MasterRatio::new(MasterRatio::MAX),
        ..LayoutParams::default()
    });
    assert!(!model.grow_master());
}

#[test]
fn layout_places_each_monitor_independently() {
    let mut model = three();
    model.add(w(4), M2);
    let params = model.params();
    let left = layout::tile(LEFT, params, &[Size::default(); 3]);
    let right = layout::tile(RIGHT, params, &[Size::default(); 1]);
    assert_eq!(
        model.layout(),
        [
            Placement {
                window: w(1),
                rect: left[0]
            },
            Placement {
                window: w(2),
                rect: left[1]
            },
            Placement {
                window: w(3),
                rect: left[2]
            },
            Placement {
                window: w(4),
                rect: right[0]
            },
        ]
    );
}

#[test]
fn layout_follows_the_new_ratio() {
    let mut model = three();
    let before = model.layout()[0].rect.w;
    model.grow_master();
    assert!(model.layout()[0].rect.w > before);
}

// minimum sizes

#[test]
fn learned_minimums_only_grow() {
    let mut model = three();
    assert!(model.learn_minimum(w(2), Size::new(0, 300)));
    assert!(
        !model.learn_minimum(w(2), Size::new(0, 250)),
        "smaller adds nothing"
    );
    assert!(model.learn_minimum(w(2), Size::new(500, 0)));
    assert_eq!(model.minimum(w(2)), Size::new(500, 300));
}

#[test]
fn layout_honours_learned_minimums() {
    let mut model = three();
    let before = model.layout()[1].rect.h;
    model.learn_minimum(w(2), Size::new(0, 700));
    let after = model.layout();
    assert!(before < 700);
    assert_eq!(after[1].rect.h, 700);
    assert!(!after[1].rect.overlaps(after[2].rect));
}

#[test]
fn minimums_are_forgotten_with_the_window_or_its_monitor() {
    let mut model = three();
    model.learn_minimum(w(1), Size::new(0, 400));
    model.learn_minimum(w(2), Size::new(0, 400));
    model.learn_minimum(w(3), Size::new(0, 400));
    model.remove(w(1));
    model.move_to(w(2), M2);
    assert_eq!(model.minimum(w(1)), Size::default());
    assert_eq!(model.minimum(w(2)), Size::default());
    assert_eq!(model.minimum(w(3)), Size::new(0, 400));
    model.forget_minimums();
    assert_eq!(model.minimum(w(3)), Size::default());
}

// workspaces

fn n(number: u8) -> Workspace {
    Workspace::from_number(number).unwrap_or_default()
}

#[test]
fn monitors_start_on_workspace_one() {
    let model = three();
    assert_eq!(model.shown(M1), Some(n(1)));
    assert_eq!(model.shown(M2), Some(n(1)));
    assert_eq!(model.workspace_of(w(2)), Some((M1, n(1))));
    assert!(model.parked().is_empty());
}

#[test]
fn showing_another_workspace_parks_the_shown_windows() {
    let mut model = three();
    assert!(model.show(M1, n(2)));
    assert!(!model.show(M1, n(2)), "already shown");
    assert!(model.tiled(M1).is_empty());
    assert!(model.layout().is_empty());
    assert_eq!(model.parked(), ws(&[1, 2, 3]));
    assert!(model.is_parked(w(1)) && model.is_tiled(w(1)));
    assert_eq!(model.monitor_of(w(1)), Some(M1));
}

#[test]
fn new_windows_join_the_shown_workspace() {
    let mut model = three();
    model.show(M1, n(2));
    model.add(w(4), M1);
    assert_eq!(model.tiled(M1), ws(&[4]));
    assert_eq!(model.workspace_of(w(4)), Some((M1, n(2))));
    model.show(M1, n(1));
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
    assert_eq!(model.parked(), ws(&[4]));
}

#[test]
fn send_moves_a_window_to_the_end_of_another_workspace() {
    let mut model = three();
    model.show(M1, n(3));
    model.add(w(4), M1);
    model.show(M1, n(1));
    assert!(model.send(w(2), n(3)));
    assert!(!model.send(w(2), n(3)), "already there");
    assert!(!model.send(w(9), n(3)), "not tiled");
    assert_eq!(model.tiled(M1), ws(&[1, 3]));
    assert_eq!(model.parked(), ws(&[4, 2]));
    assert!(model.send(w(2), n(1)));
    assert_eq!(model.tiled(M1), ws(&[1, 3, 2]));
}

#[test]
fn workspaces_are_per_monitor() {
    let mut model = three();
    model.add(w(5), M2);
    model.show(M2, n(2));
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]), "monitor 1 unchanged");
    assert_eq!(model.parked(), ws(&[5]));
    assert_eq!(model.shown(M1), Some(n(1)));
}

#[test]
fn focus_and_swap_stay_within_the_workspace() {
    let mut model = three();
    model.send(w(3), n(2));
    assert_eq!(
        model.focus_next(w(2)),
        Some(w(1)),
        "3 is on another workspace"
    );
    assert_eq!(model.focus_next(w(3)), None, "alone on workspace 2");
    assert!(!model.swap_with_master(w(3)));
    assert!(model.swap_with_master(w(2)));
    assert_eq!(model.tiled(M1), ws(&[2, 1]));
}

#[test]
fn sync_keeps_parked_windows_on_their_workspace() {
    let mut model = three();
    model.add(w(5), M2);
    model.send(w(2), n(2));
    // Parked windows sit past the right edge, so the scan reports the nearest monitor, M2.
    let scan = [tile(1, M1), tile(2, M2), tile(3, M1), tile(5, M2)];
    assert!(!model.sync(&scan));
    assert_eq!(model.workspace_of(w(2)), Some((M1, n(2))));
    assert!(
        model.sync(&[tile(1, M1), tile(3, M1), tile(5, M2)]),
        "closed while parked"
    );
    assert_eq!(model.workspace_of(w(2)), None);
}

#[test]
fn suspended_window_returns_to_its_workspace() {
    let mut model = three();
    model.send(w(2), n(2));
    model.show(M1, n(2));
    assert!(model.suspend(w(2)), "minimized");
    assert_eq!(model.workspace_of(w(2)), Some((M1, n(2))));
    model.show(M1, n(1));
    assert!(model.add(w(2), M1), "restored while workspace 2 is hidden");
    assert!(model.is_parked(w(2)));
}

#[test]
fn floating_takes_a_window_out_of_its_workspace() {
    let mut model = three();
    model.send(w(2), n(2));
    assert_eq!(model.toggle_float(w(2), M1), FloatToggle::Floated);
    assert!(
        model.parked().is_empty(),
        "floating windows are never parked"
    );
    assert_eq!(model.toggle_float(w(2), M1), FloatToggle::Tiled);
    assert_eq!(
        model.tiled(M1),
        ws(&[1, 3, 2]),
        "tiles on the shown workspace"
    );
}

#[test]
fn unplugged_monitor_merges_into_the_same_workspaces() {
    let mut model = three();
    model.add(w(5), M2);
    model.show(M2, n(2));
    model.add(w(6), M2);
    model.set_monitors(&[(M1, LEFT)]);
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 5]));
    assert_eq!(model.parked(), ws(&[6]));
    assert_eq!(model.workspace_of(w(6)), Some((M1, n(2))));
}

#[test]
fn work_area_changes_keep_the_shown_workspace() {
    let mut model = three();
    model.show(M1, n(4));
    model.set_monitors(&[(M1, RIGHT), (M2, LEFT)]);
    assert_eq!(model.shown(M1), Some(n(4)));
    assert_eq!(model.parked(), ws(&[1, 2, 3]));
}

#[test]
fn occupied_lists_workspaces_with_tiled_or_parked_windows() {
    let mut model = three();
    assert_eq!(model.occupied(M1), vec![n(1)]);
    assert!(model.occupied(M2).is_empty());
    model.send(w(3), n(7));
    model.show(M1, n(4));
    assert_eq!(model.occupied(M1), vec![n(1), n(7)]);
    assert!(model.occupied(MonitorId(99)).is_empty());
}

#[test]
fn occupied_follows_windows_closing() {
    let mut model = three();
    model.send(w(3), n(2));
    model.remove(w(3));
    assert_eq!(model.occupied(M1), vec![n(1)]);
}

#[test]
fn occupied_counts_suspended_but_not_floating_windows() {
    let mut model = three();
    model.send(w(2), n(5));
    model.send(w(3), n(6));
    model.suspend(w(2));
    model.toggle_float(w(3), M1);
    assert_eq!(model.occupied(M1), vec![n(1), n(5)]);
}

#[test]
fn occupied_follows_an_unplugged_monitor() {
    let mut model = three();
    model.add(w(5), M2);
    model.send(w(5), n(3));
    model.set_monitors(&[(M1, LEFT)]);
    assert_eq!(model.occupied(M1), vec![n(1), n(3)]);
}

// monitors

#[test]
fn unplugged_monitor_hands_its_windows_to_the_first() {
    let mut model = three();
    model.add(w(4), M2);
    model.add(w(5), M2);
    model.set_monitors(&[(M1, LEFT)]);
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 4, 5]));
}

#[test]
fn work_area_changes_move_the_tiles() {
    let mut model = three();
    let taskbar_on_top = Rect::new(0, 48, 1920, 1032);
    model.set_monitors(&[(M1, taskbar_on_top), (M2, RIGHT)]);
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
    assert_eq!(model.layout()[0].rect.y, 48 + 8);
}

#[test]
fn empty_monitor_list_is_ignored() {
    let mut model = three();
    model.set_monitors(&[]);
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
}
