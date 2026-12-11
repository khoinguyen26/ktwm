//! The running window manager: the engine model plus the Win32 calls that observe and move
//! windows. Lives on the main thread; reached only from the hidden window's procedure.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use super::bar::Bars;
use super::hooks::Pending;
use super::monitors::{Monitor, monitor_at_cursor, monitors};
use super::place::{self, Placed};
use super::window::{Scanned, exe_of, frame_of, inspect_window, is_alive, monitor_of_window, scan};
use super::{set_timer, timer};
use crate::engine::bar::{height_for_dpi, labels, split};
use crate::engine::{
    Command, Context, Decision, FloatReason, FloatToggle, FocusChange, LayoutParams, Model,
    MonitorId, MonitorKey, Rect, Route, RuleId, Rules, Seen, Size, WindowId, Workspace, classify,
    off_screen, parking_spot,
};
use crate::list::format_rect;

/// Settle passes after one layout change: enough for windows finishing an un-maximize
/// animation, bounded so an app that keeps moving itself cannot loop ktwm.
const SETTLE_PASSES: u8 = 4;

/// How long after a rule parks a new window focus does not follow it to its hidden workspace:
/// long enough for an app to activate the window it just opened, short enough that `Alt+Tab` to
/// it soon after shows its workspace as usual.
const ROUTED_FOCUS: Duration = Duration::from_secs(5);

mod monitors;
mod rules;

/// Whether a decision puts a window on a workspace: tiled, or floating on the remote workspace.
fn listed(decision: Decision) -> bool {
    matches!(
        decision,
        Decision::Tile | Decision::Float(FloatReason::Remote)
    )
}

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
    /// When ktwm started, for the timestamps of the monitor log lines.
    started: Instant,
    /// The monitor list of the last rescan, to log when it changes.
    last_monitors: Vec<MonitorId>,
    /// The foreground window as of the last event or command: tells whether a new foreground
    /// window was chosen by the user or by Windows (see [`FocusChange`]).
    foreground: Option<WindowId>,
    /// The foreground window before `foreground`: where focus goes back when a window that took
    /// focus as it opened turns out to belong on a hidden workspace (`runtime/rules.rs`).
    prior_foreground: Option<WindowId>,
    /// Settle passes still allowed after the latest layout change.
    settles_left: u8,
    /// Windows the last settle pass found in place but bigger than their tile. A window counts
    /// as refusing to shrink only if the next pass, after ktwm re-applied its size, finds it
    /// bigger again: apps coming back from parking or un-maximizing can be briefly oversized.
    oversized: HashSet<WindowId>,
    /// The user's app rules (`docs/configuration.md`).
    rules: Rules,
    /// The config file the rules come from, read again on `Alt+Shift+R`; `None` without
    /// `%APPDATA%`.
    config: Option<PathBuf>,
    /// New windows that a rule parked on a hidden workspace, and when: focus does not follow
    /// them there for [`ROUTED_FOCUS`].
    routed: HashMap<WindowId, Instant>,
    /// While the rules window is open: the rules from before it opened, to tell which changed,
    /// and the window that had focus, to focus it again when it closes (`runtime/rules.rs`).
    rules_before: Option<Rules>,
    rules_focus: Option<WindowId>,
}

impl Runtime {
    pub fn new(window: HWND, dry_run: bool, rules: Rules, config: Option<PathBuf>) -> Self {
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
            foreground: place::foreground(),
            prior_foreground: None,
            started: Instant::now(),
            last_monitors: Vec::new(),
            settles_left: 0,
            oversized: HashSet::new(),
            rules,
            config,
            routed: HashMap::new(),
            rules_before: None,
            rules_focus: None,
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
        self.rescan_with(Context::Scan, &[]);
    }

