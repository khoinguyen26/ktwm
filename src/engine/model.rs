//! The tiling model: which windows are tiled on which monitor and workspace, in layout order, and
//! which are floating. Pure state; the Win32 layer feeds it scans and events, applies the
//! placements it returns, and parks the windows of hidden workspaces off-screen.
//!
//! A window the user minimizes or maximizes is *suspended*: it stays in its workspace's list, so
//! it keeps its place however many others leave and come back (`Win+D` minimizes them all), but
//! the layout, focus cycling and parking skip it until it is restored.
//!
//! Windows on the remote workspace ([`Workspace::REMOTE`]) are listed like tiled ones, so they are
//! parked with it and cycled by focus, but the layout places none of them: they float where the
//! user put them (`model/remote.rs`).

use std::collections::HashMap;
use std::fmt;

use super::classify::FloatReason;
use super::geometry::{Rect, Size};
use super::layout::{LayoutParams, tile};
use super::rules::{Route, RuleId};
use super::workspace::{WORKSPACES, Workspace};

mod beside;
mod dock;
mod remote;
mod route;

/// A top-level window: an `HWND`'s value. Only `src/win32/` converts between the two.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct WindowId(pub isize);

/// A display monitor: an `HMONITOR`'s value.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MonitorId(pub isize);

/// What identifies a monitor across sleep and reconnects, when its `MonitorId` may change: a
/// hash of its device name (`\\.\DISPLAY2`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MonitorKey(pub u64);

impl fmt::Display for WindowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#010x}", self.0)
    }
}

impl fmt::Display for MonitorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#010x}", self.0)
    }
}

/// Where a tiled window should go.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Placement {
    pub window: WindowId,
    pub rect: Rect,
}

/// One window found by a full scan of the top-level windows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Seen {
    pub window: WindowId,
    /// The monitor the window is on; `None` when it is on no monitor (parked past the edge, or
    /// minimized to -32000,-32000), where Windows would only name the nearest one.
    pub monitor: Option<MonitorId>,
    /// Classified [`Decision::Tile`](super::classify::Decision::Tile), or a remote-session window
    /// in its normal state.
    pub tileable: bool,
    /// A remote-session window ([`FloatReason::Remote`]): joins the remote workspace when new.
    pub remote: bool,
    /// Where the user's first matching rule sends it, if that is a workspace rule; whatever the
    /// window's decision, so the model knows which rule each listed window matches.
    pub route: Option<Route>,
    /// A float rule floats it ([`FloatReason::Rule`]): it leaves its workspace, since floating
    /// windows belong to none.
    pub floated: bool,
}

/// How focus reached a window, judged by the window that had it before.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusChange {
    /// The previous foreground window is still on screen: the user moved focus (a click,
    /// `Alt+Tab`, the taskbar).
    Moved,
    /// The previous foreground window closed, hid or was minimized (or Explorer, owner of the
    /// focused desktop, restarted): Windows picked the next window in z-order on its own.
    Fallback,
}

/// What [`Model::toggle_float`] did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FloatToggle {
    Floated,
    Tiled,
    Unchanged,
}

#[derive(Clone, Debug)]
struct Monitor {
    id: MonitorId,
    key: MonitorKey,
    work_area: Rect,
    /// Missing from the latest monitor list: kept, with its windows, in case it comes back (a
    /// monitor drops out for a moment on wake from sleep), until [`Model::merge_detached`].
    detached: bool,
    /// Came back from detached, and not settled yet ([`Model::settle_returned`]): scans and events
    /// see its windows wherever Windows moved them meanwhile, so they do not re-home them.
    returned: bool,
    /// Each workspace's windows in layout order, suspended ones included: index 0 is the master.
    workspaces: [Vec<WindowId>; WORKSPACES],
    /// The workspace on screen; the others' windows are parked.
    shown: Workspace,
}

