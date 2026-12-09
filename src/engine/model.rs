//! The tiling model: which windows are tiled on which monitor and workspace, in layout order, and
//! which are floating. Pure state; the Win32 layer feeds it scans and events, applies the
//! placements it returns, and parks the windows of hidden workspaces off-screen.

use std::collections::HashMap;
use std::fmt;

use super::classify::FloatReason;
use super::geometry::{Rect, Size};
use super::layout::{LayoutParams, tile};
use super::workspace::{WORKSPACES, Workspace};

/// A top-level window: an `HWND`'s value. Only `src/win32/` converts between the two.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct WindowId(pub isize);

/// A display monitor: an `HMONITOR`'s value.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MonitorId(pub isize);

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
    pub monitor: MonitorId,
    /// Classified [`Decision::Tile`](super::classify::Decision::Tile).
    pub tileable: bool,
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
    work_area: Rect,
    /// Each workspace's windows in layout order: index 0 is the master.
    workspaces: [Vec<WindowId>; WORKSPACES],
    /// The workspace on screen; the others' windows are parked.
    shown: Workspace,
}

impl Monitor {
    fn new(id: MonitorId, work_area: Rect) -> Self {
        Self {
            id,
            work_area,
            workspaces: std::array::from_fn(|_| Vec::new()),
            shown: Workspace::FIRST,
        }
    }

    fn shown_windows(&self) -> &[WindowId] {
        &self.workspaces[self.shown.index()]
    }
}

/// Where a window sat in the layout before it was suspended.
#[derive(Clone, Copy, Debug)]
struct Slot {
    monitor: MonitorId,
    workspace: Workspace,
    index: usize,
}

