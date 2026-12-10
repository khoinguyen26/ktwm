use super::{FloatToggle, FocusChange, Model, MonitorId, MonitorKey, Placement, Seen, WindowId};
use crate::engine::classify::FloatReason;
use crate::engine::layout::{self, LayoutMode, LayoutParams, MasterRatio};
use crate::engine::{Rect, Size, Workspace};

const M1: MonitorId = MonitorId(1);
const M2: MonitorId = MonitorId(2);
const K1: MonitorKey = MonitorKey(1);
const K2: MonitorKey = MonitorKey(2);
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
    model.set_monitors(&[(M1, K1, LEFT), (M2, K2, RIGHT)]);
    model
}

/// Monitor 1 tiles windows 1, 2, 3 in that order.
fn three() -> Model {
    let mut model = model();
    for n in 1..=3 {
        assert!(model.add(w(n), Some(M1)));
    }
    model
}

fn tile(window: isize, monitor: MonitorId) -> Seen {
    Seen {
        window: w(window),
        monitor: Some(monitor),
        tileable: true,
        remote: false,
        route: None,
        floated: false,
    }
}

/// A tileable window seen on no monitor (parked, or minimized to -32000,-32000).
fn nowhere(window: isize) -> Seen {
    Seen {
        monitor: None,
        ..tile(window, M1)
    }
}

fn skip(window: isize, monitor: MonitorId) -> Seen {
    Seen {
        window: w(window),
        monitor: Some(monitor),
        tileable: false,
        remote: false,
        route: None,
        floated: false,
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
    assert!(!model.add(w(1), Some(M1)));
    assert!(!model.add(w(1), Some(M2)));
    assert!(!model.add(w(9), Some(MonitorId(99))));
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
    model.suspend(w(3), None);
    assert!(model.knows(w(1)) && model.knows(w(2)) && model.knows(w(3)));
    assert!(!model.knows(w(9)));
    model.remove(w(3));
    assert!(!model.knows(w(3)));
}

#[test]
fn suspended_window_returns_to_its_place() {
    let mut model = three();
    assert!(model.suspend(w(1), None));
    assert_eq!(model.tiled(M1), ws(&[2, 3]));
    assert!(model.add(w(1), Some(M1)));
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
}

#[test]
fn suspended_place_is_clamped_to_the_shorter_stack() {
    let mut model = three();
    model.suspend(w(3), None);
    model.remove(w(2));
    model.add(w(3), Some(M1));
    assert_eq!(model.tiled(M1), ws(&[1, 3]));
}

#[test]
fn suspended_window_restored_elsewhere_joins_the_end() {
    let mut model = three();
    model.add(w(4), Some(M2));
    model.suspend(w(1), Some(M1));
    model.add(w(1), Some(M2));
    assert_eq!(model.tiled(M2), ws(&[4, 1]));
}

#[test]
fn removed_window_loses_its_suspended_place() {
    let mut model = three();
    model.suspend(w(1), None);
    model.remove(w(1));
    model.add(w(1), Some(M1));
    assert_eq!(model.tiled(M1), ws(&[2, 3, 1]));
}

#[test]
fn move_to_joins_the_end_of_the_other_monitor() {
    let mut model = three();
    model.add(w(4), Some(M2));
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
    assert!(!model.add(w(2), Some(M1)));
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
    assert!(model.add(w(2), Some(M1)));
}

// focus and swap

#[test]
fn focus_cycles_within_the_monitor() {
    let mut model = three();
    model.add(w(4), Some(M2));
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
    model.add(w(1), Some(M1));
    assert!(!model.swap_with_master(w(1)));
    assert!(!model.swap_with_master(w(9)));
}

// ratio and layout

#[test]
fn master_ratio_grows_and_shrinks_within_bounds() {
    let mut model = model();
    assert!(model.grow_master());
    assert_eq!(model.params().ratio.percent(), 55);
    assert!(model.shrink_master());
    assert!(model.shrink_master());
    assert_eq!(model.params().ratio.percent(), 45);

    let mut model = Model::new(LayoutParams {
        ratio: MasterRatio::new(MasterRatio::MAX),
        ..LayoutParams::default()
    });
    assert!(!model.grow_master());
}

#[test]
fn layout_places_each_monitor_independently() {
    let mut model = three();
    model.add(w(4), Some(M2));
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
fn next_layout_switches_every_monitor() {
    let mut model = three();
    model.add(w(4), Some(M1));
    let grid = model.layout();
    assert_eq!(model.next_layout(), LayoutMode::Dwindle);
    assert_eq!(model.params().mode, LayoutMode::Dwindle);
    assert_ne!(model.layout(), grid, "four windows leave the grid");
    assert_eq!(model.next_layout(), LayoutMode::Auto);
    assert_eq!(model.layout(), grid);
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
    model.add(w(4), Some(M1));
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
    model.add(w(4), Some(M1));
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
    model.add(w(5), Some(M2));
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
    model.add(w(5), Some(M2));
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
    assert!(model.suspend(w(2), None), "minimized");
    assert_eq!(model.workspace_of(w(2)), Some((M1, n(2))));
    model.show(M1, n(1));
    assert!(
        model.add(w(2), Some(M1)),
        "restored while workspace 2 is hidden"
    );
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
    model.add(w(5), Some(M2));
    model.show(M2, n(2));
    model.add(w(6), Some(M2));
    model.set_monitors(&[(M1, K1, LEFT)]);
    assert!(model.merge_detached(), "it did not come back");
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 5]));
    assert_eq!(model.parked(), ws(&[6]));
    assert_eq!(model.workspace_of(w(6)), Some((M1, n(2))));
}

