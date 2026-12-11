//! Moving, parking, focusing, and restoring other apps' windows.
//!
//! Original placements and the set of parked windows live in their own thread-locals, apart from
//! the runtime state, so the panic hook can still restore windows when a panic happened while the
//! runtime was borrowed. Every change to the parked set is written to the recovery file before
//! the window moves off-screen.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HWND};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetShellWindow, GetWindowPlacement, IsHungAppWindow, IsWindow, IsZoomed,
    SET_WINDOW_POS_FLAGS, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPlacement, SetWindowPos,
    ShowWindowAsync, WINDOWPLACEMENT,
};

use super::recovery::{save, to_saved};
use super::window::{frame, identity, is_alive, window_rect};
use super::{hwnd, window_id};
use crate::engine::{ParkedRecord, Rect, WindowId, off_screen, outer_for_visible};

/// How a parked window is recognised again after a crash.
#[derive(Clone, Debug)]
struct Identity {
    pid: u32,
    exe: String,
    class: String,
}

thread_local! {
    /// Each managed window's placement from before ktwm first moved it.
    static ORIGINAL: RefCell<HashMap<WindowId, WINDOWPLACEMENT>> = RefCell::new(HashMap::new());
    /// Windows ktwm has parked off-screen; mirrored in the recovery file.
    static PARKED: RefCell<HashMap<WindowId, Identity>> = RefCell::new(HashMap::new());
    /// Where each parked window was on screen (`GetWindowRect`) when ktwm moved it off, so a
    /// window of the remote workspace can go back there ([`return_parked`]).
    static PARKED_FROM: RefCell<HashMap<WindowId, Rect>> = RefCell::new(HashMap::new());
}

/// What [`place`] or [`park`] did.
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

/// Moving windows never waits for them: the move is posted to the window's own thread.
const ASYNC_MOVE: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(
    SWP_NOZORDER.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_ASYNCWINDOWPOS.0,
);

/// Moves a window so its visible frame covers `target`, un-maximizing it first if needed (and
/// un-parking it if it was parked). The first time, its current placement is recorded for
/// [`restore_all`].
///
/// Everything is posted to the window's own thread (`ShowWindowAsync`, `SWP_ASYNCWINDOWPOS`), in
/// order, so a hung app cannot block ktwm.
///
/// `pending` says a move posted moments ago may not have happened yet: the window's current rect
/// is then stale, so the move is posted even when that rect already matches, and it lands after
/// the earlier one.
pub fn place(id: WindowId, target: Rect, pending: bool) -> Placed {
    let handle = hwnd(id);
    record(id);
    let maximized = un_maximize(id);
    // While still maximized these are the maximized rects; the settle pass corrects the borders.
    let window = window_rect(handle);
    let outer = outer_for_visible(target, window, frame(handle));
    if !maximized && !pending && outer == window {
        unpark(id);
        return Placed::Unchanged;
    }
    // SAFETY: plain values; the move is posted to the window's own thread.
    let placed = moved(unsafe {
        SetWindowPos(handle, None, outer.x, outer.y, outer.w, outer.h, ASYNC_MOVE)
    });
    if matches!(placed, Placed::Moved) {
        unpark(id);
    }
    placed
}

/// Parks a window of a hidden workspace: moves it, keeping its size, so its top-left corner is at
/// `spot` (from [`crate::engine::parking_spot`]) and no part of it shows on `monitors`. It is
/// written to the recovery file first. A window already off every monitor is left where it is.
///
/// A `floating` window (one of the remote workspace) is restored to where it was when it was last
/// parked, not to where it was before ktwm first touched it: its placement is recorded again,
/// and its rect remembered for [`return_parked`], each time it leaves the screen.
pub fn park(id: WindowId, spot: (i32, i32), monitors: &[Rect], floating: bool) -> Placed {
    let handle = hwnd(id);
    let window = window_rect(handle);
    let on_screen = !off_screen(window, monitors);
    let recorded_again = floating && on_screen && record_again(id);
    if !recorded_again {
        record(id);
    }
    let newly = PARKED.with(|p| !p.borrow().contains_key(&id));
    if newly {
        let (pid, exe, class) = identity(id);
        let exe = exe.unwrap_or_default();
        PARKED.with(|p| p.borrow_mut().insert(id, Identity { pid, exe, class }));
    }
    if newly || recorded_again {
        save_parked();
    }
    let maximized = un_maximize(id);
    if !maximized && !on_screen {
        return Placed::Unchanged;
    }
    if on_screen {
        PARKED_FROM.with(|p| p.borrow_mut().insert(id, window));
    }
    let (x, y) = spot;
    // SAFETY: plain values; the move is posted to the window's own thread.
    let placed = moved(unsafe { SetWindowPos(handle, None, x, y, 0, 0, ASYNC_MOVE | SWP_NOSIZE) });
    if matches!(placed, Placed::Denied | Placed::Failed(_)) {
        unpark(id);
    }
    placed
}