impl Monitor {
    fn new(id: MonitorId, key: MonitorKey, work_area: Rect) -> Self {
        Self {
            id,
            key,
            work_area,
            detached: false,
            returned: false,
            workspaces: std::array::from_fn(|_| Vec::new()),
            shown: Workspace::FIRST,
        }
    }
}

/// The windows of a monitor that was merged into another ([`Model::merge_detached`]), with the
/// workspace each was on and the workspace it showed, for when it is plugged in again. A window
/// leaves the record when the user moves it.
#[derive(Clone, Debug)]
struct Merged {
    key: MonitorKey,
    shown: Workspace,
    windows: Vec<(WindowId, Workspace)>,
}

/// Where a window is listed: indexes into `monitors`, the workspace, and the window list.
#[derive(Clone, Copy, Debug)]
struct Location {
    monitor: usize,
    workspace: Workspace,
    index: usize,
}

/// Every operation that can change the layout returns whether it did, so the caller knows when to
/// re-apply [`Model::layout`].
#[derive(Clone, Debug, Default)]
pub struct Model {
    monitors: Vec<Monitor>,
    floating: HashMap<WindowId, FloatReason>,
    /// Listed windows that are minimized or maximized: out of the layout, keeping their place.
    /// With the monitor each was seen on when it left (`None` if on none: parked, or minimized to
    /// -32000,-32000). Only a window seen on another monitor when it comes back was moved there.
    suspended: HashMap<WindowId, Option<MonitorId>>,
    /// Minimum visible sizes learned from apps that refused to shrink to their tile.
    minimums: HashMap<WindowId, Size>,
    /// Monitors merged away, newest last, for giving their windows back.
    merged: Vec<Merged>,
    /// The workspace rule each known window matched, to tell an app's first window from the
    /// rest (`model/route.rs`).
    routes: HashMap<WindowId, RuleId>,
    params: LayoutParams,
}

impl Model {
    #[must_use]
    pub fn new(params: LayoutParams) -> Self {
        Self {
            params,
            ..Self::default()
        }
    }

    #[must_use]
    pub const fn params(&self) -> LayoutParams {
        self.params
    }

    /// The windows tiled on `monitor`'s shown workspace, master first.
    #[must_use]
    pub fn tiled(&self, monitor: MonitorId) -> Vec<WindowId> {
        self.attached(monitor)
            .map_or_else(Vec::new, |m| self.active(&m.workspaces[m.shown.index()]))
    }

    /// Whether `window` is tiled on any workspace, shown or parked (not suspended).
    #[must_use]
    pub fn is_tiled(&self, window: WindowId) -> bool {
        self.locate_tiled(window).is_some()
    }

    /// Whether `window` is tiled on a workspace that is not shown, so it belongs off-screen.
    #[must_use]
    pub fn is_parked(&self, window: WindowId) -> bool {
        self.locate_tiled(window).is_some_and(|l| {
            let m = &self.monitors[l.monitor];
            !m.detached && l.workspace != m.shown
        })
    }

    /// Every tiled window on a hidden workspace, monitor by monitor.
    #[must_use]
    pub fn parked(&self) -> Vec<WindowId> {
        self.monitors
            .iter()
            .filter(|m| !m.detached)
            .flat_map(|m| {
                Workspace::all()
                    .filter(|&ws| ws != m.shown)
                    .flat_map(|ws| self.active(&m.workspaces[ws.index()]))
            })
            .collect()
    }

    /// The monitor a tiled window is on, whichever workspace holds it; `None` while its monitor
    /// is detached.
    #[must_use]
    pub fn monitor_of(&self, window: WindowId) -> Option<MonitorId> {
        self.locate_tiled(window)
            .map(|l| &self.monitors[l.monitor])
            .filter(|m| !m.detached)
            .map(|m| m.id)
    }

    /// Whether `window` belongs to a detached monitor: it waits for the monitor to come back, and
    /// wherever Windows moved it meanwhile does not change where it belongs.
    #[must_use]
    pub fn is_detached(&self, window: WindowId) -> bool {
        self.locate(window)
            .is_some_and(|l| self.monitors[l.monitor].detached)
    }

