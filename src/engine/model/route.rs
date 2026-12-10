//! The user's workspace rules (`docs/design/rules.md`): an app's first window joins the workspace
//! its rule names, on the monitor it opens on, instead of the shown one. When that workspace is
//! hidden the window is parked straight away, and the monitor keeps showing what it showed.
//!
//! "First" means the model lists no other window that matched the same rule: tiled, parked, or
//! suspended. So an app's later windows (a meeting, a message) open where the user is, and once
//! all its windows have closed, the next one is routed again.

use super::{Model, MonitorId, WindowId};
use crate::engine::rules::{Route, RuleId};
use crate::engine::workspace::Workspace;

impl Model {
    /// Lists `window`, seen on `monitor` (`None`: on none), following `route`, the workspace rule
    /// it matches if any. A window the model knows already is handled by [`Model::add`] (a
    /// suspended one returns to its own place): rules only place new windows. Returns whether the
    /// window was listed.
    pub fn add_routed(
        &mut self,
        window: WindowId,
        monitor: Option<MonitorId>,
        route: Option<Route>,
    ) -> bool {
        self.tag(window, route);
        let target = route
            .filter(|r| !self.knows(window) && (r.all || !self.rule_listed(r.rule, window)))
            .map(|r| r.workspace);
        match (target, monitor) {
            (Some(workspace), Some(monitor)) => self.push_to(window, monitor, workspace),
            _ => self.add(window, monitor),
        }
    }

    /// Remembers which workspace rule `window` matches, or that it matches none.
    pub(super) fn tag(&mut self, window: WindowId, route: Option<Route>) {
        match route {
            Some(r) => self.routes.insert(window, r.rule),
            None => self.routes.remove(&window),
        };
    }

    /// Whether a window other than `except` that matched `rule` is listed.
    fn rule_listed(&self, rule: RuleId, except: WindowId) -> bool {
        self.routes
            .iter()
            .any(|(&w, &r)| r == rule && w != except && self.locate(w).is_some())
    }

    /// Appends `window` to `workspace` of `monitor`, shown or not; `false` for an unknown or
    /// detached monitor.
    fn push_to(&mut self, window: WindowId, monitor: MonitorId, workspace: Workspace) -> bool {
        let Some(m) = self
            .monitors
            .iter_mut()
            .find(|m| m.id == monitor && !m.detached)
        else {
            return false;
        };
        m.workspaces[workspace.index()].push(window);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FloatToggle, Model, MonitorId, MonitorKey, Seen, WindowId};
    use crate::engine::layout::LayoutParams;
    use crate::engine::rules::{Route, RuleId};
    use crate::engine::{Rect, Workspace};

    const M1: MonitorId = MonitorId(1);
    const M2: MonitorId = MonitorId(2);

    const fn w(n: isize) -> WindowId {
        WindowId(n)
    }

    fn n(number: u8) -> Workspace {
        Workspace::from_number(number).unwrap_or_default()
    }

    /// Rule `rule` (from 0) sends the app's first window to workspace `number` (0: `RDP`).
    fn first(rule: usize, number: u8) -> Option<Route> {
        Some(Route {
            rule: RuleId(rule),
            workspace: n(number),
            all: false,
        })
    }

    fn every(rule: usize, number: u8) -> Option<Route> {
        first(rule, number).map(|r| Route { all: true, ..r })
    }

    /// Two monitors; monitor 1 shows workspace 1 and tiles window 1.
    fn model() -> Model {
        let mut model = Model::new(LayoutParams::default());
        model.set_monitors(&[
            (M1, MonitorKey(1), Rect::new(0, 0, 1920, 1032)),
            (M2, MonitorKey(2), Rect::new(1920, 0, 1920, 1160)),
        ]);
        assert!(model.add(w(1), Some(M1)));
        model
    }

    fn placed(model: &Model) -> Vec<WindowId> {
        model.layout().iter().map(|p| p.window).collect()
    }

    fn seen(window: isize, route: Option<Route>) -> Seen {
        Seen {
            window: w(window),
            monitor: Some(M1),
            tileable: true,
            remote: false,
            route,
            floated: false,
        }
    }