#[test]
fn work_area_changes_keep_the_shown_workspace() {
    let mut model = three();
    model.show(M1, n(4));
    model.set_monitors(&[(M1, K1, RIGHT), (M2, K2, LEFT)]);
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
    model.suspend(w(2), None);
    model.toggle_float(w(3), M1);
    assert_eq!(model.occupied(M1), vec![n(1), n(5)]);
}

#[test]
fn occupied_follows_an_unplugged_monitor() {
    let mut model = three();
    model.add(w(5), Some(M2));
    model.send(w(5), n(3));
    model.set_monitors(&[(M1, K1, LEFT)]);
    assert_eq!(
        model.occupied(M1),
        vec![n(1)],
        "still waiting for monitor 2"
    );
    model.merge_detached();
    assert_eq!(model.occupied(M1), vec![n(1), n(3)]);
}

// monitors

#[test]
fn unplugged_monitor_hands_its_windows_to_the_first() {
    let mut model = three();
    model.add(w(4), Some(M2));
    model.add(w(5), Some(M2));
    model.set_monitors(&[(M1, K1, LEFT)]);
    assert!(model.has_detached());
    assert_eq!(
        model.tiled(M1),
        ws(&[1, 2, 3]),
        "not before the grace period ends"
    );
    assert!(model.merge_detached());
    assert!(!model.has_detached() && !model.merge_detached());
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 4, 5]));
}

#[test]
fn work_area_changes_move_the_tiles() {
    let mut model = three();
    let taskbar_on_top = Rect::new(0, 48, 1920, 1032);
    model.set_monitors(&[(M1, K1, taskbar_on_top), (M2, K2, RIGHT)]);
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
    assert_eq!(model.layout()[0].rect.y, 48 + 8);
}

#[test]
fn empty_monitor_list_is_ignored() {
    let mut model = three();
    model.set_monitors(&[]);
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
}

// show desktop (Win+D)

/// The tiled and parked windows of every workspace, in order.
fn arrangement(model: &Model) -> (Vec<Placement>, Vec<Option<(MonitorId, Workspace)>>) {
    let homes = (1..=9).map(|n| model.workspace_of(w(n))).collect();
    (model.layout(), homes)
}

/// `Win+D` minimizes every window at once, parked ones too, and Windows restores them in an order
/// of its own. Each window must come back to its own place in its own workspace.
#[test]
fn show_desktop_and_back_keeps_the_order() {
    let mut model = model();
    for n in 1..=4 {
        model.add(w(n), Some(M1));
    }
    for n in 1..=4 {
        assert!(model.suspend(w(n), None), "minimized");
    }
    for n in [2, 1, 4, 3] {
        assert!(model.add(w(n), Some(M1)), "restored");
    }
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 4]));
}

