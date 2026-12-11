//! Moving focus and windows to the monitor beside (`docs/design/monitors.md`): monitors are
//! ordered by screen position, left to right, and the order wraps.

use super::{Model, MonitorId, WindowId};
use crate::engine::command::Direction;

impl Model {
    /// The attached monitor beside `monitor` in `direction`: monitors are ordered by the left
    /// edge of their work area, then the top edge, wrapping. `None` when there is no other one
    /// or `monitor` is not attached.
    #[must_use]
    pub fn beside(&self, monitor: MonitorId, direction: Direction) -> Option<MonitorId> {
        let mut order: Vec<_> = self
            .monitors
            .iter()
            .filter(|m| !m.detached)
            .map(|m| (m.work_area.x, m.work_area.y, m.id))
            .collect();
        order.sort_unstable();
        let n = order.len();
        let i = order.iter().position(|&(_, _, id)| id == monitor)?;
        if n < 2 {
            return None;
        }
        let j = match direction {
            Direction::Left => (i + n - 1) % n,
            Direction::Right => (i + 1) % n,
        };
        Some(order[j].2)
    }

    /// `Ctrl+Alt+Shift+,` / `.`: moves a tiled window on screen to the end of the shown
    /// workspace of the monitor beside its own, as dragging it there does, and returns that
    /// monitor. Windows of the remote workspace float, so they stay; so does any window when the
    /// other monitor shows its remote workspace, where it would float left behind.
    pub fn send_beside(&mut self, window: WindowId, direction: Direction) -> Option<MonitorId> {
        if self.is_parked(window) || self.on_remote(window) || !self.is_tiled(window) {
            return None;
        }
        let target = self.beside(self.monitor_of(window)?, direction)?;
        if self.shown(target)?.is_remote() {
            return None;
        }
        self.move_to(window, target).then_some(target)
    }

