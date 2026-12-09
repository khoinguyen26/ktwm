//! Display monitors and their work areas.

use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, MONITORINFOF_PRIMARY};
use windows::core::BOOL;

use super::rect;
use crate::engine::{MonitorId, Rect};

/// One display monitor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Monitor {
    pub id: MonitorId,
    pub primary: bool,
    /// The whole screen.
    pub bounds: Rect,
    /// The screen minus the taskbar: the workspace bar and the tiles below it.
    pub work_area: Rect,
    /// Effective DPI (96 at 100% scaling); 0 if Windows did not say.
    pub dpi: u32,
}

/// The monitor under the mouse pointer (the nearest one if the pointer cannot be read).
#[must_use]
pub fn monitor_at_cursor() -> MonitorId {
    let mut point = POINT::default();
    // SAFETY: writes one POINT into `point`; on failure it stays at the origin.
    if unsafe { GetCursorPos(&raw mut point) }.is_err() {
        eprintln!("ktwm: GetCursorPos failed");
    }
    // SAFETY: returns a handle only; DEFAULTTONEAREST always yields a monitor.
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    MonitorId(monitor.0 as isize)
}

/// Every attached monitor, primary first, then left to right and top to bottom.
#[must_use]
pub fn monitors() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: `collect` only pushes onto `handles` through the LPARAM, which points at a live
    // local for the whole (synchronous) enumeration.
    let ok = unsafe {
        EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize))
    };
    if !ok.as_bool() {
        eprintln!("ktwm: EnumDisplayMonitors failed");
    }
    let mut list: Vec<Monitor> = handles.into_iter().filter_map(info).collect();
    list.sort_by_key(|m| (!m.primary, m.bounds.x, m.bounds.y));
    list
}

unsafe extern "system" fn collect(
    monitor: HMONITOR,
    _hdc: HDC,
    _clip: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: `monitors` passes a pointer to its `Vec<HMONITOR>`, alive and not otherwise
    // borrowed until EnumDisplayMonitors returns.
    let handles = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
    handles.push(monitor);
    true.into()
}

fn info(handle: HMONITOR) -> Option<Monitor> {
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `mi` is a properly sized MONITORINFO with cbSize set, as the API requires.
    if !unsafe { GetMonitorInfoW(handle, &raw mut mi) }.as_bool() {
        return None;
    }
    Some(Monitor {
        id: MonitorId(handle.0 as isize),
        primary: mi.dwFlags & MONITORINFOF_PRIMARY != 0,
        bounds: rect(mi.rcMonitor),
        work_area: rect(mi.rcWork),
        dpi: dpi(handle),
    })
}

/// The monitor's effective DPI, or 0 when it cannot be read.
fn dpi(handle: HMONITOR) -> u32 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: writes two u32s into locals; the handle came from EnumDisplayMonitors.
    match unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y) } {
        Ok(()) => x,
        Err(err) => {
            eprintln!("ktwm: GetDpiForMonitor failed: {}", err.message());
            0
        }
    }
}