/// Live runs 1 and 2: a window parked on monitor 2 came back tiled on monitor 1. Restoring a
/// minimized window whose place is off-screen, Windows moves it onto the primary monitor, so the
/// monitor it shows up on says nothing about where it belongs.
#[test]
fn show_desktop_and_back_keeps_parked_windows_parked() {
    let mut model = model();
    for n in 1..=4 {
        model.add(w(n), Some(M1));
    }
    model.add(w(5), Some(M1));
    model.send(w(5), n(2));
    model.add(w(6), Some(M2));
    model.add(w(7), Some(M2));
    model.send(w(7), n(2));
    let before = arrangement(&model);

    for n in 1..=7 {
        assert!(model.suspend(w(n), None), "minimized");
    }
    // Shown windows are back on their monitor by the time ktwm looks, or still minimized to
    // -32000,-32000 (seen on no monitor). Windows pulled the parked ones onto the primary monitor.
    for (n, seen) in [
        (7, Some(M1)),
        (6, Some(M2)),
        (5, Some(M1)),
        (4, Some(M1)),
        (3, None),
        (2, Some(M1)),
        (1, Some(M1)),
    ] {
        assert!(model.add(w(n), seen), "restored");
    }
    assert_eq!(arrangement(&model), before);
}

#[test]
fn suspended_windows_are_skipped_by_focus_swap_and_parking() {
    let mut model = three();
    model.add(w(4), Some(M1));
    model.suspend(w(1), None);
    model.suspend(w(3), None);
    assert_eq!(model.focus_next(w(2)), Some(w(4)));
    assert_eq!(model.focus_prev(w(2)), Some(w(4)));
    assert!(
        model.swap_with_master(w(4)),
        "4 swaps with 2, the first tiled"
    );
    assert_eq!(model.tiled(M1), ws(&[4, 2]));
    model.add(w(1), Some(M1));
    model.add(w(3), Some(M1));
    assert_eq!(
        model.tiled(M1),
        ws(&[1, 4, 3, 2]),
        "suspended kept their places"
    );

    model.suspend(w(3), None);
    model.show(M1, n(2));
    assert_eq!(
        model.parked(),
        ws(&[1, 4, 2]),
        "a minimized window is not parked"
    );
    assert_eq!(model.workspace_of(w(3)), Some((M1, n(1))));
    assert!(!model.is_parked(w(3)) && !model.is_tiled(w(3)));
}

#[test]
fn windows_seen_on_no_monitor_are_tiled_only_when_known() {
    let mut model = three();
    assert!(
        !model.add(w(9), None),
        "a stranger off-screen is left alone"
    );
    assert!(!model.knows(w(9)));
    assert!(!model.sync(&[tile(1, M1), tile(2, M1), tile(3, M1), nowhere(9)]));
    model.suspend(w(2), None);
    assert!(model.sync(&[tile(1, M1), nowhere(2), tile(3, M1)]));
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
}

#[test]
fn closing_a_suspended_window_frees_its_workspace() {
    let mut model = three();
    model.send(w(3), n(4));
    model.show(M1, n(4));
    model.suspend(w(3), None);
    model.show(M1, n(1));
    assert!(model.remove(w(3)), "the bar must update");
    assert_eq!(model.occupied(M1), vec![n(1)]);
}

// focus reaching a parked window

/// Monitor 1 shows workspace 1 with windows 1 and 2; window 3 is parked on workspace 2.
fn one_parked() -> Model {
    let mut model = three();
    model.send(w(3), n(2));
    model
}

#[test]
fn focus_moved_to_a_parked_window_shows_its_workspace() {
    let mut model = one_parked();
    assert_eq!(
        model.follow_focus(w(3), FocusChange::Moved),
        Some((M1, n(2))),
        "Alt+Tab or a taskbar click"
    );
    assert_eq!(model.shown(M1), Some(n(2)));
    assert_eq!(
        model.follow_focus(w(3), FocusChange::Moved),
        None,
        "already shown"
    );
}

/// Live run 5: killing Explorer took the focused desktop window with it, Windows activated the
/// next window in z-order, a parked one, and monitor 2 switched workspace on its own. The same
/// happens when the focused window closes or is minimized.
#[test]
fn focus_falling_to_a_parked_window_keeps_the_workspace() {
    let mut model = one_parked();
    assert_eq!(model.follow_focus(w(3), FocusChange::Fallback), None);
    assert_eq!(model.shown(M1), Some(n(1)));
    assert_eq!(model.parked(), ws(&[3]));
}

