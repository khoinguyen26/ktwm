//! Top-level windows: enumeration and the facts classification needs.
//!
//! Every query takes a window handle that may have been destroyed since it was listed. Win32
//! validates handles, so a stale one makes the call fail or return a default; the window is then
//! classified on whatever was read, and gone from the next scan.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, WINDOW_LONG_PTR_INDEX, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_THICKFRAME,
};
use windows::core::{BOOL, PWSTR};

use super::{Monitor, hwnd, rect, utf16, window_id};
use crate::engine::{MonitorId, Rect, WindowFacts, WindowId};

/// A top-level window as a scan found it. Holds no title.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Scanned {
    pub id: WindowId,
    pub monitor: MonitorId,
    /// Executable file name, such as `notepad.exe`; `None` when the process cannot be queried.
    pub exe: Option<String>,
    pub facts: WindowFacts,
}

/// Every top-level window in z-order (topmost first), with its facts. `monitors` (from
/// [`super::monitors`]) supplies the monitor bounds the full-screen rule needs.
#[must_use]
pub fn scan(monitors: &[Monitor]) -> Vec<Scanned> {
    // SAFETY: no arguments, no memory.
    let own_pid = unsafe { GetCurrentProcessId() };
    top_level()
        .into_iter()
        .map(|hwnd| inspect(hwnd, own_pid, monitors))
        .collect()
}

/// One window's facts, for an event about it. `None` when it no longer exists or is not a
/// top-level window (events also arrive for child windows).
#[must_use]
pub fn inspect_window(id: WindowId, monitors: &[Monitor]) -> Option<Scanned> {
    let handle = hwnd(id);
    // SAFETY: returns a handle only; a stale handle returns null.
    let root = unsafe { GetAncestor(handle, GA_ROOT) };
    if !is_alive(id) || root != handle {
        return None;
    }
    // SAFETY: no arguments, no memory.
    let own_pid = unsafe { GetCurrentProcessId() };
    Some(inspect(handle, own_pid, monitors))
}

/// Whether the window still exists.
#[must_use]
pub fn is_alive(id: WindowId) -> bool {
    // SAFETY: validates the handle only.
    unsafe { IsWindow(Some(hwnd(id))) }.as_bool()
}

/// The monitor a window is on (the nearest one if it is off-screen).
#[must_use]
pub fn monitor_of_window(id: WindowId) -> MonitorId {
    monitor_of(hwnd(id))
}

/// A window's visible frame now.
#[must_use]
pub fn frame_of(id: WindowId) -> Rect {
    frame(hwnd(id))
}

/// What identifies a window besides its handle: process id, executable and class name. Never the
/// title.
#[must_use]
pub fn identity(id: WindowId) -> (u32, Option<String>, String) {
    let handle = hwnd(id);
    let pid = process_id(handle);
    (pid, exe_name(pid), class_name(handle))
}

/// The executable that owns a window, such as `notepad.exe`.
#[must_use]
pub fn exe_of(id: WindowId) -> Option<String> {
    exe_name(process_id(hwnd(id)))
}

/// The full path of the executable that owns a window, for its icon (the rules window). Never
/// logged.
#[must_use]
pub fn exe_path_of(id: WindowId) -> Option<String> {
    with_process(process_id(hwnd(id)), image_path).flatten()
}

fn top_level() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: `collect` only pushes onto `list` through the LPARAM, which points at a live local
    // for the whole (synchronous) enumeration.
    if let Err(err) = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut list as isize)) } {
        eprintln!("ktwm: EnumWindows failed: {err}");
    }
    list
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `top_level` passes a pointer to its `Vec<HWND>`, alive and not otherwise borrowed
    // until EnumWindows returns.
    let list = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
    list.push(hwnd);
    true.into()
}

fn inspect(hwnd: HWND, own_pid: u32, monitors: &[Monitor]) -> Scanned {
    let style = window_long(hwnd, GWL_STYLE);
    let ex_style = window_long(hwnd, GWL_EXSTYLE);
    let pid = process_id(hwnd);
    let monitor = monitor_of(hwnd);
    let (exe, elevated) =
        with_process(pid, |p| (image_name(p), is_elevated(p))).unwrap_or((None, false));
    let facts = WindowFacts {
        visible: is_visible(hwnd),
        cloaked: is_cloaked(hwnd),
        class: class_name(hwnd),
        exe: exe.clone().unwrap_or_default(),
        own_process: pid == own_pid,
        elevated: elevated && !own_elevated(),
        tool_window: ex_style & WS_EX_TOOLWINDOW.0 != 0,
        no_activate: ex_style & WS_EX_NOACTIVATE.0 != 0,
        app_window: ex_style & WS_EX_APPWINDOW.0 != 0,
        has_title: has_title(hwnd),
        minimized: is_minimized(hwnd),
        maximized: is_maximized(hwnd),
        owned: has_owner(hwnd),
        resizable: style & WS_THICKFRAME.0 != 0,
        has_caption: style & WS_CAPTION.0 == WS_CAPTION.0,
        frame: frame(hwnd),
        monitor: monitors
            .iter()
            .find(|m| m.id == monitor)
            .map_or_else(Rect::default, |m| m.bounds),
    };
    Scanned {
        id: window_id(hwnd),
        monitor,
        exe,
        facts,
    }
}

