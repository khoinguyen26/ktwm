//! The remote workspace (`docs/design/remote-workspace.md`): Remote Desktop and Hyper-V windows
//! join it, and every window on it floats. It is listed like the numbered workspaces, so its
//! windows are parked while another workspace is shown, focus cycles through them, and they move
//! to the same workspace of another monitor; but [`Model::layout`] places none of them, so ktwm
//! never resizes them.

use super::{Model, MonitorId, WindowId};
use crate::engine::workspace::Workspace;

impl Model {
    /// Lists a remote-session window on the remote workspace of `monitor` (`None`: on no
    /// monitor), where it floats. A window the model knows already is handled by [`Model::add`]
    /// (a suspended one returns to its place, wherever that is). Returns whether it was listed or
    /// returned; one on no monitor or an unknown one is not listed.
    pub fn add_remote(&mut self, window: WindowId, monitor: Option<MonitorId>) -> bool {
        if self.knows(window) {
            return self.add(window, monitor);
        }
        let Some(m) =
            monitor.and_then(|id| self.monitors.iter_mut().find(|m| m.id == id && !m.detached))
        else {
            return false;
        };
        m.workspaces[Workspace::REMOTE.index()].push(window);
        true
    }

    /// Whether `window` is listed on a remote workspace, suspended or not.
    #[must_use]
    pub fn on_remote(&self, window: WindowId) -> bool {
        self.locate(window).is_some_and(|l| l.workspace.is_remote())
    }

    /// The windows of every shown remote workspace that are not suspended: they belong on screen,
    /// where they were before they were parked.
    #[must_use]
    pub fn shown_floating(&self) -> Vec<WindowId> {
        self.monitors
            .iter()
            .filter(|m| !m.detached && m.shown.is_remote())
            .flat_map(|m| self.active(&m.workspaces[Workspace::REMOTE.index()]))
            .collect()
    }

    /// Appends `window` to `monitor`'s shown workspace, or with `remote` to its remote workspace,
    /// which the monitor then shows (the user put the window where they are looking). `false`
    /// for an unknown monitor.
    pub(super) fn push_home(&mut self, window: WindowId, monitor: MonitorId, remote: bool) -> bool {
        if !remote {
            return self.push_shown(window, monitor);
        }
        let Some(m) = self
            .monitors
            .iter_mut()
            .find(|m| m.id == monitor && !m.detached)
        else {
            return false;
        };
        m.workspaces[Workspace::REMOTE.index()].push(window);
        m.shown = Workspace::REMOTE;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FloatToggle, FocusChange, Model, MonitorId, MonitorKey, Seen, WindowId};
    use crate::engine::layout::LayoutParams;
    use crate::engine::{Rect, Workspace};

    const M1: MonitorId = MonitorId(1);
    const M2: MonitorId = MonitorId(2);
    const REMOTE: Workspace = Workspace::REMOTE;

    const fn w(n: isize) -> WindowId {
        WindowId(n)
    }

    fn n(number: u8) -> Workspace {
        Workspace::from_number(number).unwrap_or_default()
    }

    /// Two monitors; monitor 1 tiles windows 1 and 2, and remote window 10 is on its remote
    /// workspace, which is hidden.
    fn model() -> Model {
        let mut model = Model::new(LayoutParams::default());
        model.set_monitors(&[
            (M1, MonitorKey(1), Rect::new(0, 0, 1920, 1032)),
            (M2, MonitorKey(2), Rect::new(1920, 0, 1920, 1160)),
        ]);
        assert!(model.add(w(1), Some(M1)));
        assert!(model.add(w(2), Some(M1)));
        assert!(model.add_remote(w(10), Some(M1)));
        model
    }

    fn seen(window: isize, monitor: MonitorId, remote: bool) -> Seen {
        Seen {
            window: w(window),
            monitor: Some(monitor),
            tileable: true,
            remote,
            route: None,
            floated: false,
        }
    }

    #[test]
    fn a_new_remote_window_joins_the_hidden_remote_workspace_and_is_parked() {
        let model = model();
        assert_eq!(model.workspace_of(w(10)), Some((M1, REMOTE)));
        assert!(model.on_remote(w(10)) && !model.on_remote(w(1)));
        assert!(model.is_parked(w(10)));
        assert_eq!(model.parked(), vec![w(10)]);
        assert_eq!(model.occupied(M1), vec![n(1), REMOTE]);
        assert!(model.shown_floating().is_empty());
        let placed: Vec<WindowId> = model.layout().iter().map(|p| p.window).collect();
        assert_eq!(placed, vec![w(1), w(2)]);
    }

    #[test]
    fn remote_windows_on_no_monitor_or_an_unknown_one_are_not_listed() {
        let mut model = model();
        assert!(!model.add_remote(w(11), None));
        assert!(!model.add_remote(w(11), Some(MonitorId(99))));
        assert!(!model.knows(w(11)));
    }