#[test]
fn focus_on_a_shown_or_unknown_window_changes_nothing() {
    let mut model = one_parked();
    assert_eq!(model.follow_focus(w(1), FocusChange::Moved), None);
    assert_eq!(model.follow_focus(w(9), FocusChange::Moved), None);
    assert_eq!(model.shown(M1), Some(n(1)));
}

#[test]
fn focus_moved_to_a_minimized_parked_window_shows_its_workspace() {
    let mut model = one_parked();
    model.suspend(w(3), None);
    assert_eq!(
        model.follow_focus(w(3), FocusChange::Moved),
        Some((M1, n(2))),
        "restored from the taskbar: its workspace comes back with it"
    );
}

// monitors dropping out (sleep, docking)

/// Live run 8: after sleep, monitor 2's visible window was tiled on monitor 1 and monitor 2 came
/// back empty. On wake a DisplayPort monitor drops out for a moment; Windows moves its windows
/// onto the primary meanwhile, and the rescan in between saw only monitor 1.
#[test]
fn monitor_dropping_out_and_back_keeps_its_windows() {
    let mut model = three();
    model.add(w(5), Some(M2));
    model.add(w(6), Some(M2));
    model.send(w(6), n(2));
    let before = arrangement(&model);

    model.set_monitors(&[(M1, K1, LEFT)]);
    // Windows moved the visible window 5 onto monitor 1; 6 stayed parked off-screen.
    model.sync(&[
        tile(1, M1),
        tile(2, M1),
        tile(3, M1),
        tile(5, M1),
        nowhere(6),
    ]);
    model.set_monitors(&[(M1, K1, LEFT), (M2, K2, RIGHT)]);
    model.sync(&[
        tile(1, M1),
        tile(2, M1),
        tile(3, M1),
        tile(5, M1),
        nowhere(6),
    ]);
    assert_eq!(arrangement(&model), before);
}

/// A monitor back from sleep may get a new handle; its device name (key) is the same.
#[test]
fn monitor_back_with_a_new_handle_is_recognised_by_its_key() {
    const M3: MonitorId = MonitorId(3);
    let mut model = three();
    model.add(w(5), Some(M2));
    model.show(M2, n(4));
    model.set_monitors(&[(M1, K1, LEFT)]);
    model.set_monitors(&[(M1, K1, LEFT), (M3, K2, RIGHT)]);
    assert!(!model.has_detached());
    assert_eq!(model.shown(M3), Some(n(4)));
    assert_eq!(model.workspace_of(w(5)), Some((M3, n(1))));
    assert_eq!(model.shown(M2), None, "the old handle is gone");
}

#[test]
fn windows_of_a_detached_monitor_wait_where_they_are() {
    let mut model = three();
    model.add(w(5), Some(M2));
    model.add(w(6), Some(M2));
    model.set_monitors(&[(M1, K1, LEFT)]);
    assert!(model.is_detached(w(5)) && !model.is_detached(w(1)));
    assert!(
        !model.is_parked(w(5)),
        "not parked: left where Windows put it"
    );
    assert!(model.parked().is_empty());
    assert_eq!(model.layout().len(), 3, "only monitor 1 is laid out");
    assert!(
        !model.move_to(w(5), M1),
        "Windows moving it is not the user dragging it"
    );
    assert!(!model.add(w(5), Some(M1)));
    assert_eq!(model.monitor_of(w(5)), None);
    assert!(
        !model.show(M2, n(2)),
        "a detached monitor shows nothing new"
    );
    assert_eq!(model.follow_focus(w(5), FocusChange::Moved), None);
    model.suspend(w(6), None);
    assert!(
        model.add(w(6), Some(M1)),
        "restored while its monitor is away"
    );
    assert!(model.is_detached(w(6)), "still waits for monitor 2");
    model.add(w(9), Some(M1));
    assert_eq!(
        model.tiled(M1),
        ws(&[1, 2, 3, 9]),
        "new windows tile as usual"
    );
}