/// Where a tiled window is: indexes into `monitors`, the workspace, and the window list.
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
    suspended: HashMap<WindowId, Slot>,
    /// Minimum visible sizes learned from apps that refused to shrink to their tile.
    minimums: HashMap<WindowId, Size>,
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

    /// Replaces the monitor list (startup, display or taskbar changes) with `(id, work area)`
    /// pairs. Monitors that remain keep their workspaces; each workspace of a monitor that went
    /// away joins the end of the same-numbered workspace of the first monitor, so pass the
    /// primary monitor first. New monitors start on workspace 1, empty. An empty list is ignored.
    pub fn set_monitors(&mut self, monitors: &[(MonitorId, Rect)]) {
        if monitors.is_empty() {
            return;
        }
        let mut old = std::mem::take(&mut self.monitors);
        self.monitors = monitors
            .iter()
            .map(
                |&(id, work_area)| match old.iter().position(|m| m.id == id) {
                    Some(i) => Monitor {
                        work_area,
                        ..old.swap_remove(i)
                    },
                    None => Monitor::new(id, work_area),
                },
            )
            .collect();
        if let Some(first) = self.monitors.first_mut() {
            for orphan in old {
                for (target, windows) in first.workspaces.iter_mut().zip(orphan.workspaces) {
                    target.extend(windows);
                }
            }
        }
    }

    /// The windows tiled on `monitor`'s shown workspace, master first.
    #[must_use]
    pub fn tiled(&self, monitor: MonitorId) -> &[WindowId] {
        self.monitors
            .iter()
            .find(|m| m.id == monitor)
            .map_or(&[], Monitor::shown_windows)
    }

    /// Whether `window` is tiled on any workspace, shown or parked.
    #[must_use]
    pub fn is_tiled(&self, window: WindowId) -> bool {
        self.locate(window).is_some()
    }

    /// Whether `window` is tiled on a workspace that is not shown, so it belongs off-screen.
    #[must_use]
    pub fn is_parked(&self, window: WindowId) -> bool {
        self.locate(window)
            .is_some_and(|l| l.workspace != self.monitors[l.monitor].shown)
    }

    /// Every window on a hidden workspace, monitor by monitor.
    #[must_use]
    pub fn parked(&self) -> Vec<WindowId> {
        self.monitors
            .iter()
            .flat_map(|m| {
                Workspace::all()
                    .filter(|&ws| ws != m.shown)
                    .flat_map(|ws| m.workspaces[ws.index()].iter().copied())
            })
            .collect()
    }

    /// The monitor a tiled window is on, whichever workspace holds it.
    #[must_use]
    pub fn monitor_of(&self, window: WindowId) -> Option<MonitorId> {
        self.locate(window).map(|l| self.monitors[l.monitor].id)
    }

    /// The monitor and workspace that hold `window`: where it is tiled, or where a suspended
    /// (minimized or maximized) window will return.
    #[must_use]
    pub fn workspace_of(&self, window: WindowId) -> Option<(MonitorId, Workspace)> {
        match self.locate(window) {
            Some(l) => Some((self.monitors[l.monitor].id, l.workspace)),
            None => self
                .suspended
                .get(&window)
                .map(|slot| (slot.monitor, slot.workspace)),
        }
    }

    /// The workspace `monitor` shows.
    #[must_use]
    pub fn shown(&self, monitor: MonitorId) -> Option<Workspace> {
        self.monitors
            .iter()
            .find(|m| m.id == monitor)
            .map(|m| m.shown)
    }

    /// The workspaces of `monitor` that hold windows, in order: tiled or parked ones, or a
    /// minimized or maximized window that will return there. Floating windows belong to no
    /// workspace.
    #[must_use]
    pub fn occupied(&self, monitor: MonitorId) -> Vec<Workspace> {
        let Some(m) = self.monitors.iter().find(|m| m.id == monitor) else {
            return Vec::new();
        };
        Workspace::all()
            .filter(|&ws| {
                !m.workspaces[ws.index()].is_empty()
                    || self
                        .suspended
                        .values()
                        .any(|slot| slot.monitor == monitor && slot.workspace == ws)
            })
            .collect()
    }

    /// Shows `workspace` on `monitor`: its windows are laid out and the previous workspace's
    /// windows become parked.
    pub fn show(&mut self, monitor: MonitorId, workspace: Workspace) -> bool {
        match self.monitors.iter_mut().find(|m| m.id == monitor) {
            Some(m) if m.shown != workspace => {
                m.shown = workspace;
                true
            }
            _ => false,
        }
    }

    /// Moves a tiled window to the end of `workspace` on the same monitor (parking it unless that
    /// workspace is shown).
    pub fn send(&mut self, window: WindowId, workspace: Workspace) -> bool {
        let Some(l) = self.locate(window) else {
            return false;
        };
        if l.workspace == workspace {
            return false;
        }
        let m = &mut self.monitors[l.monitor];
        m.workspaces[l.workspace.index()].remove(l.index);
        m.workspaces[workspace.index()].push(window);
        true
    }

    /// Whether the model tracks `window` at all: tiled, floating, or suspended.
    #[must_use]
    pub fn knows(&self, window: WindowId) -> bool {
        self.is_tiled(window)
            || self.floating.contains_key(&window)
            || self.suspended.contains_key(&window)
    }

    /// Why the model keeps `window` floating, if it does ([`FloatReason::User`] or
    /// [`FloatReason::Unmovable`]).
    #[must_use]
    pub fn float_reason(&self, window: WindowId) -> Option<FloatReason> {
        self.floating.get(&window).copied()
    }

    /// Tiles `window` on `monitor` unless it is already tiled, floating, or the monitor is
    /// unknown. A window suspended on the same monitor returns to its old place and workspace;
    /// any other joins the end of the shown workspace.
    pub fn add(&mut self, window: WindowId, monitor: MonitorId) -> bool {
        if self.is_tiled(window) || self.floating.contains_key(&window) {
            return false;
        }
        let Some(m) = self.monitors.iter_mut().find(|m| m.id == monitor) else {
            return false;
        };
        let (workspace, index) = match self.suspended.remove(&window) {
            Some(slot) if slot.monitor == monitor => (slot.workspace, slot.index),
            _ => (m.shown, usize::MAX),
        };
        let windows = &mut m.workspaces[workspace.index()];
        windows.insert(index.min(windows.len()), window);
        true
    }

    /// Forgets `window` entirely: it was destroyed.
    pub fn remove(&mut self, window: WindowId) -> bool {
        self.floating.remove(&window);
        self.suspended.remove(&window);
        self.minimums.remove(&window);
        self.take(window).is_some()
    }

    /// Takes `window` out of the layout but remembers its place, for a window the user minimized
    /// or maximized. [`Model::add`] puts it back there.
    pub fn suspend(&mut self, window: WindowId) -> bool {
        match self.take(window) {
            Some(slot) => {
                self.suspended.insert(window, slot);
                true
            }
            None => false,
        }
    }

    /// Moves a tiled window to the end of another monitor's shown workspace (it was dragged
    /// there). Its learned minimum size is dropped: the other monitor may scale it differently.
    pub fn move_to(&mut self, window: WindowId, monitor: MonitorId) -> bool {
        if self.monitor_of(window) == Some(monitor)
            || !self.monitors.iter().any(|m| m.id == monitor)
            || self.take(window).is_none()
        {
            return false;
        }
        self.minimums.remove(&window);
        self.add(window, monitor)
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
    /// they changed monitor. Parked windows keep their workspace wherever the scan saw them.
    /// Existing order is kept.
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
        self.suspended.retain(|w, _| alive.contains_key(w));
        self.minimums.retain(|w, _| alive.contains_key(w));

        for s in seen {
            changed |= if !s.tileable {
                self.suspend(s.window)
            } else if self.is_parked(s.window) {
                false
            } else if self.is_tiled(s.window) {
                self.move_to(s.window, s.monitor)
            } else {
                self.add(s.window, s.monitor)
            };
        }
        changed
    }

    /// `Alt+Shift+Space`: floats a tiled window, or tiles a window the user floated on
    /// `monitor`. Windows floated for any other reason are left alone.
    pub fn toggle_float(&mut self, window: WindowId, monitor: MonitorId) -> FloatToggle {
        if self.take(window).is_some() {
            self.floating.insert(window, FloatReason::User);
            return FloatToggle::Floated;
        }
        if self.floating.get(&window) != Some(&FloatReason::User) {
            return FloatToggle::Unchanged;
        }
        self.floating.remove(&window);
        if self.add(window, monitor) {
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
        self.floating.insert(window, FloatReason::Unmovable);
        self.take(window).is_some()
    }

    /// The window after `focused` on its workspace (reading order in the two-row layout),
    /// wrapping. `None` when `focused` is not tiled or is alone.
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

    /// `Alt+Shift+Enter`: swaps `focused` with the first window in layout order (the master, or
    /// the top-left tile); that window swaps with the second.
    pub fn swap_with_master(&mut self, focused: WindowId) -> bool {
        let Some(l) = self.locate(focused) else {
            return false;
        };
        let windows = &mut self.monitors[l.monitor].workspaces[l.workspace.index()];
        if windows.len() < 2 {
            return false;
        }
        windows.swap(0, if l.index == 0 { 1 } else { l.index });
        true
    }

    pub fn grow_master(&mut self) -> bool {
        self.set_ratio(self.params.ratio.grow())
    }

    pub fn shrink_master(&mut self) -> bool {
        self.set_ratio(self.params.ratio.shrink())
    }

    /// Where every window of the shown workspaces goes, monitor by monitor, in layout order,
    /// honouring learned minimum sizes where they fit. Parked windows are not included.
    #[must_use]
    pub fn layout(&self) -> Vec<Placement> {
        self.monitors
            .iter()
            .flat_map(|m| {
                let windows = m.shown_windows();
                let minimums: Vec<Size> = windows.iter().map(|&w| self.minimum(w)).collect();
                tile(m.work_area, self.params, &minimums)
                    .into_iter()
                    .zip(windows)
                    .map(|(rect, &window)| Placement { window, rect })
            })
            .collect()
    }

    fn set_ratio(&mut self, ratio: super::layout::MasterRatio) -> bool {
        let changed = ratio != self.params.ratio;
        self.params.ratio = ratio;
        changed
    }

    /// Where a tiled window is, on any workspace.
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

    /// Removes a tiled window from its workspace and returns where it was.
    fn take(&mut self, window: WindowId) -> Option<Slot> {
        let l = self.locate(window)?;
        let monitor = &mut self.monitors[l.monitor];
        monitor.workspaces[l.workspace.index()].remove(l.index);
        Some(Slot {
            monitor: monitor.id,
            workspace: l.workspace,
            index: l.index,
        })
    }

    fn neighbor(&self, focused: WindowId, forward: bool) -> Option<WindowId> {
        let l = self.locate(focused)?;
        let i = l.index;
        let windows = &self.monitors[l.monitor].workspaces[l.workspace.index()];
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
