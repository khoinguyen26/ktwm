//! The running window manager: the engine model plus the Win32 calls that observe and move
//! windows. Lives on the main thread; reached only from the hidden window's procedure.

use std::collections::{HashMap, HashSet};

use windows::Win32::Foundation::HWND;

use super::bar::Bars;
use super::hooks::Pending;
use super::monitors::{Monitor, monitor_at_cursor, monitors};
use super::place::{self, Placed};
use super::window::{exe_of, frame_of, inspect_window, is_alive, monitor_of_window, scan};
use super::{set_timer, timer};
use crate::engine::bar::{height_for_dpi, labels, split};
use crate::engine::{
    Command, Context, Decision, FloatToggle, LayoutParams, Model, MonitorId, Rect, Seen, Size,
    WindowId, Workspace, classify, parking_spot,
};
use crate::list::format_rect;

/// Settle passes after one layout change: enough for windows finishing an un-maximize
/// animation, bounded so an app that keeps moving itself cannot loop ktwm.
const SETTLE_PASSES: u8 = 4;

/// What the message loop should do after a command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Flow {
    Continue,
    Quit,
}

pub struct Runtime {
    /// The hidden window: owns the settle timer.
    window: HWND,
    model: Model,
    monitors: Vec<Monitor>,
    /// The workspace bar on each monitor.
    bars: Bars,
    paused: bool,
    /// `--dry-run`: print placements instead of applying them.
    dry_run: bool,
    /// `--dry-run`: the rect last printed per window, so only changes are printed.
    printed: HashMap<WindowId, Rect>,
    /// `--dry-run`: windows already reported as parked.
    printed_parked: HashSet<WindowId>,
    /// The window that had focus when each workspace was last left, to focus it again on return.
    last_focus: HashMap<(MonitorId, Workspace), WindowId>,
    /// Settle passes still allowed after the latest layout change.
    settles_left: u8,
    /// Windows the last settle pass found in place but bigger than their tile. A window counts
    /// as refusing to shrink only if the next pass, after ktwm re-applied its size, finds it
    /// bigger again: apps coming back from parking or un-maximizing can be briefly oversized.
    oversized: HashSet<WindowId>,
}

impl Runtime {
    pub fn new(window: HWND, dry_run: bool) -> Self {
        Self {
            window,
            model: Model::new(LayoutParams::default()),
            monitors: Vec::new(),
            bars: Bars::new(window),
            paused: false,
            dry_run,
            printed: HashMap::new(),
            printed_parked: HashSet::new(),
            last_focus: HashMap::new(),
            settles_left: 0,
            oversized: HashSet::new(),
        }
    }

    /// Number of tiled windows and monitors, for the startup message.
    pub fn summary(&self) -> (usize, usize) {
        let tiled = self
            .monitors
            .iter()
            .map(|m| self.model.tiled(m.id).len())
            .sum();
        (tiled, self.monitors.len())
    }

    /// Re-reads monitors and every top-level window, adopts what is tileable (un-maximizing
    /// maximized windows), and applies the layout. Startup, `Alt+Shift+R`, display changes.
    pub fn rescan(&mut self) {
        if self.paused {
            return;
        }
        self.monitors = monitors();
        // Each work area is a strip on top (a gap, then the bar) and the tiles below it.
        let gap = self.model.params().gap.max(0);
        let mut areas = Vec::with_capacity(self.monitors.len());
        let mut strips = Vec::with_capacity(self.monitors.len());
        for m in &self.monitors {
            let (strip, tiles) = split(m.work_area, gap + height_for_dpi(m.dpi));
            areas.push((m.id, tiles));
            strips.push((m.id, strip, m.dpi));
        }
        self.model.set_monitors(&areas);
        self.bars.sync(&strips);
        // Learned again on the settle pass if they still hold (apps, zoom or DPI may change).
        self.model.forget_minimums();
        let seen: Vec<Seen> = scan(&self.monitors)
            .into_iter()
            .map(|s| Seen {
                window: s.id,
                monitor: s.monitor,
                tileable: classify(&s.facts, Context::Scan) == Decision::Tile,
            })
            .collect();
        self.model.sync(&seen);
        place::forget_closed();
        self.printed
            .retain(|w, _| seen.iter().any(|s| s.window == *w));
        self.apply(true);
    }

    /// Handles the window events collected since the last debounce.
    pub fn process(&mut self, pending: Pending) {
        if self.paused {
            return;
        }
        let mut changed = false;
        for (id, significant) in pending.windows {
            if significant || self.model.knows(id) {
                changed |= self.update(id);
            }
        }
        if pending.foreground {
            changed |= self.follow_focus();
        }
        if changed || pending.user_moved {
            self.apply(true);
        }
    }