/// Live run 9: with only the first scan after the return protected, monitor 2's window still
/// ended up on monitor 1: more scans (wake brings several display broadcasts) and the window's
/// own location events saw it on monitor 1 before ktwm's move back landed.
#[test]
fn windows_of_a_returned_monitor_stay_until_it_settles() {
    let mut model = three();
    model.add(w(5), Some(M2));
    model.set_monitors(&[(M1, K1, LEFT)]);
    model.set_monitors(&[(M1, K1, LEFT), (M2, K2, RIGHT)]);
    assert!(model.has_returned());
    let seen_on_m1 = [tile(1, M1), tile(2, M1), tile(3, M1), tile(5, M1)];
    for _ in 0..3 {
        assert!(!model.sync(&seen_on_m1), "another scan while it settles");
        assert!(
            !model.move_to(w(5), M1),
            "a location event while it settles"
        );
    }
    assert_eq!(model.tiled(M2), ws(&[5]));
    model.settle_returned();
    assert!(!model.has_returned());
    assert!(
        model.move_to(w(5), M1),
        "a drag after that moves it as usual"
    );
}

/// Live run 10: monitor 2's window was still tiled on monitor 1 after wake, with no move logged.
/// Windows had moved it to monitor 1 while monitor 2 was away; it went non-tileable for a while
/// (behind the lock screen) and became tileable again after monitor 2 had settled, still on
/// monitor 1. It never changed monitor while suspended, so it goes home.
#[test]
fn window_suspended_while_its_monitor_was_away_goes_home() {
    let mut model = three();
    model.add(w(5), Some(M2));
    model.set_monitors(&[(M1, K1, LEFT)]);
    // Windows moved 5 onto monitor 1; then it was cloaked behind the lock screen.
    model.suspend(w(5), Some(M1));
    model.set_monitors(&[(M1, K1, LEFT), (M2, K2, RIGHT)]);
    model.settle_returned();
    assert!(
        model.add(w(5), Some(M1)),
        "uncloaked at sign-in, still on monitor 1"
    );
    assert_eq!(model.tiled(M2), ws(&[5]));
}

/// Monitor 2 (windows 5 on workspace 1, 6 on workspace 2, shown) was unplugged long enough to
/// merge into monitor 1.
fn merged_away() -> Model {
    let mut model = three();
    model.add(w(5), Some(M2));
    model.show(M2, n(2));
    model.add(w(6), Some(M2));
    model.set_monitors(&[(M1, K1, LEFT)]);
    assert!(model.merge_detached());
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 5]));
    model
}

/// Live run 12: the replugged monitor took 27 s to come back, past the grace period; it came back
/// empty and its windows stayed on the laptop screen.
#[test]
fn redocked_monitor_gets_its_windows_back() {
    let mut model = merged_away();
    let m3 = MonitorId(3);
    model.set_monitors(&[(M1, K1, LEFT), (m3, K2, RIGHT)]);
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3]));
    assert_eq!(model.shown(m3), Some(n(2)), "its shown workspace too");
    assert_eq!(model.tiled(m3), ws(&[6]));
    assert_eq!(model.workspace_of(w(5)), Some((m3, n(1))));
    assert!(
        model.has_returned(),
        "Windows' own moves do not re-home them"
    );
    assert!(!model.sync(&[
        tile(1, M1),
        tile(2, M1),
        tile(3, M1),
        tile(5, M1),
        tile(6, M1)
    ]));
    assert_eq!(model.tiled(m3), ws(&[6]));
}

#[test]
fn windows_the_user_moved_after_the_merge_stay_where_they_are() {
    let mut model = merged_away();
    assert!(model.send(w(5), n(3)), "sent to another workspace");
    assert_eq!(model.toggle_float(w(6), M1), FloatToggle::Floated);
    model.add(w(7), Some(M1));
    let m3 = MonitorId(3);
    model.set_monitors(&[(M1, K1, LEFT), (m3, K2, RIGHT)]);
    assert!(model.tiled(m3).is_empty());
    assert_eq!(model.workspace_of(w(5)), Some((M1, n(3))));
    assert_eq!(model.float_reason(w(6)), Some(FloatReason::User));
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 7]));
}

#[test]
fn a_new_monitor_still_starts_empty() {
    let mut model = merged_away();
    model.set_monitors(&[(M1, K1, LEFT), (MonitorId(3), MonitorKey(3), RIGHT)]);
    assert!(model.tiled(MonitorId(3)).is_empty());
    assert_eq!(model.tiled(M1), ws(&[1, 2, 3, 5]));
}
