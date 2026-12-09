//! The running window manager: the engine model plus the Win32 calls that observe and move
//! windows. Lives on the main thread; reached only from the hidden window's procedure.

use std::collections::HashMap;

use windows::Win32::Foundation::HWND;

use super::hooks::Pending;
use super::monitors::{Monitor, monitors};
use super::place::{self, Placed};
use super::window::{exe_of, frame_of, inspect_window, is_alive, monitor_of_window, scan};
use super::{set_timer, timer};
use crate::engine::{
    Command, Context, Decision, FloatToggle, LayoutParams, Model, Rect, Seen, Size, WindowId,
    classify,
};
use crate::list::format_rect;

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
    paused: bool,
    /// `--dry-run`: print placements instead of applying them.
    dry_run: bool,
    /// `--dry-run`: the rect last printed per window, so only changes are printed.
    printed: HashMap<WindowId, Rect>,
}

impl Runtime {
    pub fn new(window: HWND, dry_run: bool) -> Self {
        Self {
            window,
            model: Model::new(LayoutParams::default()),
            monitors: Vec::new(),
            paused: false,
            dry_run,
            printed: HashMap::new(),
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
        let areas: Vec<_> = self.monitors.iter().map(|m| (m.id, m.work_area)).collect();
        self.model.set_monitors(&areas);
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
        match classify(&window.facts, Context::Event) {
            Decision::Tile if self.model.is_tiled(id) => self.model.move_to(id, window.monitor),
            Decision::Tile => self.model.add(id, window.monitor),
            // Minimized, maximized, hidden, cloaked...: keep its place for when it comes back.
            _ => self.model.suspend(id),
        }
    }

    /// The settle pass, once moved windows have had time to react: learn the minimum size of
    /// apps that refused to shrink, and apply once more. Another settle follows only if a new
    /// minimum changed the layout, and minimums only grow, so this ends.
    pub fn settle(&mut self) {
        if self.paused {
            return;
        }
        let learned = !self.dry_run && self.learn_minimums();
        self.apply(learned);
    }

    /// A window that landed at its tile's position but is bigger than the tile refused to shrink:
    /// remember the size it kept. Returns whether anything new was learned.
    fn learn_minimums(&mut self) -> bool {
        const SLACK: i32 = 1;
        let mut learned = false;
        for p in self.model.layout() {
            let actual = frame_of(p.window);
            let in_place =
                (actual.x - p.rect.x).abs() <= SLACK && (actual.y - p.rect.y).abs() <= SLACK;
            if !in_place {
                continue; // Not moved yet, or moved by the user: nothing to learn.
            }
            let kept = |actual: i32, wanted: i32| if actual > wanted + SLACK { actual } else { 0 };
            let minimum = Size::new(kept(actual.w, p.rect.w), kept(actual.h, p.rect.h));
            if minimum != Size::default() && self.model.learn_minimum(p.window, minimum) {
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

    /// Applies the layout. With `settle`, a second pass follows shortly if anything moved.
    fn apply(&mut self, settle: bool) {
        let mut moved = false;
        let mut refused = false;
        for p in self.model.layout() {
            if self.dry_run {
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
            self.apply(settle);
        } else if moved && settle {
            set_timer(self.window, timer::SETTLE, timer::SETTLE_MS);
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

    fn toggle_pause(&mut self) {
        if self.paused {
            self.paused = false;
            eprintln!("ktwm: resumed");
            self.rescan();
        } else {
            let restored = place::restore_all();
            self.printed.clear();
            self.paused = true;
            eprintln!("ktwm: paused; restored {restored} windows. Alt+Shift+P resumes.");
        }
    }
}
