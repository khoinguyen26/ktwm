//! The Win32 boundary: the only module that calls Windows or uses `unsafe`. Every unsafe call is
//! wrapped in a safe function here; the rest of ktwm sees only engine types (`WindowId`,
//! `MonitorId`, `Rect`, `WindowFacts`). See the `win32-windowing` skill for the API notes.

mod alert;
mod app;
mod bar;
mod hooks;
mod hotkeys;
mod monitors;
mod place;
mod recovery;
mod rules_window;
mod runtime;
mod tray;
mod window;

pub use app::run;
pub use monitors::{Monitor, monitors};
pub use recovery::{Recovered, is_running, recover};
pub use window::{Scanned, scan};

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::SetTimer;

use crate::engine::{Rect, WindowId};

/// Timers on ktwm's hidden window, by `WM_TIMER` id.
mod timer {
    /// Window events settle for this long before they are processed.
    pub const DEBOUNCE: usize = 1;
    pub const DEBOUNCE_MS: u32 = 40;
    /// After windows move, apply the layout once more: apps that were un-maximized or changed
    /// DPI have resized themselves by then.
    pub const SETTLE: usize = 2;
    pub const SETTLE_MS: u32 = 250;
    /// Display and taskbar changes settle for this long before a rescan.
    pub const DISPLAY: usize = 3;
    pub const DISPLAY_MS: u32 = 500;
    /// `--exit-after`.
    pub const EXIT: usize = 4;
    /// A monitor missing from a rescan may come back (on wake from sleep a DisplayPort monitor
    /// drops out for a few seconds); after this long it counts as unplugged and its windows move
    /// to the primary monitor.
    pub const DETACH: usize = 5;
    pub const DETACH_MS: u32 = 10_000;
    /// After a monitor comes back, Windows keeps moving windows for a few seconds (displays
    /// settle, apps rescale); its windows do not change monitor until this has passed.
    pub const RETURN: usize = 6;
    pub const RETURN_MS: u32 = 5_000;
}

/// Shows an error in a message box: for `ktwmw.exe`, which has no console, when it stops before
/// running (bad arguments).
pub fn show_error(message: &str) {
    alert::set_windowless(true);
    alert::fatal(message);
}

/// Makes every coordinate ktwm reads or writes physical pixels. Call first, before any window
/// exists. Failing (for example because a manifest already set it) is reported, not fatal.
pub fn set_dpi_awareness() {
    // SAFETY: takes a predefined context constant and touches no memory of ours.
    let result =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if let Err(err) = result {
        eprintln!("ktwm: could not set per-monitor DPI awareness: {err}");
    }
}

/// (Re)starts timer `id` on `window`; an existing timer with that id starts over.
fn set_timer(window: HWND, id: usize, ms: u32) {
    // SAFETY: a window-bound timer without a callback; WM_TIMER goes to `window`'s procedure.
    if unsafe { SetTimer(Some(window), id, ms, None) } == 0 {
        eprintln!("ktwm: SetTimer {id} failed");
    }
}

/// An `HWND`'s value as an engine id.
fn window_id(hwnd: HWND) -> WindowId {
    WindowId(hwnd.0 as isize)
}

/// An engine id back to the `HWND` it came from.
fn hwnd(id: WindowId) -> HWND {
    HWND(id.0 as *mut c_void)
}

/// A Win32 `RECT` (left/top/right/bottom) as an engine rect (origin and size).
const fn rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// UTF-16 up to the first NUL, lossily decoded.
fn utf16(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
