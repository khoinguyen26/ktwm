//! Moving, focusing, and restoring other apps' windows.
//!
//! Original placements live in their own thread-local, apart from the runtime state, so the panic
//! hook can still restore windows when a panic happened while the runtime was borrowed.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowPlacement, IsHungAppWindow, IsWindow, IsZoomed, SW_RESTORE,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetForegroundWindow,
    SetWindowPlacement, SetWindowPos, ShowWindowAsync, WINDOWPLACEMENT,
};

use super::window::{frame, is_alive, window_rect};
use super::{hwnd, window_id};
use crate::engine::{Rect, WindowId, outer_for_visible};

thread_local! {
    /// Each managed window's placement from before ktwm first moved it.
    static ORIGINAL: RefCell<HashMap<WindowId, WINDOWPLACEMENT>> = RefCell::new(HashMap::new());
}

/// What [`place`] did.
#[derive(Debug)]
pub enum Placed {
    /// Already there.
    Unchanged,
    /// A move was posted to the window's thread.
    Moved,
    /// Windows refused: usually an elevated window and an unelevated ktwm (UIPI).
    Denied,
    /// Any other failure, such as a window that closed meanwhile.
    Failed(String),
}

/// Moves a window so its visible frame covers `target`, un-maximizing it first if needed. The
/// first time, its current placement is recorded for [`restore_all`].
///
/// Everything is posted to the window's own thread (`ShowWindowAsync`, `SWP_ASYNCWINDOWPOS`), in
/// order, so a hung app cannot block ktwm.
pub fn place(id: WindowId, target: Rect) -> Placed {
    let handle = hwnd(id);
    record(id);
    // SAFETY: reads window state only.
    let maximized = unsafe { IsZoomed(handle) }.as_bool();
    if maximized {
        // SAFETY: posts a show command to the window's thread; returns the previous visibility,
        // which is not an error indicator.
        let _was_visible = unsafe { ShowWindowAsync(handle, SW_RESTORE) };
    }
    // While still maximized these are the maximized rects; the settle pass corrects the borders.
    let window = window_rect(handle);
    let outer = outer_for_visible(target, window, frame(handle));
    if !maximized && outer == window {
        return Placed::Unchanged;
    }
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
    // SAFETY: plain values; the move is posted to the window's own thread.
    match unsafe { SetWindowPos(handle, None, outer.x, outer.y, outer.w, outer.h, flags) } {
        Ok(()) => Placed::Moved,
        Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() => Placed::Denied,
        Err(err) => Placed::Failed(err.message()),
    }
}

/// Records a window's current placement, unless it already has one.
fn record(id: WindowId) {
    let known = ORIGINAL.with(|o| o.borrow().contains_key(&id));
    if known {
        return;
    }
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: writes one WINDOWPLACEMENT with `length` set, as the API requires.
    if unsafe { GetWindowPlacement(hwnd(id), &raw mut placement) }.is_ok() {
        ORIGINAL.with(|o| o.borrow_mut().insert(id, placement));
    }
}

/// Drops a window's recorded placement: it closed.
pub fn forget(id: WindowId) {
    ORIGINAL.with(|o| o.borrow_mut().remove(&id));
}

/// Drops the records of windows that no longer exist, so a reused handle never inherits a closed
/// window's placement.
pub fn forget_closed() {
    let ids: Vec<WindowId> = ORIGINAL.with(|o| o.borrow().keys().copied().collect());
    let closed: Vec<WindowId> = ids.into_iter().filter(|&id| !is_alive(id)).collect();
    ORIGINAL.with(|o| {
        let mut o = o.borrow_mut();
        for id in closed {
            o.remove(&id);
        }
    });
}

/// Puts every managed window back where it was before ktwm moved it (maximizing the ones that
/// were maximized) and forgets the records. Returns how many windows were restored.
pub fn restore_all() -> usize {
    let saved = ORIGINAL.with(|o| std::mem::take(&mut *o.borrow_mut()));
    restore(saved)
}

/// [`restore_all`] for the panic hook: gives up quietly instead of panicking again when the
/// records are unavailable.
pub fn restore_after_panic() -> usize {
    let saved = ORIGINAL
        .try_with(|o| o.try_borrow_mut().map(|mut o| std::mem::take(&mut *o)))
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    restore(saved)
}

fn restore(saved: HashMap<WindowId, WINDOWPLACEMENT>) -> usize {
    let mut restored = 0;
    for (id, placement) in saved {
        let handle = hwnd(id);
        // SAFETY: validates the handle only.
        if !unsafe { IsWindow(Some(handle)) }.as_bool() {
            continue;
        }
        // SAFETY: reads window state only. SetWindowPlacement waits for the window's thread, so
        // hung windows are skipped rather than freezing ktwm.
        if unsafe { IsHungAppWindow(handle) }.as_bool() {
            eprintln!("ktwm: {id} is not responding; not restored");
            continue;
        }
        // SAFETY: passes a WINDOWPLACEMENT that GetWindowPlacement filled in for this window.
        match unsafe { SetWindowPlacement(handle, &raw const placement) } {
            Ok(()) => restored += 1,
            Err(err) => eprintln!("ktwm: could not restore {id}: {}", err.message()),
        }
    }
    restored
}

/// The window that has keyboard focus, if any.
#[must_use]
pub fn foreground() -> Option<WindowId> {
    // SAFETY: no arguments; returns a handle or null.
    let handle = unsafe { GetForegroundWindow() };
    (!handle.is_invalid()).then(|| window_id(handle))
}

/// Gives `id` keyboard focus. Windows may refuse (foreground lock); the taskbar button then
/// flashes instead.
pub fn focus(id: WindowId) -> bool {
    // SAFETY: plain handle; a stale one fails.
    unsafe { SetForegroundWindow(hwnd(id)) }.as_bool()
}