/// Brings a parked window back where it was when it was parked, position and size, or to
/// `fallback` (keeping its size) when ktwm found it off-screen already. A window that is not
/// parked is left alone.
///
/// With `forget`, for a window of a shown remote workspace, ktwm then forgets its placement: the
/// window floats wherever the user puts it, and pause and quit leave it there. Without, for a
/// window that a float rule took off a hidden workspace, pause and quit still put it back where
/// it was before ktwm first moved it.
pub fn return_parked(id: WindowId, fallback: (i32, i32), forget: bool) -> Placed {
    if !PARKED.with(|p| p.borrow().contains_key(&id)) {
        return Placed::Unchanged;
    }
    let handle = hwnd(id);
    let from = PARKED_FROM.with(|p| p.borrow().get(&id).copied());
    let result = match from {
        // SAFETY: plain values; the move is posted to the window's own thread.
        Some(r) => unsafe { SetWindowPos(handle, None, r.x, r.y, r.w, r.h, ASYNC_MOVE) },
        // SAFETY: as above.
        None => unsafe {
            SetWindowPos(
                handle,
                None,
                fallback.0,
                fallback.1,
                0,
                0,
                ASYNC_MOVE | SWP_NOSIZE,
            )
        },
    };
    let placed = moved(result);
    if matches!(placed, Placed::Moved) {
        unpark(id);
        if forget {
            ORIGINAL.with(|o| o.borrow_mut().remove(&id));
        }
    }
    placed
}

/// Restores a maximized window (posted, not waited for). Returns whether it was maximized.
fn un_maximize(id: WindowId) -> bool {
    let handle = hwnd(id);
    // SAFETY: reads window state only.
    let maximized = unsafe { IsZoomed(handle) }.as_bool();
    if maximized {
        // SAFETY: posts a show command to the window's thread; returns the previous visibility,
        // which is not an error indicator.
        let _was_visible = unsafe { ShowWindowAsync(handle, SW_RESTORE) };
    }
    maximized
}

fn moved(result: windows::core::Result<()>) -> Placed {
    match result {
        Ok(()) => Placed::Moved,
        Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() => Placed::Denied,
        Err(err) => Placed::Failed(err.message()),
    }
}

/// Records a window's current placement, unless it already has one.
fn record(id: WindowId) {
    let known = ORIGINAL.with(|o| o.borrow().contains_key(&id));
    if !known {
        record_again(id);
    }
}

/// Records a window's current placement, replacing any recorded before. Returns whether it could
/// be read.
fn record_again(id: WindowId) -> bool {
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: writes one WINDOWPLACEMENT with `length` set, as the API requires.
    let read = unsafe { GetWindowPlacement(hwnd(id), &raw mut placement) }.is_ok();
    if read {
        ORIGINAL.with(|o| o.borrow_mut().insert(id, placement));
    }
    read
}

/// Takes a window off the parked list (and the recovery file) if it was on it.
fn unpark(id: WindowId) {
    PARKED_FROM.with(|p| p.borrow_mut().remove(&id));
    let was_parked = PARKED.with(|p| p.borrow_mut().remove(&id).is_some());
    if was_parked {
        save_parked();
    }
}

/// Writes the recovery file for the windows parked now.
fn save_parked() {
    let records = PARKED.with(|p| ORIGINAL.with(|o| records(&p.borrow(), &o.borrow())));
    save(&records);
}

fn records(
    parked: &HashMap<WindowId, Identity>,
    original: &HashMap<WindowId, WINDOWPLACEMENT>,
) -> Vec<ParkedRecord> {
    let mut records: Vec<ParkedRecord> = parked
        .iter()
        .filter_map(|(&window, who)| {
            original.get(&window).map(|placement| ParkedRecord {
                window,
                pid: who.pid,
                exe: who.exe.clone(),
                class: who.class.clone(),
                placement: to_saved(placement),
            })
        })
        .collect();
    records.sort_by_key(|r| r.window);
    records
}

/// Drops a window's records: it closed.
pub fn forget(id: WindowId) {
    ORIGINAL.with(|o| o.borrow_mut().remove(&id));
    unpark(id);
}