    /// The monitor and workspace that hold `window`: where it is tiled, or where a suspended
    /// (minimized or maximized) window will return.
    #[must_use]
    pub fn workspace_of(&self, window: WindowId) -> Option<(MonitorId, Workspace)> {
        self.locate(window)
            .map(|l| (self.monitors[l.monitor].id, l.workspace))
    }

    /// The workspace `monitor` shows.
    #[must_use]
    pub fn shown(&self, monitor: MonitorId) -> Option<Workspace> {
        self.attached(monitor).map(|m| m.shown)
    }

    /// The workspaces of `monitor` that hold windows, in order: tiled or parked ones, or a
    /// minimized or maximized window that will return there. Floating windows belong to no
    /// workspace.
    #[must_use]
    pub fn occupied(&self, monitor: MonitorId) -> Vec<Workspace> {
        let Some(m) = self.attached(monitor) else {
            return Vec::new();
        };
        Workspace::all()
            .filter(|&ws| !m.workspaces[ws.index()].is_empty())
            .collect()
    }

    /// Shows `workspace` on `monitor`: its windows are laid out and the previous workspace's
    /// windows become parked.
    pub fn show(&mut self, monitor: MonitorId, workspace: Workspace) -> bool {
        match self
            .monitors
            .iter_mut()
            .find(|m| m.id == monitor && !m.detached)
        {
            Some(m) if m.shown != workspace => {
                m.shown = workspace;
                true
            }
            _ => false,
        }
    }

    /// `window` became the foreground window. When the user moved focus to a window of a hidden
    /// workspace, that workspace is shown and returned. When Windows fell back to it after the
    /// focused window went away, nothing changes: the caller focuses the shown workspace again.
    pub fn follow_focus(
        &mut self,
        window: WindowId,
        change: FocusChange,
    ) -> Option<(MonitorId, Workspace)> {
        if change == FocusChange::Fallback {
            return None;
        }
        let (monitor, workspace) = self.workspace_of(window)?;
        self.show(monitor, workspace)
            .then_some((monitor, workspace))
    }

    /// Moves a tiled window to the end of `workspace` on the same monitor (parking it unless that
    /// workspace is shown).
    pub fn send(&mut self, window: WindowId, workspace: Workspace) -> bool {
        let Some(l) = self.locate_tiled(window) else {
            return false;
        };
        if l.workspace == workspace {
            return false;
        }
        let m = &mut self.monitors[l.monitor];
        m.workspaces[l.workspace.index()].remove(l.index);
        m.workspaces[workspace.index()].push(window);
        self.forget_merged(window);
        true
    }

    /// Whether the model tracks `window` at all: tiled, floating, or suspended.
    #[must_use]
    pub fn knows(&self, window: WindowId) -> bool {
        self.locate(window).is_some() || self.floating.contains_key(&window)
    }

    /// Why the model keeps `window` floating, if it does ([`FloatReason::User`] or
    /// [`FloatReason::Unmovable`]).
    #[must_use]
    pub fn float_reason(&self, window: WindowId) -> Option<FloatReason> {
        self.floating.get(&window).copied()
    }

    /// Tiles `window`, seen on `monitor` (`None`: on no monitor), unless it is already tiled or
    /// floating. A suspended window comes back to its own place and workspace, unless it changed
    /// monitor while suspended: it left seen on one monitor and comes back seen on another known
    /// one (the user moved it while it was maximized); then it joins the end of that monitor's
    /// shown workspace. Wherever Windows put a window that left from off-screen (parked, or
    /// minimized; Windows restores those onto the primary monitor) says nothing. Any other window
    /// joins the end of its monitor's shown workspace; one seen on no monitor, or on an unknown
    /// one, is not tiled.
    pub fn add(&mut self, window: WindowId, monitor: Option<MonitorId>) -> bool {
        if self.is_tiled(window) || self.floating.contains_key(&window) {
            return false;
        }
        if let Some(left_on) = self.suspended.remove(&window) {
            match monitor {
                Some(m)
                    if left_on.is_some_and(|left| left != m)
                        && !self.is_detached(window)
                        && !self.on_returned(window)
                        && self.has_monitor(m)
                        && self.workspace_of(window).is_some_and(|(home, _)| home != m) =>
                {
                    let remote = self.take(window).is_some_and(|l| l.workspace.is_remote());
                    self.push_home(window, m, remote);
                    self.minimums.remove(&window);
                    self.forget_merged(window);
                }
                _ => {}
            }
            return true;
        }
        monitor.is_some_and(|m| self.push_shown(window, m))
    }