    /// Re-classifies one window after an event and updates the model.
    fn update(&mut self, id: WindowId) -> bool {
        if !is_alive(id) {
            place::forget(id);
            self.printed.remove(&id);
            return self.model.remove(id);
        }
        let Some(window) = inspect_window(id, &self.monitors) else {
            return false;
        };
        if self.model.is_parked(id) {
            // ktwm's own parking moves it around; only a minimize or hide matters.
            return match classify(&window.facts, Context::Event) {
                Decision::Tile => false,
                _ => self.model.suspend(id),
            };
        }
        match classify(&window.facts, Context::Event) {
            Decision::Tile if self.model.is_tiled(id) => self.model.move_to(id, window.monitor),
            Decision::Tile => self.model.add(id, window.monitor),
            // Minimized, maximized, hidden, cloaked...: keep its place for when it comes back.
            _ => self.model.suspend(id),
        }
    }

    /// A parked window became the foreground window (`Alt+Tab`, a taskbar click, a window
    /// restored from the taskbar): show its workspace. Reads the foreground window now rather
    /// than trusting the event, which may predate a workspace switch.
    fn follow_focus(&mut self) -> bool {
        let Some(fg) = place::foreground() else {
            return false;
        };
        let Some((monitor, workspace)) = self.model.workspace_of(fg) else {
            return false;
        };
        if !self.model.show(monitor, workspace) {
            return false;
        }
        eprintln!(
            "ktwm: monitor {} shows workspace {workspace} (focus moved there)",
            self.monitor_number(monitor)
        );
        true
    }

    /// The settle pass, once moved windows have had time to react: learn the minimum size of
    /// apps that refused to shrink, and apply once more. Windows still on their way (an
    /// un-maximize animation, a slow app) are moved again and settled again, at most
    /// [`SETTLE_PASSES`] times per layout change, so this always ends.
    pub fn settle(&mut self) {
        if self.paused {
            return;
        }
        if !self.dry_run {
            // A new minimum changes the layout, so the windows move and another pass follows.
            let _learned = self.learn_minimums();
        }
        self.settles_left = self.settles_left.saturating_sub(1);
        self.apply_layout(self.settles_left > 0);
    }

    /// A window that landed at its tile's position but is bigger than the tile, on two settle
    /// passes in a row, refused to shrink: remember the size it kept. Returns whether anything
    /// new was learned.
    fn learn_minimums(&mut self) -> bool {
        const SLACK: i32 = 1;
        let mut learned = false;
        let suspects = std::mem::take(&mut self.oversized);
        for p in self.model.layout() {
            let actual = frame_of(p.window);
            let in_place =
                (actual.x - p.rect.x).abs() <= SLACK && (actual.y - p.rect.y).abs() <= SLACK;
            if !in_place {
                continue; // Not moved yet, or moved by the user: nothing to learn.
            }
            let kept = |actual: i32, wanted: i32| if actual > wanted + SLACK { actual } else { 0 };
            let minimum = Size::new(kept(actual.w, p.rect.w), kept(actual.h, p.rect.h));
            if minimum == Size::default() {
                continue;
            }
            if !suspects.contains(&p.window) {
                // First sighting: the next pass re-applies the size and looks again.
                self.oversized.insert(p.window);
                continue;
            }
            if self.model.learn_minimum(p.window, minimum) {
                let exe = exe_of(p.window).unwrap_or_else(|| "?".into());
                let size = self.model.minimum(p.window);
                eprintln!(
                    "ktwm: {} ({exe}) will not shrink below {}x{}; making room",
                    p.window, size.w, size.h
                );
                learned = true;
            }
        }
        learned
    }

    /// Applies the layout after a change. With `settle`, settle passes follow while anything
    /// still moves.
    fn apply(&mut self, settle: bool) {
        if settle {
            self.settles_left = SETTLE_PASSES;
            self.oversized.clear();
        }
        self.apply_layout(settle);
    }

    /// Applies the layout; with `settle`, arms a settle pass if anything moved.
    fn apply_layout(&mut self, settle: bool) {
        let mut moved = false;
        let mut refused = false;
        for p in self.model.layout() {
            if self.dry_run {
                self.printed_parked.remove(&p.window);
                if self.printed.insert(p.window, p.rect) != Some(p.rect) {
                    let exe = exe_of(p.window).unwrap_or_else(|| "?".into());
                    println!(
                        "would place {} ({exe}) at {}",
                        p.window,
                        format_rect(p.rect)
                    );
                }
                continue;
            }
            self.printed.insert(p.window, p.rect);
            match place::place(p.window, p.rect) {
                Placed::Unchanged => {}
                Placed::Moved => moved = true,
                Placed::Denied => {
                    eprintln!(
                        "ktwm: Windows refused to move {} (running as administrator?); floating it",
                        p.window
                    );
                    self.model.mark_unmovable(p.window);
                    refused = true;
                }
                Placed::Failed(reason) => eprintln!("ktwm: could not move {}: {reason}", p.window),
            }
        }
        if refused {
            // The refused windows left the layout; the rest take their space.
            self.apply_layout(settle);
            return;
        }
        self.park_hidden();
        self.update_bars();
        if moved && settle {
            set_timer(self.window, timer::SETTLE, timer::SETTLE_MS);
        }
    }

