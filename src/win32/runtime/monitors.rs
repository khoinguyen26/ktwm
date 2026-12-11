//! Moving focus and windows to the monitor beside (`docs/design/monitors.md`).

use super::Runtime;
use crate::engine::Direction;
use crate::win32::monitors::move_pointer_to;
use crate::win32::place;
use crate::win32::window::exe_of;

impl Runtime {
    /// `Alt+Shift+,` / `.`: focuses the monitor beside the focused one: the window last focused
    /// on its shown workspace, else its first window, else a maximized one there, else the
    /// desktop, with the mouse pointer moved to that monitor so the workspace keys act on it.
    /// The window left behind is remembered, so coming back focuses it again.
    pub(super) fn focus_monitor(&mut self, direction: Direction) {
        let from = self.focused_monitor();
        let Some(target) = self.model.beside(from, direction) else {
            return;
        };
        let Some(shown) = self.model.shown(target) else {
            return;
        };
        if let Some(fg) = place::foreground()
            && let Some(left) = self.model.shown(from)
            && self.model.workspace_of(fg) == Some((from, left))
        {
            self.last_focus.insert((from, left), fg);
        }
        eprintln!(
            "ktwm: focus moves to monitor {}",
            self.monitor_number(target)
        );
        if self.dry_run {
            return;
        }
        if !self.model.tiled(target).is_empty() {
            self.focus_workspace(target, shown);
            return;
        }
        // Suspended windows of the shown workspace that are on screen: maximized ones.
        let maximized = self
            .model
            .shown_windows(target)
            .into_iter()
            .find(|&w| self.on_screen(w));
        let focused = if let Some(window) = maximized {
            place::focus(window)
        } else {
            if let Some(m) = self.monitors.iter().find(|m| m.id == target)
                && !move_pointer_to(m.bounds)
            {
                eprintln!("ktwm: Windows did not allow moving the mouse pointer");
            }
            place::focus_desktop()
        };
        if !focused {
            eprintln!("ktwm: Windows did not allow changing focus");
        }
    }

    /// `Ctrl+Alt+Shift+,` / `.`: moves the focused tiled window to the end of the shown
    /// workspace of the monitor beside its own. It keeps focus.
    pub(super) fn send_to_monitor(&mut self, direction: Direction) {
        let Some(fg) = place::foreground() else {
            return;
        };
        let Some(target) = self.model.send_beside(fg, direction) else {
            return;
        };
        let exe = exe_of(fg).unwrap_or_else(|| "?".into());
        eprintln!(
            "ktwm: moved {fg} ({exe}) to monitor {}",
            self.monitor_number(target)
        );
        self.apply(true);
    }
}