    #[test]
    fn an_apps_first_window_is_parked_on_its_workspace_quietly() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert_eq!(model.workspace_of(w(2)), Some((M1, n(8))));
        assert!(model.is_parked(w(2)));
        assert_eq!(
            model.shown(M1),
            Some(n(1)),
            "the monitor keeps its workspace"
        );
        assert_eq!(model.occupied(M1), vec![n(1), n(8)]);
        assert_eq!(placed(&model), vec![w(1)]);
    }

    #[test]
    fn later_windows_of_the_app_open_where_the_user_is() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.add_routed(w(3), Some(M1), first(0, 8)));
        assert_eq!(model.workspace_of(w(3)), Some((M1, n(1))));
        assert_eq!(placed(&model), vec![w(1), w(3)]);
    }

    #[test]
    fn windows_all_routes_every_window() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), every(0, 8)));
        assert!(model.add_routed(w(3), Some(M1), every(0, 8)));
        assert_eq!(model.workspace_of(w(3)), Some((M1, n(8))));
        assert_eq!(model.parked(), vec![w(2), w(3)]);
    }

    #[test]
    fn each_rule_has_its_own_first_window() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.add_routed(w(3), Some(M1), first(1, 9)));
        assert_eq!(model.workspace_of(w(3)), Some((M1, n(9))));
    }

    #[test]
    fn a_window_routed_to_the_shown_workspace_just_tiles() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M2), first(0, 1)));
        assert_eq!(model.workspace_of(w(2)), Some((M2, n(1))));
        assert!(!model.is_parked(w(2)));
        assert_eq!(placed(&model), vec![w(1), w(2)]);
    }

    #[test]
    fn once_the_apps_windows_close_the_next_one_is_routed_again() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.add_routed(w(3), Some(M1), first(0, 8)));
        assert!(model.remove(w(2)));
        assert!(model.add_routed(w(4), Some(M1), first(0, 8)));
        assert_eq!(
            model.workspace_of(w(4)),
            Some((M1, n(1))),
            "window 3 is still open"
        );
        assert!(model.remove(w(3)));
        assert!(model.remove(w(4)));
        assert!(model.add_routed(w(5), Some(M1), first(0, 8)));
        assert_eq!(model.workspace_of(w(5)), Some((M1, n(8))));
    }

    #[test]
    fn a_minimized_first_window_still_counts_and_returns_to_its_place() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.suspend(w(2), None));
        assert!(model.add_routed(w(3), Some(M1), first(0, 8)));
        assert_eq!(model.workspace_of(w(3)), Some((M1, n(1))));
        // Restored: back on workspace 8, not routed again.
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert_eq!(model.workspace_of(w(2)), Some((M1, n(8))));
        assert!(model.is_parked(w(2)));
    }

    #[test]
    fn a_restored_first_window_still_counts() {
        // Callers pass the route even for windows the model knows: the tag is what counts.
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.suspend(w(2), None));
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.add_routed(w(3), Some(M1), first(0, 8)));
        assert_eq!(
            model.workspace_of(w(3)),
            Some((M1, n(1))),
            "window 2 still counts"
        );
    }

    #[test]
    fn a_window_the_user_moved_stays_where_they_put_it() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.send(w(2), n(3)));
        assert!(!model.add_routed(w(2), Some(M1), first(0, 8)));
        assert_eq!(model.workspace_of(w(2)), Some((M1, n(3))));
    }

    #[test]
    fn a_window_the_user_floated_does_not_count() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 1)));
        assert_eq!(model.toggle_float(w(2), M1), FloatToggle::Floated);
        assert!(model.add_routed(w(3), Some(M1), first(0, 8)));
        assert_eq!(model.workspace_of(w(3)), Some((M1, n(8))));
    }

    #[test]
    fn a_route_to_rdp_floats_on_the_hidden_remote_workspace() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 0)));
        assert!(model.on_remote(w(2)) && model.is_parked(w(2)));
        assert_eq!(model.shown(M1), Some(n(1)));
        assert!(model.show(M1, Workspace::REMOTE));
        assert_eq!(model.shown_floating(), vec![w(2)]);
        assert!(placed(&model).is_empty(), "never laid out");
    }

    #[test]
    fn windows_on_no_monitor_or_an_unknown_one_are_not_listed() {
        let mut model = model();
        assert!(!model.add_routed(w(2), None, first(0, 8)));
        assert!(!model.add_routed(w(2), Some(MonitorId(99)), first(0, 8)));
        assert!(!model.knows(w(2)));
        assert!(model.add_routed(w(3), Some(M1), first(0, 8)));
        assert_eq!(
            model.workspace_of(w(3)),
            Some((M1, n(8))),
            "window 2 never counted"
        );
    }

    #[test]
    fn a_scan_routes_the_first_new_window_in_scan_order() {
        let mut model = model();
        assert!(model.sync(&[seen(1, None), seen(2, first(0, 8)), seen(3, first(0, 8))]));
        assert_eq!(model.workspace_of(w(2)), Some((M1, n(8))));
        assert_eq!(model.workspace_of(w(3)), Some((M1, n(1))));
        assert_eq!(model.shown(M1), Some(n(1)));
    }

    #[test]
    fn a_new_float_rule_takes_windows_off_their_workspace() {
        let mut model = model();
        assert!(model.add_routed(w(2), Some(M1), first(0, 8)));
        assert!(model.is_parked(w(2)));
        let floated = Seen {
            tileable: false,
            floated: true,
            ..seen(2, None)
        };
        assert!(model.sync(&[seen(1, None), floated]));
        assert!(
            !model.knows(w(2)),
            "floating windows belong to no workspace"
        );
        assert!(model.parked().is_empty());
        assert_eq!(model.occupied(M1), vec![n(1)]);
    }

    #[test]
    fn a_scan_never_routes_windows_it_already_lists() {
        let mut model = model();
        // A rule for window 1's app appears (the config file changed) and a new window opens.
        assert!(model.sync(&[seen(2, first(0, 8)), seen(1, first(0, 8))]));
        assert_eq!(model.workspace_of(w(1)), Some((M1, n(1))), "already listed");
        assert_eq!(
            model.workspace_of(w(2)),
            Some((M1, n(1))),
            "window 1 is the app's first window"
        );
    }
}