    #[test]
    fn the_shown_remote_workspace_is_never_laid_out() {
        let mut model = model();
        assert!(model.show(M1, REMOTE));
        assert!(model.layout().is_empty(), "monitor 2 is empty too");
        assert_eq!(model.shown_floating(), vec![w(10)]);
        assert_eq!(model.parked(), vec![w(1), w(2)]);
        assert_eq!(model.tiled(M1), vec![w(10)]);
    }

    #[test]
    fn focus_cycles_through_remote_windows_in_the_order_they_joined() {
        let mut model = model();
        assert!(model.add_remote(w(11), Some(M1)));
        assert_eq!(model.focus_next(w(10)), Some(w(11)));
        assert_eq!(model.focus_prev(w(10)), Some(w(11)));
        assert!(!model.swap_with_master(w(11)), "no layout, nothing to swap");
        assert_eq!(model.workspace_of(w(11)), Some((M1, REMOTE)));
    }

    #[test]
    fn float_toggle_leaves_remote_windows_alone() {
        let mut model = model();
        model.show(M1, REMOTE);
        assert_eq!(model.toggle_float(w(10), M1), FloatToggle::Unchanged);
        assert_eq!(model.workspace_of(w(10)), Some((M1, REMOTE)));
        assert_eq!(model.float_reason(w(10)), None);
    }

    #[test]
    fn sending_moves_windows_in_and_out_of_the_remote_workspace() {
        let mut model = model();
        assert!(model.send(w(10), n(1)), "a remote window tiles on 1");
        assert_eq!(model.tiled(M1), vec![w(1), w(2), w(10)]);
        assert!(model.send(w(2), REMOTE), "any window can float there");
        assert!(model.on_remote(w(2)));
        assert!(model.is_parked(w(2)));
    }

    #[test]
    fn a_remote_window_sent_to_a_numbered_workspace_stays_there_on_a_scan() {
        let mut model = model();
        model.send(w(10), n(1));
        model.sync(&[seen(1, M1, false), seen(2, M1, false), seen(10, M1, true)]);
        assert_eq!(model.workspace_of(w(10)), Some((M1, n(1))));
    }

    #[test]
    fn a_scan_lists_new_remote_windows_without_switching() {
        let mut model = model();
        model.sync(&[
            seen(1, M1, false),
            seen(2, M1, false),
            seen(10, M1, true),
            seen(20, M2, true),
        ]);
        assert_eq!(model.workspace_of(w(20)), Some((M2, REMOTE)));
        assert_eq!(model.shown(M2), Some(n(1)));
        assert!(model.is_parked(w(20)));
        assert_eq!(model.workspace_of(w(10)), Some((M1, REMOTE)), "kept");
    }

    #[test]
    fn a_remote_window_dragged_to_another_monitor_takes_its_remote_workspace() {
        let mut model = model();
        model.show(M1, REMOTE);
        assert!(model.move_to(w(10), M2));
        assert_eq!(model.workspace_of(w(10)), Some((M2, REMOTE)));
        assert_eq!(model.shown(M2), Some(REMOTE));
        assert_eq!(model.shown_floating(), vec![w(10)]);
    }

    #[test]
    fn a_full_screen_remote_window_keeps_its_slot_and_is_not_parked() {
        let mut model = model();
        model.show(M1, REMOTE);
        assert!(model.suspend(w(10), Some(M1)));
        assert!(model.show(M1, n(1)));
        assert!(
            !model.parked().contains(&w(10)),
            "suspended windows stay on screen"
        );
        assert_eq!(model.occupied(M1), vec![n(1), REMOTE]);
        assert!(model.add_remote(w(10), Some(M1)), "back from full screen");
        assert_eq!(model.workspace_of(w(10)), Some((M1, REMOTE)));
        assert!(model.is_parked(w(10)));
    }

    #[test]
    fn activating_a_parked_remote_window_shows_the_remote_workspace() {
        let mut model = model();
        assert_eq!(
            model.follow_focus(w(10), FocusChange::Moved),
            Some((M1, REMOTE))
        );
        assert_eq!(model.shown_floating(), vec![w(10)]);
    }

    #[test]
    fn an_unplugged_monitors_remote_windows_join_the_primarys_remote_workspace() {
        let mut model = model();
        assert!(model.add_remote(w(20), Some(M2)));
        model.set_monitors(&[(M1, MonitorKey(1), Rect::new(0, 0, 1920, 1032))]);
        assert!(model.merge_detached());
        assert_eq!(model.workspace_of(w(20)), Some((M1, REMOTE)));
        assert_eq!(model.workspace_of(w(10)), Some((M1, REMOTE)));
    }
}