    /// Shows each monitor's shown and occupied workspaces on its bar.
    fn update_bars(&mut self) {
        let gap = self.model.params().gap.max(0);
        for m in &self.monitors {
            if let Some(shown) = self.model.shown(m.id) {
                let labels = labels(shown, &self.model.occupied(m.id));
                self.bars.set_labels(m.id, &labels, gap);
            }
        }
    }

    /// Parks every window of a hidden workspace past the edge of the monitors. Runs after the
    /// shown windows are placed, so a switch never leaves the screen empty in between.
    fn park_hidden(&mut self) {
        let bounds: Vec<Rect> = self.monitors.iter().map(|m| m.bounds).collect();
        let Some(spot) = parking_spot(&bounds) else {
            return;
        };
        for id in self.model.parked() {
            if self.dry_run {
                if self.printed_parked.insert(id) {
                    self.printed.remove(&id);
                    let exe = exe_of(id).unwrap_or_else(|| "?".into());
                    println!("would park {id} ({exe}) off-screen");
                }
                continue;
            }
            match place::park(id, spot, &bounds) {
                Placed::Unchanged | Placed::Moved => {}
                Placed::Denied => {
                    eprintln!(
                        "ktwm: Windows refused to park {id} (running as administrator?); floating it"
                    );
                    self.model.mark_unmovable(id);
                }
                Placed::Failed(reason) => eprintln!("ktwm: could not park {id}: {reason}"),
            }
        }
    }

    /// Runs a hotkey command.
    pub fn command(&mut self, command: Command) -> Flow {
        match command {
            Command::Quit => return Flow::Quit,
            Command::Pause => self.toggle_pause(),
            _ if self.paused => {}
            Command::Retile => self.rescan(),
            Command::FocusNext | Command::FocusPrev => {
                let next = place::foreground().and_then(|fg| {
                    if command == Command::FocusNext {
                        self.model.focus_next(fg)
                    } else {
                        self.model.focus_prev(fg)
                    }
                });
                if let Some(target) = next {
                    place::focus(target);
                }
            }
            Command::SwapMaster => {
                if place::foreground().is_some_and(|fg| self.model.swap_with_master(fg)) {
                    self.apply(true);
                }
            }
            Command::ShrinkMaster => {
                if self.model.shrink_master() {
                    self.apply(true);
                }
            }
            Command::GrowMaster => {
                if self.model.grow_master() {
                    self.apply(true);
                }
            }
            Command::ShowWorkspace(workspace) => self.show_workspace(workspace),
            Command::SendToWorkspace(workspace) => self.send_to_workspace(workspace),
            Command::ToggleFloat => {
                if let Some(fg) = place::foreground() {
                    let monitor = monitor_of_window(fg);
                    if self.model.toggle_float(fg, monitor) != FloatToggle::Unchanged {
                        self.apply(true);
                    }
                }
            }
        }
        Flow::Continue
    }

    /// `Alt+Shift+N`: shows workspace N on the focused monitor and focuses the window that had
    /// focus there last (or its first window, or the desktop when it is empty).
    fn show_workspace(&mut self, workspace: Workspace) {
        let monitor = self.focused_monitor();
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
    fn send_to_workspace(&mut self, workspace: Workspace) {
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
    fn focus_workspace(&self, monitor: MonitorId, workspace: Workspace) {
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

    /// The monitor workspace keys act on: the focused tiled window's, else the one under the
    /// mouse pointer (the desktop or a floating window has focus).
    fn focused_monitor(&self) -> MonitorId {
        place::foreground()
            .filter(|&fg| !self.model.is_parked(fg))
            .and_then(|fg| self.model.monitor_of(fg))
            .unwrap_or_else(monitor_at_cursor)
    }

    /// The number users see for a monitor: its place in `ktwm list`, from 1.
    fn monitor_number(&self, monitor: MonitorId) -> usize {
        self.monitors
            .iter()
            .position(|m| m.id == monitor)
            .map_or(0, |i| i + 1)
    }

    fn toggle_pause(&mut self) {
        if self.paused {
            self.paused = false;
            eprintln!("ktwm: resumed");
            self.rescan();
        } else {
            let restored = place::restore_all();
            self.bars.hide();
            self.printed.clear();
            self.printed_parked.clear();
            self.paused = true;
            eprintln!("ktwm: paused; restored {restored} windows. Alt+Shift+P resumes.");
        }
    }
}