/// Drops the records of windows that no longer exist, so a reused handle never inherits a closed
/// window's placement.
pub fn forget_closed() {
    let ids: Vec<WindowId> = ORIGINAL.with(|o| o.borrow().keys().copied().collect());
    for id in ids.into_iter().filter(|&id| !is_alive(id)) {
        forget(id);
    }
}

/// Puts every managed window back where it was before ktwm moved it (maximizing the ones that
/// were maximized, bringing parked ones back on screen) and forgets the records. The recovery
/// file is deleted, unless a parked window could not be restored: it stays listed. Returns how
/// many windows were restored.
pub fn restore_all() -> usize {
    let saved = ORIGINAL.with(|o| std::mem::take(&mut *o.borrow_mut()));
    let parked = PARKED.with(|p| std::mem::take(&mut *p.borrow_mut()));
    finish(&saved, parked)
}

/// [`restore_all`] for the panic hook: gives up quietly instead of panicking again when the
/// records are unavailable.
pub fn restore_after_panic() -> usize {
    let saved = ORIGINAL
        .try_with(|o| o.try_borrow_mut().map(|mut o| std::mem::take(&mut *o)))
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let parked = PARKED
        .try_with(|p| p.try_borrow_mut().map(|mut p| std::mem::take(&mut *p)))
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    finish(&saved, parked)
}

/// Restores `saved`, then keeps only the parked windows that could not be restored in the
/// recovery file (deleting it when there are none).
fn finish(
    saved: &HashMap<WindowId, WINDOWPLACEMENT>,
    mut parked: HashMap<WindowId, Identity>,
) -> usize {
    // Fails quietly when borrowed (a panic inside `park`); nothing reads it after a restore.
    let _cleared = PARKED_FROM
        .try_with(|p| p.try_borrow_mut().map(|mut p| p.clear()))
        .is_ok();
    let (restored, failed) = restore(saved);
    parked.retain(|id, _| failed.contains(id));
    save(&records(&parked, saved));
    restored
}

/// Restores each window; returns how many were restored and the live ones that were not.
fn restore(saved: &HashMap<WindowId, WINDOWPLACEMENT>) -> (usize, Vec<WindowId>) {
    let mut restored = 0;
    let mut failed = Vec::new();
    for (&id, placement) in saved {
        let handle = hwnd(id);
        // SAFETY: validates the handle only.
        if !unsafe { IsWindow(Some(handle)) }.as_bool() {
            continue;
        }
        // SAFETY: reads window state only. SetWindowPlacement waits for the window's thread, so
        // hung windows are skipped rather than freezing ktwm.
        if unsafe { IsHungAppWindow(handle) }.as_bool() {
            eprintln!("ktwm: {id} is not responding; not restored");
            failed.push(id);
            continue;
        }
        match set_placement(handle, placement) {
            Ok(()) => restored += 1,
            Err(err) => {
                eprintln!("ktwm: could not restore {id}: {}", err.message());
                failed.push(id);
            }
        }
    }
    (restored, failed)
}

/// `SetWindowPlacement` with the recorded placement, shown with
/// [`SavedPlacement::restore_show`](crate::engine::SavedPlacement::restore_show) (never
/// activating, never a command Windows may swap for ktwm's own startup state), and applied a
/// second time when it moved the window to a monitor of another DPI. The app rescales itself on `WM_DPICHANGED` during the first call (a Notepad parked from a
/// 125% monitor via a 100% one came back 25% too wide); the second, at the new DPI already, sets
/// the recorded size exactly. Waits for the window's thread: check `IsHungAppWindow` first.
pub(super) fn set_placement(
    handle: HWND,
    placement: &WINDOWPLACEMENT,
) -> windows::core::Result<()> {
    let placement = &WINDOWPLACEMENT {
        showCmd: to_saved(placement).restore_show(),
        ..*placement
    };
    // SAFETY: reads window state only; a stale handle returns 0.
    let before = unsafe { GetDpiForWindow(handle) };
    // SAFETY: passes a fully initialized WINDOWPLACEMENT with `length` set.
    unsafe { SetWindowPlacement(handle, &raw const *placement) }?;
    // SAFETY: as above.
    if unsafe { GetDpiForWindow(handle) } != before {
        // SAFETY: as above.
        unsafe { SetWindowPlacement(handle, &raw const *placement) }?;
    }
    Ok(())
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

/// Focuses the desktop, so keys do not go to a window that was just parked.
pub fn focus_desktop() -> bool {
    // SAFETY: no arguments; returns the shell's desktop window or null.
    let shell = unsafe { GetShellWindow() };
    !shell.is_invalid() && focus(window_id(shell))
}