    /// Forgets `window` entirely: it was destroyed.
    pub fn remove(&mut self, window: WindowId) -> bool {
        self.floating.remove(&window);
        self.routes.remove(&window);
        self.suspended.remove(&window);
        self.minimums.remove(&window);
        self.forget_merged(window);
        self.take(window).is_some()
    }

    /// Takes `window`, seen on `monitor` (`None`: on none), out of the layout but keeps its place,
    /// for a window the user minimized or maximized, or that hid or was cloaked. [`Model::add`]
    /// puts it back there.
    pub fn suspend(&mut self, window: WindowId, monitor: Option<MonitorId>) -> bool {
        let left_on = if self.is_parked(window) {
            None
        } else {
            monitor
        };
        self.is_tiled(window) && self.suspended.insert(window, left_on).is_none()
    }

    /// Moves a tiled window to the end of another monitor's shown workspace (it was dragged
    /// there); a window of the remote workspace goes to the other monitor's remote workspace,
    /// which that monitor then shows. Refused while its monitor is detached or has just come
    /// back: then Windows moved it, not the user. Its learned minimum size is dropped: the other
    /// monitor may scale it differently.
    pub fn move_to(&mut self, window: WindowId, monitor: MonitorId) -> bool {
        if !self.is_tiled(window)
            || self.is_detached(window)
            || self.on_returned(window)
            || self.monitor_of(window) == Some(monitor)
            || !self.has_monitor(monitor)
        {
            return false;
        }
        let remote = self.take(window).is_some_and(|l| l.workspace.is_remote());
        self.push_home(window, monitor, remote);
        self.minimums.remove(&window);
        self.forget_merged(window);
        true
    }

    /// Records that `window` will not shrink below `size` (zero components add nothing). Only
    /// ever grows a known minimum. Returns whether it changed, and so the layout.
    pub fn learn_minimum(&mut self, window: WindowId, size: Size) -> bool {
        let known = self.minimums.entry(window).or_default();
        let grown = Size::new(known.w.max(size.w), known.h.max(size.h));
        let changed = grown != *known;
        *known = grown;
        changed
    }

    /// Forgets every learned minimum (on a full rescan); they are learned again as needed.
    pub fn forget_minimums(&mut self) {
        self.minimums.clear();
    }

    /// The minimum visible size learned for `window`, zero if none.
    #[must_use]
    pub fn minimum(&self, window: WindowId) -> Size {
        self.minimums.get(&window).copied().unwrap_or_default()
    }

