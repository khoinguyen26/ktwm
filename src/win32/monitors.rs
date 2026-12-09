//! Display monitors and their work areas.

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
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
    /// The screen minus the taskbar: the area to tile.
    pub work_area: Rect,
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
    })
}
