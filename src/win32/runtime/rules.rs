//! The user's app rules at run time (`docs/configuration.md`): reading the config file again,
//! routing new windows, keeping focus where it was when a rule parks a new window, and what the
//! rules window needs when it opens and does when it closes (`docs/design/rules-window.md`).

use std::collections::HashSet;
use std::time::Instant;

use super::Runtime;
use crate::config;
use crate::engine::bar::height_for_dpi;
use crate::engine::{
    Context, Decision, IgnoreReason, MonitorId, Rules, WindowFacts, WindowId, classify,
};
use crate::win32::alert::alert;
use crate::win32::monitors::monitors;
use crate::win32::place::{self, Placed};
use crate::win32::rules_window::Opening;
use crate::win32::window::{exe_path_of, scan};

impl Runtime {
    /// Lists a window that became tileable. One ktwm knew returns to its place; a new one follows
    /// the user's workspace rules. A new window that a rule parks on a hidden workspace does not
    /// take the monitor there with it: focus does not follow it ([`Runtime::follow_focus`]).
    pub(super) fn add(
        &mut self,
        id: WindowId,
        facts: &WindowFacts,
        seen_on: Option<MonitorId>,
    ) -> bool {
        let new = !self.model.knows(id);
        // Always the real route, even for a known window: it keeps the window counted as its
        // app's first. The model never routes a window it knows.
        let route = self.rules.route(facts);
        if !self.model.add_routed(id, seen_on, route) {
            return false;
        }
        if let Some(route) = route.filter(|_| new)
            && let Some((monitor, workspace)) = self.model.workspace_of(id)
            && workspace == route.workspace
        {
            let parked = self.model.is_parked(id);
            let exe = if facts.exe.is_empty() {
                "?"
            } else {
                &facts.exe
            };
            eprintln!(
                "ktwm: {id} ({exe}) joined workspace {workspace} on monitor {} (rule {}){}",
                self.monitor_number(monitor),
                route.rule,
                if parked { ", which stays hidden" } else { "" }
            );
            if parked {
                self.routed.insert(id, Instant::now());
                // Apps such as Explorer activate a window before it is listed, so its focus
                // event came and went before the rule parked it.
                if place::foreground() == Some(id) {
                    let previous = if self.foreground == Some(id) {
                        self.prior_foreground
                    } else {
                        self.foreground
                    };
                    self.keep_focus(previous, id);
                }
            }
        }
        true
    }

    /// `routed`, a window that a rule just parked on a hidden workspace, took focus as it opened:
    /// give focus back to `previous` if it is still on screen, else to the workspace shown where
    /// `routed` belongs, so the monitor keeps showing what it showed.
    pub(super) fn keep_focus(&mut self, previous: Option<WindowId>, routed: WindowId) {
        if self.dry_run {
            return;
        }
        eprintln!("ktwm: {routed} opened on a hidden workspace; focus stays where it was");
        let back =
            previous.filter(|&p| p != routed && !self.model.is_parked(p) && self.on_screen(p));
        if let Some(window) = back {
            if !place::focus(window) {
                eprintln!("ktwm: Windows did not allow changing focus");
            }
        } else if let Some(monitor) = self.model.monitor_of(routed)
            && let Some(shown) = self.model.shown(monitor)
        {
            self.focus_workspace(monitor, shown);
        }
        self.foreground = place::foreground();
    }

    /// Brings back on screen the windows a float rule took off hidden workspaces (the rule is
    /// new since `Alt+Shift+R`): where they were when they were parked. Floating windows belong
    /// to no workspace, so they are never parked.
    pub(super) fn return_floated(&mut self, windows: &[WindowId]) {
        let fallback = self.monitors.first().map_or((0, 0), |m| {
            (m.work_area.x, m.work_area.y + height_for_dpi(m.dpi))
        });
        for &id in windows {
            if self.dry_run {
                println!("would return {id} to where it was (it floats now)");
                continue;
            }
            match place::return_parked(id, fallback, false) {
                Placed::Unchanged | Placed::Moved => {
                    eprintln!("ktwm: {id} floats now; it left its hidden workspace");
                }
                Placed::Denied => eprintln!("ktwm: Windows refused to move {id}"),
                Placed::Failed(reason) => eprintln!("ktwm: could not move {id}: {reason}"),
            }
        }
    }

    /// `Alt+Shift+R`: reads the config file again. Rules that cannot be read are reported and
    /// the old ones kept; a file that is gone means no rules.
    pub(super) fn reload_config(&mut self) {
        let Some(path) = &self.config else {
            return;
        };
        match config::load(path) {
            Ok(rules) => {
                self.rules = rules.unwrap_or_default();
                eprintln!(
                    "ktwm: {} from {}",
                    config::count(&self.rules),
                    path.display()
                );
            }
            Err(e) => alert(&format!(
                "{e}; keeping the {} read before",
                config::count(&self.rules)
            )),
        }
    }

    /// The rules window is opening: remembers the rules and the focused window, and gathers what
    /// it shows. `None` without a config file path (`%APPDATA%` is not set).
    pub fn rules_window_opening(&mut self) -> Option<Opening> {
        let Some(path) = self.config.clone() else {
            alert("APPDATA is not set, so there is no config file for the rules window to edit");
            return None;
        };
        let screens = monitors();
        let focused = self.focused_monitor();
        let monitor = screens
            .iter()
            .find(|m| m.id == focused)
            .or_else(|| screens.iter().find(|m| m.primary))
            .or_else(|| screens.first())?;
        // The apps with a window on screen or minimized: whatever ktwm tiles or floats.
        let mut apps: Vec<(String, Option<String>)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for window in scan(&screens) {
            let decision = classify(&window.facts, Context::Event, &Rules::NONE);
            if matches!(decision, Decision::Ignore(r) if r != IgnoreReason::Minimized) {
                continue;
            }
            let Some(exe) = window.exe else {
                continue;
            };
            if seen.insert(exe.to_ascii_lowercase()) {
                apps.push((exe, exe_path_of(window.id)));
            }
        }
        self.rules_before = Some(self.rules.clone());
        self.rules_focus = place::foreground();
        Some(Opening {
            path,
            work_area: monitor.work_area,
            dpi: monitor.dpi,
            screens: screens.iter().map(|m| m.bounds).collect(),
            apps,
        })
    }

    /// The rules window closed: reads the rules again, moves the open windows of apps whose rule
    /// was added or changed, applies float rules as `Alt+Shift+R` does (without un-maximizing
    /// anything), and focuses the window that had focus before it opened.
    pub fn rules_window_closed(&mut self) {
        let Some(before) = self.rules_before.take() else {
            return;
        };
        self.reload_config();
        let changed = self.rules.changed_since(&before);
        if !self.paused {
            self.rescan_with(Context::Event, &changed);
        }
        match self.rules_focus.take() {
            Some(fg) if self.model.is_parked(fg) => {
                if let Some(monitor) = self.model.monitor_of(fg)
                    && let Some(shown) = self.model.shown(monitor)
                {
                    self.focus_workspace(monitor, shown);
                }
            }
            Some(fg) if !self.dry_run && self.on_screen(fg) && !place::focus(fg) => {
                eprintln!("ktwm: Windows did not allow changing focus");
            }
            _ => {}
        }
        self.foreground = place::foreground();
    }
}