    /// Brings the model in line with a full scan that lists **every** top-level window (startup,
    /// `Alt+Shift+R`, resume). Windows missing from the scan are forgotten; tiled windows that are
    /// no longer tileable are suspended; tileable windows are added in scan order, or moved when
    /// seen on another monitor (dragged there), except windows of a monitor that just came back
    /// ([`Model::move_to`]). Parked windows keep their workspace wherever the scan saw them.
    /// New windows follow the user's workspace rules ([`Model::add_routed`]); windows a float rule
    /// now floats leave their workspace. Existing order is kept.
    pub fn sync(&mut self, seen: &[Seen]) -> bool {
        let alive: HashMap<WindowId, Seen> = seen.iter().map(|s| (s.window, *s)).collect();
        let gone: Vec<WindowId> = self
            .monitors
            .iter()
            .flat_map(|m| m.workspaces.iter().flatten().copied())
            .filter(|w| !alive.contains_key(w))
            .collect();
        let mut changed = false;
        for window in gone {
            changed |= self.remove(window);
        }
        self.floating.retain(|w, _| alive.contains_key(w));
        self.minimums.retain(|w, _| alive.contains_key(w));
        self.routes.retain(|w, _| alive.contains_key(w));
        // Rule numbers change when the config file does: tag every known window before routing
        // new ones, so an app's window that ktwm already lists still counts as its first.
        for s in seen {
            if self.knows(s.window) {
                self.tag(s.window, s.route);
            }
        }

        for s in seen {
            changed |= if s.floated {
                self.remove(s.window)
            } else if !s.tileable {
                self.suspend(s.window, s.monitor)
            } else if self.is_parked(s.window) || self.is_detached(s.window) {
                false
            } else if self.is_tiled(s.window) {
                s.monitor.is_some_and(|m| self.move_to(s.window, m))
            } else if s.remote {
                self.add_remote(s.window, s.monitor)
            } else {
                self.add_routed(s.window, s.monitor, s.route)
            };
        }
        changed
    }

    /// `Alt+Shift+Space`: floats a tiled window, or tiles a window the user floated on
    /// `monitor`. Windows floated for any other reason, suspended ones, and those of the remote
    /// workspace (they float already) are left alone.
    pub fn toggle_float(&mut self, window: WindowId, monitor: MonitorId) -> FloatToggle {
        if self.on_remote(window) {
            return FloatToggle::Unchanged;
        }
        if self.is_tiled(window) {
            self.take(window);
            self.forget_merged(window);
            self.floating.insert(window, FloatReason::User);
            return FloatToggle::Floated;
        }
        if self.floating.get(&window) != Some(&FloatReason::User) {
            return FloatToggle::Unchanged;
        }
        self.floating.remove(&window);
        if self.add(window, Some(monitor)) {
            FloatToggle::Tiled
        } else {
            self.floating.insert(window, FloatReason::User);
            FloatToggle::Unchanged
        }
    }

    /// Moving `window` failed (usually an elevated window): float it until it is destroyed, so
    /// it is not retried.
    pub fn mark_unmovable(&mut self, window: WindowId) -> bool {
        self.suspended.remove(&window);
        self.forget_merged(window);
        self.floating.insert(window, FloatReason::Unmovable);
        self.take(window).is_some()
    }

    /// The window after `focused` on its workspace, in layout order, wrapping. `None` when `focused` is not tiled or is alone.
    #[must_use]
    pub fn focus_next(&self, focused: WindowId) -> Option<WindowId> {
        self.neighbor(focused, true)
    }

    /// The window before `focused` on its workspace, wrapping. `None` when `focused` is not
    /// tiled or is alone.
    #[must_use]
    pub fn focus_prev(&self, focused: WindowId) -> Option<WindowId> {
        self.neighbor(focused, false)
    }

    /// `Alt+Shift+Enter`: swaps `focused` with the first window in layout order (the master);
    /// that window swaps with the second. Suspended windows keep their places.
    /// Nothing on the remote workspace, which has no layout.
    pub fn swap_with_master(&mut self, focused: WindowId) -> bool {
        let Some(l) = self
            .locate_tiled(focused)
            .filter(|l| !l.workspace.is_remote())
        else {
            return false;
        };
        let windows = &self.monitors[l.monitor].workspaces[l.workspace.index()];
        let active: Vec<usize> = (0..windows.len())
            .filter(|&i| !self.suspended.contains_key(&windows[i]))
            .collect();
        let [first, second, ..] = active[..] else {
            return false;
        };
        let other = if l.index == first { second } else { l.index };
        self.monitors[l.monitor].workspaces[l.workspace.index()].swap(first, other);
        true
    }

    pub fn grow_master(&mut self) -> bool {
        self.set_ratio(self.params.ratio.grow())
    }

