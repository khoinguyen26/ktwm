//! Showing workspaces and sending windows to them, from the workspace keys or a click on a bar
//! (`docs/controls.md` › Workspaces, `docs/design/clickable-bar.md`).

use windows::Win32::Foundation::HWND;

use super::Runtime;
use crate::engine::{MonitorId, Workspace};
use crate::win32::place;
use crate::win32::window::exe_of;

impl Runtime {
    /// A left click on workspace `number`'s label on the bar `bar` ([`WM_APP_BAR_CLICK`]): shows
    /// it on that bar's monitor, like `Alt+Shift+N` there. Ignored while paused (the bars are
    /// hidden, but a click may have been queued) and for a bar a re-scan has destroyed since.
    ///
    /// [`WM_APP_BAR_CLICK`]: crate::win32::bar::WM_APP_BAR_CLICK
    pub fn bar_clicked(&mut self, bar: HWND, number: u8) {
        if self.paused {
            return;
        }
        let Some(monitor) = self.bars.monitor_of(bar) else {
            return;
        };
        let Some(workspace) = Workspace::from_number(number) else {
            return;
        };
        self.show_workspace(monitor, workspace);
        // ktwm's own focus change does not come back as an event (the hooks skip its process).
        self.foreground = place::foreground();
    }

    /// Shows `workspace` on `monitor` (the focused one for `Alt+Shift+N`, the clicked bar's for a
    /// click) and focuses the window that had focus there last (or its first window, or the
    /// desktop when it is empty).
    pub(super) fn show_workspace(&mut self, monitor: MonitorId, workspace: Workspace) {
        let Some(old) = self.model.shown(monitor) else {
            return;
        };
        if let Some(fg) = place::foreground()
            && self.model.workspace_of(fg) == Some((monitor, old))
        {
            self.last_focus.insert((monitor, old), fg);
        }
        if !self.model.show(monitor, workspace) {
            return;
        }
        eprintln!(
            "ktwm: monitor {} shows workspace {workspace}",
            self.monitor_number(monitor)
        );
        self.apply(true);
        self.focus_workspace(monitor, workspace);
    }

    /// `Ctrl+Alt+Shift+N`: moves the focused tiled window to workspace N on its monitor and
    /// focuses another window of the workspace it left.
    pub(super) fn send_to_workspace(&mut self, workspace: Workspace) {
        let Some(fg) = place::foreground() else {
            return;
        };
        let Some((monitor, from)) = self.model.workspace_of(fg) else {
            return;
        };
        if !self.model.is_tiled(fg) || !self.model.send(fg, workspace) {
            return;
        }
        let exe = exe_of(fg).unwrap_or_else(|| "?".into());
        eprintln!("ktwm: moved {fg} ({exe}) to workspace {workspace}");
        self.apply(true);
        self.focus_workspace(monitor, from);
    }

    /// Focuses the window last focused on `workspace` if it is still there, else its first
    /// window, else the desktop, so typing never goes to a parked window. Not in a dry run.
    pub(super) fn focus_workspace(&self, monitor: MonitorId, workspace: Workspace) {
        if self.dry_run || self.model.shown(monitor) != Some(workspace) {
            return;
        }
        let windows = self.model.tiled(monitor);
        let target = self
            .last_focus
            .get(&(monitor, workspace))
            .filter(|w| windows.contains(w))
            .or_else(|| windows.first());
        let focused = match target {
            Some(&window) => place::focus(window),
            None => place::focus_desktop(),
        };
        if !focused {
            eprintln!("ktwm: Windows did not allow changing focus");
        }
    }
}