fn is_visible(hwnd: HWND) -> bool {
    // SAFETY: reads window state only; a stale handle returns false.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

fn is_minimized(hwnd: HWND) -> bool {
    // SAFETY: reads window state only; a stale handle returns false.
    unsafe { IsIconic(hwnd) }.as_bool()
}

fn is_maximized(hwnd: HWND) -> bool {
    // SAFETY: reads window state only; a stale handle returns false.
    unsafe { IsZoomed(hwnd) }.as_bool()
}

fn has_title(hwnd: HWND) -> bool {
    // SAFETY: returns a length only; the title itself is never read.
    unsafe { GetWindowTextLengthW(hwnd) > 0 }
}

fn has_owner(hwnd: HWND) -> bool {
    // SAFETY: reads a handle only; no owner (or a stale handle) is an error or a null handle.
    unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid())
}

/// `GWL_STYLE` or `GWL_EXSTYLE`; both are 32-bit flag sets, so truncating is intended.
fn window_long(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX) -> u32 {
    // SAFETY: reads a window attribute only; a stale handle returns 0.
    unsafe { GetWindowLongPtrW(hwnd, index) as u32 }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: writes at most `buf.len()` UTF-16 units into `buf`.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    utf16(&buf[..len])
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    dwm_attribute(hwnd, DWMWA_CLOAKED, &mut cloaked) && cloaked != 0
}

/// The visible frame, without the invisible resize borders; falls back to the window rect.
pub(super) fn frame(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    if dwm_attribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r) {
        rect(r)
    } else {
        window_rect(hwnd)
    }
}

/// `GetWindowRect`: the frame plus the invisible resize borders.
pub(super) fn window_rect(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    // SAFETY: writes one RECT into `r`.
    if unsafe { GetWindowRect(hwnd, &raw mut r) }.is_ok() {
        rect(r)
    } else {
        Rect::default()
    }
}

/// Reads a DWM attribute into `out`; returns whether it succeeded. `T` must be the attribute's
/// documented type (`u32` for `DWMWA_CLOAKED`, `RECT` for `DWMWA_EXTENDED_FRAME_BOUNDS`).
fn dwm_attribute<T: Copy>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, out: &mut T) -> bool {
    let size = u32::try_from(size_of::<T>()).unwrap_or(0);
    // SAFETY: DWM writes at most `size` bytes, the size of `*out`, which is a plain Copy value.
    unsafe { DwmGetWindowAttribute(hwnd, attribute, (out as *mut T).cast::<c_void>(), size) }
        .is_ok()
}

fn monitor_of(hwnd: HWND) -> MonitorId {
    // SAFETY: returns a handle only; DEFAULTTONEAREST always yields a monitor.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    MonitorId(monitor.0 as isize)
}

fn process_id(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: writes one u32 into `pid`.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    pid
}

/// The executable's file name (`notepad.exe`), not its full path.
fn exe_name(pid: u32) -> Option<String> {
    with_process(pid, image_name).flatten()
}

/// Runs `f` on a query-only handle to process `pid`; `None` when it cannot be opened.
fn with_process<T>(pid: u32, f: impl FnOnce(HANDLE) -> T) -> Option<T> {
    if pid == 0 {
        return None;
    }
    // SAFETY: opens a query-only handle, closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let result = f(process);
    close(process);
    Some(result)
}

fn image_name(process: HANDLE) -> Option<String> {
    image_path(process).and_then(|path| path.rsplit('\\').next().map(str::to_owned))
}

fn image_path(process: HANDLE) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: writes at most `len` UTF-16 units into `buf` and the written length into `len`.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &raw mut len,
        )
    }
    .ok()?;
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    Some(utf16(&buf[..len]))
}

/// Whether the process runs elevated (as administrator). False when its token cannot be read.
fn is_elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    // SAFETY: writes one handle into `token`, closed below.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.is_err() {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    // SAFETY: writes at most `size_of::<TOKEN_ELEVATION>()` bytes into `elevation`, the struct
    // `TokenElevation` documents, and the written length into `len`.
    let read = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast::<c_void>()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut len,
        )
    };
    close(token);
    read.is_ok() && elevation.TokenIsElevated != 0
}

/// Whether ktwm itself runs elevated; read once, since it cannot change.
fn own_elevated() -> bool {
    static OWN: OnceLock<bool> = OnceLock::new();
    // SAFETY: a pseudo-handle to the current process; it needs no closing.
    *OWN.get_or_init(|| is_elevated(unsafe { GetCurrentProcess() }))
}

fn close(handle: HANDLE) {
    // SAFETY: a handle this module opened, not used afterwards.
    if let Err(err) = unsafe { CloseHandle(handle) } {
        eprintln!("ktwm: CloseHandle failed: {err}");
    }
}