    /// The windows of `monitor`'s shown workspace in layout order, minimized and maximized ones
    /// included.
    #[must_use]
    pub fn shown_windows(&self, monitor: MonitorId) -> Vec<WindowId> {
        self.attached(monitor)
            .map_or_else(Vec::new, |m| m.workspaces[m.shown.index()].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Model, MonitorId, MonitorKey, WindowId};
    use crate::engine::command::Direction::{Left, Right};
    use crate::engine::layout::LayoutParams;
    use crate::engine::{Rect, Size, Workspace};

    const LAPTOP: MonitorId = MonitorId(1);
    const MIDDLE: MonitorId = MonitorId(2);
    const RIGHT: MonitorId = MonitorId(3);

    const fn w(n: isize) -> WindowId {
        WindowId(n)
    }

    fn n(number: u8) -> Workspace {
        Workspace::from_number(number).unwrap_or_default()
    }

    /// Monitors listed primary first (the middle one), as `ktwm-cli list` numbers them, not in
    /// screen order: a laptop on the left, the primary in the middle, a third on the right.
    fn three() -> Model {
        let mut model = Model::new(LayoutParams::default());
        model.set_monitors(&[
            (MIDDLE, MonitorKey(2), Rect::new(0, 0, 2560, 1400)),
            (LAPTOP, MonitorKey(1), Rect::new(-1920, 200, 1920, 1032)),
            (RIGHT, MonitorKey(3), Rect::new(2560, 0, 1920, 1032)),
        ]);
        model
    }

    fn two() -> Model {
        let mut model = Model::new(LayoutParams::default());
        model.set_monitors(&[
            (MIDDLE, MonitorKey(2), Rect::new(0, 0, 2560, 1400)),
            (LAPTOP, MonitorKey(1), Rect::new(-1920, 200, 1920, 1032)),
        ]);
        model
    }

    #[test]
    fn monitors_beside_follow_screen_position_and_wrap() {
        let model = three();
        assert_eq!(model.beside(MIDDLE, Left), Some(LAPTOP));
        assert_eq!(model.beside(MIDDLE, Right), Some(RIGHT));
        assert_eq!(model.beside(RIGHT, Right), Some(LAPTOP));
        assert_eq!(model.beside(LAPTOP, Left), Some(RIGHT));
    }

    #[test]
    fn with_two_monitors_both_ways_reach_the_other() {
        let model = two();
        assert_eq!(model.beside(MIDDLE, Left), Some(LAPTOP));
        assert_eq!(model.beside(MIDDLE, Right), Some(LAPTOP));
        assert_eq!(model.beside(LAPTOP, Right), Some(MIDDLE));
    }

    #[test]
    fn stacked_monitors_are_ordered_top_to_bottom() {
        let mut model = Model::new(LayoutParams::default());
        model.set_monitors(&[
            (MIDDLE, MonitorKey(2), Rect::new(0, 1080, 1920, 1032)),
            (LAPTOP, MonitorKey(1), Rect::new(0, 0, 1920, 1032)),
        ]);
        assert_eq!(model.beside(LAPTOP, Right), Some(MIDDLE));
        assert_eq!(model.beside(MIDDLE, Left), Some(LAPTOP));
    }

    #[test]
    fn one_monitor_or_an_unknown_one_has_nothing_beside() {
        let mut model = Model::new(LayoutParams::default());
        model.set_monitors(&[(MIDDLE, MonitorKey(2), Rect::new(0, 0, 2560, 1400))]);
        assert_eq!(model.beside(MIDDLE, Left), None);
        assert_eq!(three().beside(MonitorId(99), Right), None);
    }

    #[test]
    fn a_detached_monitor_is_skipped() {
        let mut model = three();
        assert!(model.add(w(1), Some(RIGHT)));
        model.set_monitors(&[
            (MIDDLE, MonitorKey(2), Rect::new(0, 0, 2560, 1400)),
            (LAPTOP, MonitorKey(1), Rect::new(-1920, 200, 1920, 1032)),
        ]);
        assert!(model.has_detached());
        assert_eq!(model.beside(MIDDLE, Right), Some(LAPTOP));
        assert_eq!(model.beside(RIGHT, Left), None);
    }

    #[test]
    fn a_sent_window_joins_the_end_of_the_shown_workspace_beside() {
        let mut model = two();
        assert!(model.add(w(1), Some(MIDDLE)));
        assert!(model.add(w(2), Some(MIDDLE)));
        assert!(model.add(w(3), Some(LAPTOP)));
        assert!(model.show(LAPTOP, n(4)));
        assert!(model.add(w(4), Some(LAPTOP)));
        assert!(model.learn_minimum(w(1), Size::new(900, 600)));

        assert_eq!(model.send_beside(w(1), Right), Some(LAPTOP));
        assert_eq!(model.tiled(MIDDLE), vec![w(2)]);
        assert_eq!(model.tiled(LAPTOP), vec![w(4), w(1)]);
        assert_eq!(model.workspace_of(w(1)), Some((LAPTOP, n(4))));
        assert_eq!(
            model.shown(LAPTOP),
            Some(n(4)),
            "the monitor keeps its workspace"
        );
        assert_eq!(model.minimum(w(1)), Size::default(), "measured again there");
        assert!(model.is_parked(w(3)));
    }

    #[test]
    fn floating_parked_remote_and_unknown_windows_stay() {
        let mut model = two();
        assert!(model.add(w(1), Some(MIDDLE)));
        assert!(model.add(w(2), Some(MIDDLE)));
        assert!(model.send(w(2), n(2)));
        assert!(model.add_remote(w(10), Some(MIDDLE)));
        assert!(model.add(w(5), Some(MIDDLE)));
        assert_ne!(
            model.toggle_float(w(5), MIDDLE),
            super::super::FloatToggle::Unchanged
        );
        assert!(model.add(w(6), Some(MIDDLE)));
        assert!(model.suspend(w(6), Some(MIDDLE)));

        for window in [w(2), w(10), w(5), w(6), w(99)] {
            assert_eq!(model.send_beside(window, Left), None, "{window}");
        }
        assert!(model.show(MIDDLE, Workspace::REMOTE));
        assert_eq!(model.send_beside(w(10), Left), None);
        assert_eq!(model.tiled(LAPTOP), vec![]);
    }

    #[test]
    fn nothing_moves_to_a_monitor_showing_its_remote_workspace() {
        let mut model = two();
        assert!(model.add(w(1), Some(MIDDLE)));
        assert!(model.show(LAPTOP, Workspace::REMOTE));
        assert_eq!(model.send_beside(w(1), Left), None);
        assert_eq!(model.tiled(MIDDLE), vec![w(1)]);
    }

    #[test]
    fn nothing_moves_with_one_monitor() {
        let mut model = Model::new(LayoutParams::default());
        model.set_monitors(&[(MIDDLE, MonitorKey(2), Rect::new(0, 0, 2560, 1400))]);
        assert!(model.add(w(1), Some(MIDDLE)));
        assert_eq!(model.send_beside(w(1), Right), None);
    }

    #[test]
    fn shown_windows_include_maximized_and_minimized_ones() {
        let mut model = two();
        assert!(model.add(w(1), Some(MIDDLE)));
        assert!(model.add(w(2), Some(MIDDLE)));
        assert!(model.suspend(w(1), Some(MIDDLE)));
        assert_eq!(model.tiled(MIDDLE), vec![w(2)]);
        assert_eq!(model.shown_windows(MIDDLE), vec![w(1), w(2)]);
        assert_eq!(model.shown_windows(LAPTOP), vec![]);
    }
}
