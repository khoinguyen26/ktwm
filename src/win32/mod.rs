//! The Win32 boundary: the only module that calls Windows or uses `unsafe`. Every unsafe call is
//! wrapped in a safe function here; the rest of ktwm sees only engine types (`WindowId`,
//! `MonitorId`, `Rect`, `WindowFacts`). See the `win32-windowing` skill for the API notes.

mod monitors;
mod window;

pub use monitors::{Monitor, monitors};
pub use window::{Scanned, scan};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

use crate::engine::{Rect, WindowId};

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

/// An `HWND`'s value as an engine id.
fn window_id(hwnd: HWND) -> WindowId {
    WindowId(hwnd.0 as isize)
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