    pub fn shrink_master(&mut self) -> bool {
        self.set_ratio(self.params.ratio.shrink())
    }

    /// `Alt+Shift+T`: switches every monitor to the next layout mode and returns it.
    pub fn next_layout(&mut self) -> super::layout::LayoutMode {
        self.params.mode = self.params.mode.next();
        self.params.mode
    }

    /// Where every window of the shown workspaces goes, monitor by monitor, in layout order,
    /// honouring learned minimum sizes where they fit. Parked and suspended windows are not
    /// included, nor the windows of a shown remote workspace: they float where they are.
    #[must_use]
    pub fn layout(&self) -> Vec<Placement> {
        self.monitors
            .iter()
            .filter(|m| !m.detached && !m.shown.is_remote())
            .flat_map(|m| {
                let windows = self.active(&m.workspaces[m.shown.index()]);
                let minimums: Vec<Size> = windows.iter().map(|&w| self.minimum(w)).collect();
                tile(m.work_area, self.params, &minimums)
                    .into_iter()
                    .zip(windows)
                    .map(|(rect, window)| Placement { window, rect })
            })
            .collect()
    }

    fn set_ratio(&mut self, ratio: super::layout::MasterRatio) -> bool {
        let changed = ratio != self.params.ratio;
        self.params.ratio = ratio;
        changed
    }

    /// The windows of a workspace list that are not suspended, in order.
    fn active(&self, windows: &[WindowId]) -> Vec<WindowId> {
        windows
            .iter()
            .copied()
            .filter(|w| !self.suspended.contains_key(w))
            .collect()
    }

    /// Where a window is listed, on any workspace, suspended or not.
    fn locate(&self, window: WindowId) -> Option<Location> {
        self.monitors.iter().enumerate().find_map(|(m, monitor)| {
            Workspace::all().find_map(|workspace| {
                monitor.workspaces[workspace.index()]
                    .iter()
                    .position(|&w| w == window)
                    .map(|index| Location {
                        monitor: m,
                        workspace,
                        index,
                    })
            })
        })
    }

    /// Where a tiled (listed, not suspended) window is.
    fn locate_tiled(&self, window: WindowId) -> Option<Location> {
        self.locate(window)
            .filter(|_| !self.suspended.contains_key(&window))
    }

    /// Appends `window` to `monitor`'s shown workspace; `false` for an unknown monitor.
    fn push_shown(&mut self, window: WindowId, monitor: MonitorId) -> bool {
        let Some(m) = self
            .monitors
            .iter_mut()
            .find(|m| m.id == monitor && !m.detached)
        else {
            return false;
        };
        m.workspaces[m.shown.index()].push(window);
        true
    }

    fn has_monitor(&self, monitor: MonitorId) -> bool {
        self.attached(monitor).is_some()
    }

    /// Whether `window` belongs to a monitor that just came back.
    fn on_returned(&self, window: WindowId) -> bool {
        self.locate(window)
            .is_some_and(|l| self.monitors[l.monitor].returned)
    }

    /// The monitor with this id, unless it is detached.
    fn attached(&self, monitor: MonitorId) -> Option<&Monitor> {
        self.monitors
            .iter()
            .find(|m| m.id == monitor && !m.detached)
    }

    /// Removes a listed window from its workspace; returns where it was.
    fn take(&mut self, window: WindowId) -> Option<Location> {
        let l = self.locate(window)?;
        self.monitors[l.monitor].workspaces[l.workspace.index()].remove(l.index);
        Some(l)
    }

    fn neighbor(&self, focused: WindowId, forward: bool) -> Option<WindowId> {
        let l = self.locate_tiled(focused)?;
        let windows = self.active(&self.monitors[l.monitor].workspaces[l.workspace.index()]);
        let i = windows.iter().position(|&w| w == focused)?;
        let n = windows.len();
        if n < 2 {
            return None;
        }
        let j = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Some(windows[j])
    }
}

#[cfg(test)]
mod tests;
