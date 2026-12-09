//! WinEvent hooks: the callback only records which windows changed and (re)starts the debounce
//! timer; the runtime processes them when the timer fires. Out-of-context callbacks arrive
//! through ktwm's own message loop, on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    EVENT_SYSTEM_MOVESIZEEND, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

use super::{set_timer, timer, window_id};
use crate::engine::WindowId;

/// Windows whose state changed since the runtime last looked.
#[derive(Debug, Default)]
pub struct Pending {
    /// `true` for a show, hide, destroy, (un)cloak, minimize or restore; `false` when only its
    /// location changed (maximize and restore show up only as location changes). Location-only
    /// changes matter just for windows the model already knows.
    pub windows: HashMap<WindowId, bool>,
    /// The user finished dragging or resizing a window: snap tiles back.
    pub user_moved: bool,
    /// Another window became the foreground window (a click, `Alt+Tab`, the taskbar): if it is
    /// parked, its workspace is shown.
    pub foreground: bool,
}

thread_local! {
    static PENDING: RefCell<Pending> = RefCell::new(Pending::default());
    /// ktwm's hidden window, which owns the debounce timer.
    static TARGET: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
}

/// Installed hooks; dropping this removes them.
pub struct Hooks(Vec<HWINEVENTHOOK>);

impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in &self.0 {
            // SAFETY: a hook returned by SetWinEventHook, removed once.
            if !unsafe { UnhookWinEvent(*hook) }.as_bool() {
                eprintln!("ktwm: UnhookWinEvent failed");
            }
        }
    }
}

/// Hooks window events system-wide (other processes only); the debounce timer goes to `target`.
pub fn install(target: HWND) -> Result<Hooks, String> {
    TARGET.with(|t| t.set(target.0));
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_UNCLOAKED),
    ];
    let mut hooks = Hooks(Vec::new());
    for (min, max) in ranges {
        // SAFETY: an out-of-context hook with a `'static` callback; it is called on this thread
        // from the message loop, and removed when `hooks` drops.
        let hook = unsafe {
            SetWinEventHook(
                min,
                max,
                None,
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if hook.is_invalid() {
            return Err(format!("SetWinEventHook {min:#x}..{max:#x} failed"));
        }
        hooks.0.push(hook);
    }
    Ok(hooks)
}

/// Everything recorded since the last call.
pub fn take_pending() -> Pending {
    PENDING.with(|p| {
        p.try_borrow_mut()
            .map(|mut p| std::mem::take(&mut *p))
            .unwrap_or_default()
    })
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
        return;
    }
    let significant = match event {
        EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_LOCATIONCHANGE => false,
        EVENT_OBJECT_SHOW
        | EVENT_OBJECT_HIDE
        | EVENT_OBJECT_DESTROY
        | EVENT_OBJECT_CLOAKED
        | EVENT_OBJECT_UNCLOAKED
        | EVENT_SYSTEM_MINIMIZESTART
        | EVENT_SYSTEM_MINIMIZEEND
        | EVENT_SYSTEM_MOVESIZEEND => true,
        _ => return,
    };
    let queued = PENDING.with(|p| {
        let Ok(mut p) = p.try_borrow_mut() else {
            return false;
        };
        if event == EVENT_SYSTEM_FOREGROUND {
            p.foreground = true;
        } else {
            *p.windows.entry(window_id(hwnd)).or_insert(false) |= significant;
            p.user_moved |= event == EVENT_SYSTEM_MOVESIZEEND;
        }
        true
    });
    let target = TARGET.with(Cell::get);
    if queued && !target.is_null() {
        set_timer(HWND(target), timer::DEBOUNCE, timer::DEBOUNCE_MS);
    }
}