    /// [`Runtime::rescan`], judging windows in `context`, and moving the windows that `changed`
    /// rules match to their workspaces (the rules window closed). The rules window uses
    /// [`Context::Event`], so closing it does not un-maximize windows as `Alt+Shift+R` does.
    fn rescan_with(&mut self, context: Context, changed: &[RuleId]) {
        if self.paused {
            return;
        }
        let before = self.homes();
        self.monitors = monitors();
        let ids: Vec<MonitorId> = self.monitors.iter().map(|m| m.id).collect();
        if ids != self.last_monitors && !self.last_monitors.is_empty() {
            let list: Vec<String> = ids.iter().map(ToString::to_string).collect();
            eprintln!("ktwm: [{}] monitors now: {}", self.clock(), list.join(", "));
        }
        self.last_monitors = ids;
        // Each work area is the bar on top, edge to edge, and the tiles below it.
        let mut areas = Vec::with_capacity(self.monitors.len());
        let mut strips = Vec::with_capacity(self.monitors.len());
        for m in &self.monitors {
            let (strip, tiles) = split(m.work_area, height_for_dpi(m.dpi));
            areas.push((m.id, m.key, tiles));
            strips.push((m.id, strip, m.dpi));
        }
        let waiting = self.model.has_detached();
        let settling = self.model.has_returned();
        self.model.set_monitors(&areas);
        if !settling && self.model.has_returned() && !(waiting && !self.model.has_detached()) {
            eprintln!(
                "ktwm: [{}] a monitor that was unplugged came back; its windows return to it",
                self.clock()
            );
        }
        if waiting && !self.model.has_detached() {
            eprintln!(
                "ktwm: [{}] the monitor came back; its windows return to it",
                self.clock()
            );
        }
        if self.model.has_returned() {
            set_timer(self.window, timer::RETURN, timer::RETURN_MS);
        }
        if !waiting && self.model.has_detached() {
            eprintln!(
                "ktwm: [{}] a monitor went away; its windows wait {} s for it to come back",
                self.clock(),
                timer::DETACH_MS / 1000
            );
            set_timer(self.window, timer::DETACH, timer::DETACH_MS);
        }
        self.bars.sync(&strips);
        // Learned again on the settle pass if they still hold (apps, zoom or DPI may change).
        self.model.forget_minimums();
        let seen: Vec<Seen> = scan(&self.monitors)
            .into_iter()
            .map(|s| {
                let decision = classify(&s.facts, context, &self.rules);
                Seen {
                    window: s.id,
                    monitor: self.seen_on(&s),
                    tileable: listed(decision),
                    remote: decision == Decision::Float(FloatReason::Remote),
                    route: self.rules.route(&s.facts),
                    floated: decision == Decision::Float(FloatReason::Rule),
                }
            })
            .collect();
        let floated: Vec<WindowId> = seen
            .iter()
            .filter(|s| s.floated && self.model.is_parked(s.window))
            .map(|s| s.window)
            .collect();
        self.model.sync(&seen);
        if !changed.is_empty() {
            let matched: Vec<(WindowId, Route)> = seen
                .iter()
                .filter_map(|s| s.route.map(|r| (s.window, r)))
                .collect();
            for id in self.model.reroute(&matched, changed) {
                let exe = exe_of(id).unwrap_or_else(|| "?".into());
                let workspace = self
                    .model
                    .workspace_of(id)
                    .map(|(_, w)| w)
                    .unwrap_or_default();
                eprintln!("ktwm: moved {id} ({exe}) to workspace {workspace} (its rule changed)");
            }
        }
        self.return_floated(&floated);
        self.report_moves(&before, "scan");
        place::forget_closed();
        self.printed
            .retain(|w, _| seen.iter().any(|s| s.window == *w));
        self.apply(true);
        // A rule may have parked the focused window (at startup, or after the config changed):
        // typing must never go to a window off-screen.
        if let Some(fg) = place::foreground().filter(|&fg| self.model.is_parked(fg))
            && let Some(monitor) = self.model.monitor_of(fg)
            && let Some(shown) = self.model.shown(monitor)
        {
            eprintln!(
                "ktwm: the focused window {fg} is on a hidden workspace; focusing workspace {shown}"
            );
            self.focus_workspace(monitor, shown);
        }
    }

    /// Whether a monitor went away and its windows wait for it to come back.
    pub fn waiting_for_monitor(&self) -> bool {
        self.model.has_detached()
    }

    /// The monitors that came back have settled.
    pub fn settle_returned(&mut self) {
        if self.model.has_returned() {
            eprintln!("ktwm: [{}] the returned monitor settled", self.clock());
        }
        self.model.settle_returned();
    }

    /// A monitor stayed away for the whole grace period: it was unplugged, so its windows join
    /// the primary monitor's workspaces.
    pub fn merge_detached(&mut self) {
        let before = self.homes();
        if !self.model.merge_detached() {
            return;
        }
        eprintln!(
            "ktwm: [{}] a monitor did not come back; its windows moved to the primary monitor",
            self.clock()
        );
        self.report_moves(&before, "merge");
        self.rescan();
    }

