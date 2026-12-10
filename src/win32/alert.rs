//! The errors the user must act on (`docs/design/tray.md` › Errors to act on). Each one is
//! printed; in a windowless run (`ktwmw.exe`), where that printing goes nowhere, it is also
//! queued and shown in a message box. The box opens from the window procedure on
//! [`WM_APP_ALERT`], never where the alert is raised: its modal loop dispatches ktwm's messages,
//! so it must not open while the runtime is borrowed.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW, PostMessageW, WM_APP,
};
use windows::core::{HSTRING, w};

use crate::alerts::Alerts;

/// Posted to ktwm's window: show the queued alerts.
pub const WM_APP_ALERT: u32 = WM_APP + 2;

thread_local! {
    static ALERTS: RefCell<Alerts> = RefCell::new(Alerts::default());
    static WINDOWLESS: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<Option<HWND>> = const { Cell::new(None) };
}

/// Whether alerts also go to a message box: set once, before anything can raise one.
pub fn set_windowless(windowless: bool) {
    WINDOWLESS.set(windowless);
}

/// ktwm's window exists: alerts are posted to it, including any raised before.
pub fn attach(window: HWND) {
    WINDOW.set(Some(window));
    if WINDOWLESS.get() {
        post(window);
    }
}

/// ktwm's window is going away: alerts from now on are only printed.
pub fn detach() {
    WINDOW.set(None);
}

/// Reports an error the user must act on.
pub fn alert(message: &str) {
    eprintln!("ktwm: {message}");
    if !WINDOWLESS.get() {
        return;
    }
    ALERTS.with_borrow_mut(|alerts| alerts.push(message));
    if let Some(window) = WINDOW.get() {
        post(window);
    }
}

/// Shows the queued alerts in one box, on [`WM_APP_ALERT`]. Call it only from the window
/// procedure, outside any borrow.
pub fn show_pending() {
    let Some(text) = ALERTS.with_borrow_mut(Alerts::begin) else {
        return;
    };
    message_box(&text);
    let more = ALERTS.with_borrow_mut(Alerts::end);
    if more && let Some(window) = WINDOW.get() {
        post(window);
    }
}

/// The error that stops ktwm, after any alerts still queued, in a windowless run; printed
/// otherwise. No message loop runs any more, so the box opens here.
pub fn fatal(message: &str) {
    alert(message);
    if WINDOWLESS.get()
        && let Some(text) = ALERTS.with_borrow_mut(Alerts::begin)
    {
        message_box(&text);
    }
}

fn message_box(text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: two valid strings and no owner window; blocks until the user closes the box,
    // dispatching this thread's messages meanwhile.
    let _closed = unsafe {
        MessageBoxW(
            None,
            &text,
            w!("ktwm"),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        )
    };
}

fn post(window: HWND) {
    // SAFETY: posts a message to ktwm's own window.
    if let Err(err) = unsafe { PostMessageW(Some(window), WM_APP_ALERT, WPARAM(0), LPARAM(0)) } {
        eprintln!("ktwm: could not queue a message box: {}", err.message());
    }
}
