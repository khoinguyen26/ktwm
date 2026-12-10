//! Monitors coming and going: matching a new monitor list to the known monitors, detached
//! monitors waiting to come back, merging the ones that do not, and giving their windows back
//! when they are plugged in again.

use super::{Merged, Model, Monitor, MonitorId, MonitorKey, WindowId};
use crate::engine::geometry::Rect;
use crate::engine::workspace::Workspace;

impl Model {
    /// Replaces the monitor list (startup, display or taskbar changes) with `(id, key, work
    /// area)`, primary first. A monitor matching a known one by key (it may come back from sleep
    /// with a new id) or by id keeps its workspaces. A known monitor missing from the list is
    /// *detached*: it keeps its workspaces but is not laid out, and its windows stay where they
    /// are, until it comes back or [`Model::merge_detached`] hands them to the first monitor.
    /// A monitor that comes back after that gets back the windows it had then, on the same
    /// workspaces, except those the user has moved since ([`Merged`]); other new monitors start on
    /// workspace 1, empty. An empty list is ignored.
    pub fn set_monitors(&mut self, monitors: &[(MonitorId, MonitorKey, Rect)]) {
        if monitors.is_empty() {
            return;
        }
        let mut old = std::mem::take(&mut self.monitors);
        let mut new_keys = Vec::new();
        let mut list: Vec<Monitor> = monitors
            .iter()
            .map(|&(id, key, work_area)| {
                let known = old
                    .iter()
                    .position(|m| m.key == key)
                    .or_else(|| old.iter().position(|m| m.id == id));
                match known {
                    Some(i) => {
                        let known = old.swap_remove(i);
                        Monitor {
                            id,
                            key,
                            work_area,
                            detached: false,
                            returned: known.detached,
                            ..known
                        }
                    }
                    None => {
                        new_keys.push(key);
                        Monitor::new(id, key, work_area)
                    }
                }
            })
            .collect();
        list.extend(old.into_iter().map(|m| Monitor {
            detached: true,
            ..m
        }));
        self.monitors = list;
        for key in new_keys {
            self.give_back(key);
        }
    }

    /// Whether a monitor is detached, waiting to come back.
    #[must_use]
    pub fn has_detached(&self) -> bool {
        self.monitors.iter().any(|m| m.detached)
    }

    /// Every listed window with the key of the monitor that holds it, suspended ones and those of
    /// detached monitors included: for reporting windows that changed monitor (by key, so a
    /// monitor that only got a new handle is no change).
    #[must_use]
    pub fn homes(&self) -> Vec<(WindowId, MonitorKey)> {
        self.monitors
            .iter()
            .flat_map(|m| m.workspaces.iter().flatten().map(move |&w| (w, m.key)))
            .collect()
    }

    /// Whether a monitor came back and has not settled yet.
    #[must_use]
    pub fn has_returned(&self) -> bool {
        self.monitors.iter().any(|m| m.returned)
    }

    /// The monitors that came back have settled: their windows move between monitors again
    /// when the user drags them.
    pub fn settle_returned(&mut self) {
        for m in &mut self.monitors {
            m.returned = false;
        }
    }

    /// Gives up on detached monitors (unplugged for good): each of their workspaces joins the end
    /// of the same-numbered workspace of the first monitor. Returns whether there were any.
    pub fn merge_detached(&mut self) -> bool {
        let (detached, attached): (Vec<Monitor>, Vec<Monitor>) = std::mem::take(&mut self.monitors)
            .into_iter()
            .partition(|m| m.detached);
        self.monitors = attached;
        let Some(first) = self.monitors.first_mut() else {
            self.monitors = detached;
            return false;
        };
        let merged = !detached.is_empty();
        for orphan in detached {
            let windows = Workspace::all()
                .flat_map(|ws| orphan.workspaces[ws.index()].iter().map(move |&w| (w, ws)))
                .collect();
            self.merged.retain(|m| m.key != orphan.key);
            self.merged.push(Merged {
                key: orphan.key,
                shown: orphan.shown,
                windows,
            });
            for (target, windows) in first.workspaces.iter_mut().zip(orphan.workspaces) {
                target.extend(windows);
            }
        }
        merged
    }

    /// A monitor that was merged away came back with `key`: its windows that are still listed on
    /// an attached monitor, and that the user has not moved since the merge, return to their
    /// workspaces on it, in their old order, and it shows the workspace it showed then. Marks it
    /// returned, so Windows' own moves of those windows do not send them back.
    fn give_back(&mut self, key: MonitorKey) {
        let Some(i) = self.merged.iter().position(|m| m.key == key) else {
            return;
        };
        let record = self.merged.swap_remove(i);
        let Some(target) = self.monitors.iter().position(|m| m.key == key) else {
            return;
        };
        for (window, workspace) in record.windows {
            let attached = self
                .locate(window)
                .is_some_and(|l| !self.monitors[l.monitor].detached);
            if attached {
                self.take(window);
                self.monitors[target].workspaces[workspace.index()].push(window);
            }
        }
        let m = &mut self.monitors[target];
        m.shown = record.shown;
        m.returned = true;
    }

    /// The user moved `window` (another workspace or monitor, floated, closed): it no longer
    /// goes back to a monitor it was merged from.
    pub(super) fn forget_merged(&mut self, window: WindowId) {
        for record in &mut self.merged {
            record.windows.retain(|&(w, _)| w != window);
        }
        self.merged.retain(|m| !m.windows.is_empty());
    }
}