    /// Handles the window events collected since the last debounce.
    pub fn process(&mut self, pending: Pending) {
        if self.paused {
            return;
        }
        let before = self.homes();
        let mut changed = false;
        for (id, significant) in pending.windows {
            if significant || self.model.knows(id) {
                changed |= self.update(id);
            }
        }
        self.report_moves(&before, "event");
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
            return if listed(classify(&window.facts, Context::Event, &self.rules)) {
                false
            } else {
                self.model.suspend(id, None)
            };
        }
        let seen_on = self.seen_on(&window);
        match classify(&window.facts, Context::Event, &self.rules) {
            d if listed(d) && self.model.is_tiled(id) => {
                seen_on.is_some_and(|monitor| self.model.move_to(id, monitor))
            }
            Decision::Float(FloatReason::Remote) if !self.model.knows(id) => {
                self.open_remote(id, seen_on)
            }
            d if listed(d) => self.add(id, &window.facts, seen_on),
            // Minimized, maximized, hidden, cloaked...: keep its place for when it comes back.
            _ => self.model.suspend(id, seen_on),
        }
    }

    /// A remote-session window opened: it joins the remote workspace of its monitor, which then
    /// shows it, so the window does not vanish as it opens.
    fn open_remote(&mut self, id: WindowId, seen_on: Option<MonitorId>) -> bool {
        let Some(monitor) = seen_on else {
            return false;
        };
        let previous = self.model.shown(monitor);
        if !self.model.add_remote(id, Some(monitor)) {
            return false;
        }
        let exe = exe_of(id).unwrap_or_else(|| "?".into());
        eprintln!("ktwm: {id} ({exe}) joined workspace {}", Workspace::REMOTE);
        if let Some(old) = previous
            && let Some(fg) = self.foreground
            && self.model.workspace_of(fg) == Some((monitor, old))
        {
            self.last_focus.insert((monitor, old), fg);
        }
        if self.model.show(monitor, Workspace::REMOTE) {
            eprintln!(
                "ktwm: monitor {} shows workspace {} (a remote session opened)",
                self.monitor_number(monitor),
                Workspace::REMOTE
            );
        }
        true
    }

    /// Every known window's monitor, to report which ones changed monitor.
    fn homes(&self) -> HashMap<WindowId, MonitorKey> {
        self.model.homes().into_iter().collect()
    }

    /// Logs each known window whose monitor changed since `before` (`cause`: what changed it).
    /// Windows that joined or left are not reported.
    fn report_moves(&self, before: &HashMap<WindowId, MonitorKey>, cause: &str) {
        for (window, monitor) in self.model.homes() {
            if let Some(&was) = before.get(&window).filter(|&&was| was != monitor) {
                let exe = exe_of(window).unwrap_or_else(|| "?".into());
                eprintln!(
                    "ktwm: [{}] {window} ({exe}) moved from monitor {} to {} ({cause})",
                    self.clock(),
                    self.monitor_label(was),
                    self.monitor_label(monitor)
                );
            }
        }
    }

    /// A monitor's number in `ktwm list`, or "gone" when it is not attached.
    fn monitor_label(&self, key: MonitorKey) -> String {
        match self.monitors.iter().find(|m| m.key == key) {
            Some(m) => self.monitor_number(m.id).to_string(),
            None => "gone".into(),
        }
    }

    /// Seconds since ktwm started, for log lines that are compared with other logs.
    fn clock(&self) -> String {
        format!("+{:.1}s", self.started.elapsed().as_secs_f64())
    }

    /// The monitor a window is on, or `None` when it is on no monitor: parked, or minimized to
    /// -32000,-32000. Windows names the nearest monitor then, which says nothing about where the
    /// window belongs (`Win+D` restoring a parked window must not tile it on the primary monitor).
    fn seen_on(&self, window: &Scanned) -> Option<MonitorId> {
        let bounds: Vec<Rect> = self.monitors.iter().map(|m| m.bounds).collect();
        (!off_screen(window.facts.frame, &bounds)).then_some(window.monitor)
    }

    /// A parked window became the foreground window. If the user put it there (`Alt+Tab`, a
    /// taskbar click, restoring it from the taskbar), show its workspace. If Windows did, because
    /// the focused window closed, hid or was minimized, keep the workspace and focus it again, so
    /// typing never goes to an invisible window. Reads the foreground window now rather than
    /// trusting the event, which may predate a workspace switch.
    fn follow_focus(&mut self) -> bool {
        let previous = self.foreground;
        let Some(fg) = place::foreground() else {
            return false;
        };
        self.foreground = Some(fg);
        if previous == Some(fg) {
            return false;
        }
        self.prior_foreground = previous;
        self.routed.retain(|_, at| at.elapsed() < ROUTED_FOCUS);
        if self.routed.contains_key(&fg) && self.model.is_parked(fg) {
            self.keep_focus(previous, fg);
            return false;
        }
        let change = match previous {
            Some(p) if !self.on_screen(p) => FocusChange::Fallback,
            _ => FocusChange::Moved,
        };
        if let Some((monitor, workspace)) = self.model.follow_focus(fg, change) {
            eprintln!(
                "ktwm: monitor {} shows workspace {workspace} (focus moved there)",
                self.monitor_number(monitor)
            );
            return true;
        }
        if change == FocusChange::Fallback && self.model.is_parked(fg) {
            let monitor = self.focused_monitor();
            if let Some(shown) = self.model.shown(monitor) {
                eprintln!(
                    "ktwm: focus fell to parked {fg}; focusing workspace {shown} on monitor {}",
                    self.monitor_number(monitor)
                );
                self.focus_workspace(monitor, shown);
                self.foreground = place::foreground();
            }
        }
        false
    }

    /// Whether a window still exists, visible and not minimized.
    fn on_screen(&self, id: WindowId) -> bool {
        inspect_window(id, &self.monitors)
            .is_some_and(|w| w.facts.visible && !w.facts.minimized && !w.facts.cloaked)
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
        // The windows sent a move by this call. Moves are posted, so theirs may not have
        // happened yet.
        let mut moved = HashSet::new();
        loop {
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
                match place::place(p.window, p.rect, moved.contains(&p.window)) {
                    Placed::Unchanged => {}
                    Placed::Moved => {
                        moved.insert(p.window);
                    }
                    Placed::Denied => {
                        eprintln!(
                            "ktwm: Windows refused to move {} (running as administrator?); floating it",
                            p.window
                        );
                        self.model.mark_unmovable(p.window);
                        refused = true;
                    }
                    Placed::Failed(reason) => {
                        eprintln!("ktwm: could not move {}: {reason}", p.window);
                    }
                }
            }
            // The refused windows left the layout; the rest take their space, moved again after
            // the moves still queued.
            if !refused {
                break;
            }
        }
        self.return_floating();
        self.park_hidden();
        self.update_bars();
        if !moved.is_empty() && settle {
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

    /// Brings the windows of shown remote workspaces back on screen, where they were when they
    /// were parked. They are never resized to a tile.
    fn return_floating(&mut self) {
        let gap = self.model.params().gap.max(0);
        for id in self.model.shown_floating() {
            if self.dry_run {
                if self.printed_parked.remove(&id) {
                    let exe = exe_of(id).unwrap_or_else(|| "?".into());
                    println!("would return {id} ({exe}) to where it was");
                }
                continue;
            }
            // Only for a window ktwm did not park itself: the top-left of its monitor's tiles.
            let fallback = self
                .model
                .monitor_of(id)
                .and_then(|m| self.monitors.iter().find(|x| x.id == m))
                .map_or((0, 0), |m| {
                    let (_, tiles) = split(m.work_area, height_for_dpi(m.dpi));
                    (tiles.x + gap, tiles.y + gap)
                });
            match place::return_parked(id, fallback, true) {
                Placed::Unchanged | Placed::Moved => {}
                Placed::Denied => {
                    eprintln!(
                        "ktwm: Windows refused to move {id} (running as administrator?); floating it"
                    );
                    self.model.mark_unmovable(id);
                }
                Placed::Failed(reason) => eprintln!("ktwm: could not move {id}: {reason}"),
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
            match place::park(id, spot, &bounds, self.model.on_remote(id)) {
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
            // Opened and closed by the window procedure, outside the runtime (`app.rs`).
            Command::RulesWindow => {}
            _ if self.paused => {}
            Command::Retile => {
                self.reload_config();
                self.rescan();
            }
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
            Command::NextLayout => {
                let mode = self.model.next_layout();
                eprintln!("ktwm: layout: {mode}");
                self.apply(true);
            }
            Command::ShowWorkspace(workspace) => self.show_workspace(workspace),
            Command::SendToWorkspace(workspace) => self.send_to_workspace(workspace),
            Command::FocusMonitor(direction) => self.focus_monitor(direction),
            Command::SendToMonitor(direction) => self.send_to_monitor(direction),
            Command::ToggleFloat => {
                if let Some(fg) = place::foreground() {
                    let monitor = monitor_of_window(fg);
                    if self.model.toggle_float(fg, monitor) != FloatToggle::Unchanged {
                        self.apply(true);
                    }
                }
            }
        }
        // ktwm's own focus changes may not come back as events (the hooks skip its process).
        self.foreground = place::foreground();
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

    /// Whether ktwm is paused (`Alt+Shift+P`): windows restored, nothing tiled.
    pub const fn is_paused(&self) -> bool {
        self.paused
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
