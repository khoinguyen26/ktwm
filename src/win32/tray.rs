//! The notification-area (tray) icon and its menu (`docs/design/tray.md` › The tray icon). The
//! icon belongs to ktwm's hidden window; Explorer reports clicks with [`WM_APP_TRAY`]. Without an
//! icon resource in the executable (`build.rs`) or a taskbar, there is no icon, and ktwm runs on.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, DestroyIcon, DestroyMenu, HICON,
    IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_SEPARATOR, MF_STRING, MSGFLT_ALLOW, PostMessageW,
    RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CONTEXTMENU, WM_NULL,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::engine::Command;
use crate::engine::tray::{MenuItem, menu, tooltip};

/// Explorer reports clicks on the icon with this message to ktwm's window.
pub const WM_APP_TRAY: u32 = WM_APP + 3;

/// The icon's id among ktwm's window's icons (Windows ties a GUID to the executable's path, so
/// ktwm uses the window and this id instead).
const ICON_ID: u32 = 1;
/// The executables' icon resource, which `build.rs` compiles in.
const ICON_RESOURCE: usize = 1;
/// Enter or Space on the focused icon (`shellapi.h`: `NIN_SELECT | NINF_KEY`).
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

thread_local! {
    /// The icon handle shown, destroyed when replaced or removed.
    static ICON: Cell<Option<HICON>> = const { Cell::new(None) };
    /// Explorer's `TaskbarCreated` message, 0 until registered.
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Registers the message Explorer broadcasts when the taskbar is created (Explorer started or
/// restarted), and lets it and the icon's clicks through to `window` even when ktwm runs
/// elevated (Explorer does not).
pub fn init(window: HWND) {
    // SAFETY: a static string; returns 0 on failure.
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    TASKBAR_CREATED.set(created);
    for msg in [created, WM_APP_TRAY].into_iter().filter(|&m| m != 0) {
        // SAFETY: ktwm's own window; no out-structure.
        if let Err(err) = unsafe { ChangeWindowMessageFilterEx(window, msg, MSGFLT_ALLOW, None) } {
            eprintln!(
                "ktwm: could not allow tray message {msg:#x}: {}",
                err.message()
            );
        }
    }
}

/// Whether `msg` is Explorer's `TaskbarCreated`: the icon must be added again.
pub fn is_taskbar_created(msg: u32) -> bool {
    let created = TASKBAR_CREATED.get();
    created != 0 && msg == created
}

/// Adds the icon, or updates it if it is there already (Explorer also sends `TaskbarCreated`
/// when only the taskbar's scale changed). Reloads the image at the size for `window`'s DPI.
pub fn add(window: HWND, paused: bool) {
    let Some(icon) = load_icon(window) else {
        eprintln!("ktwm: no tray icon: the executable has no icon resource");
        return;
    };
    let mut data = data(
        window,
        NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
        paused,
    );
    data.uCallbackMessage = WM_APP_TRAY;
    data.hIcon = icon;
    if !notify(NIM_ADD, &data) && !notify(NIM_MODIFY, &data) {
        // No taskbar yet (ktwm started before Explorer at sign-in): TaskbarCreated adds it.
        eprintln!("ktwm: no taskbar yet; the tray icon appears when it starts");
        // SAFETY: the icon loaded above, never handed to Windows.
        let _gone = unsafe { DestroyIcon(icon) }.is_err();
        return;
    }
    if let Some(old) = ICON.replace(Some(icon)) {
        // SAFETY: the previous icon, which Explorer no longer uses.
        let _gone = unsafe { DestroyIcon(old) }.is_err();
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    if !notify(NIM_SETVERSION, &data) {
        eprintln!("ktwm: the tray icon did not accept version 4");
    }
}

/// Shows whether ktwm is paused in the tooltip.
pub fn set_paused(window: HWND, paused: bool) {
    if ICON.get().is_some() {
        let _missing = !notify(NIM_MODIFY, &data(window, NIF_TIP | NIF_SHOWTIP, paused));
    }
}

/// Removes the icon (at exit, also after a panic).
pub fn remove(window: HWND) {
    if let Some(icon) = ICON.take() {
        let _missing = !notify(NIM_DELETE, &data(window, NOTIFY_ICON_DATA_FLAGS(0), false));
        // SAFETY: the icon shown until now; Explorer dropped it with NIM_DELETE.
        let _gone = unsafe { DestroyIcon(icon) }.is_err();
    }
}

/// Where to open the menu for a [`WM_APP_TRAY`] message: a right click (or the menu key), a
/// left click, or Enter/Space on the focused icon. Other events (mouse moves, button downs) ask
/// for nothing.
pub fn menu_requested(wparam: WPARAM, lparam: LPARAM) -> Option<(i32, i32)> {
    // NOTIFYICON_VERSION_4: the event in the low word of lParam, the anchor point in wParam.
    let event = (lparam.0 as u32) & 0xFFFF;
    let x = i32::from((wparam.0 & 0xFFFF) as u16 as i16);
    let y = i32::from(((wparam.0 >> 16) & 0xFFFF) as u16 as i16);
    matches!(event, WM_CONTEXTMENU | NIN_SELECT | NIN_KEYSELECT).then_some((x, y))
}

/// Opens the menu at (`x`, `y`) and returns the command chosen, if any. Runs a modal loop that
/// dispatches ktwm's messages: call it only from the window procedure, outside any borrow.
pub fn show_menu(window: HWND, x: i32, y: i32, paused: bool) -> Option<Command> {
    let items = menu(paused);
    // SAFETY: creates an empty menu, destroyed below.
    let popup = unsafe { CreatePopupMenu() }.ok()?;
    for (id, item) in (1..).zip(&items) {
        let appended = match item {
            MenuItem::Command { label, .. } => {
                let label = HSTRING::from(label.as_str());
                // SAFETY: the menu above; Windows copies the string.
                unsafe { AppendMenuW(popup, MF_STRING, id, &label) }
            }
            // SAFETY: the menu above; a separator has no text.
            MenuItem::Separator => unsafe { AppendMenuW(popup, MF_SEPARATOR, 0, PCWSTR::null()) },
        };
        if let Err(err) = appended {
            eprintln!("ktwm: could not build the tray menu: {}", err.message());
        }
    }
    // A notification icon's menu only closes on a click elsewhere when its window is in the
    // foreground (TrackPopupMenu docs); Explorer lets the icon's owner take it after a click.
    // SAFETY: ktwm's own window.
    let _refused = !unsafe { SetForegroundWindow(window) }.as_bool();
    let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
    // SAFETY: the menu and window above; with TPM_RETURNCMD the result is the chosen id, or 0.
    let chosen = unsafe { TrackPopupMenuEx(popup, flags.0, x, y, window, None) }.0;
    // The docs' companion step: a message to the window, so the next menu opens properly.
    // SAFETY: posts to ktwm's own window.
    let _queued = unsafe { PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0)) }.is_ok();
    // SAFETY: the menu created above, no longer shown.
    let _gone = unsafe { DestroyMenu(popup) }.is_err();
    let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
    match items.get(index)? {
        MenuItem::Command { command, .. } => Some(*command),
        MenuItem::Separator => None,
    }
}

/// The icon at the small-icon size for `window`'s DPI, from the executable's icon resource.
fn load_icon(window: HWND) -> Option<HICON> {
    // SAFETY: ktwm's own window; returns 0 for an invalid one.
    let dpi = match unsafe { GetDpiForWindow(window) } {
        0 => 96,
        dpi => dpi,
    };
    // SAFETY: a plain metric query.
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
    // SAFETY: no module name: ktwm's own executable.
    let module = unsafe { GetModuleHandleW(None) }.ok()?;
    // An integer resource id passed as a pointer (MAKEINTRESOURCE).
    let name = PCWSTR(ICON_RESOURCE as *const u16);
    // SAFETY: ktwm's own module and a resource id; fails if the resource is missing.
    let image = unsafe {
        LoadImageW(
            Some(module.into()),
            name,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    };
    image.ok().map(|handle| HICON(handle.0))
}

/// The icon's identity, with `flags` naming the fields given, and the tooltip for `paused`.
fn data(window: HWND, flags: NOTIFY_ICON_DATA_FLAGS, paused: bool) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON_ID,
        uFlags: flags,
        ..Default::default()
    };
    let tip: Vec<u16> = tooltip(paused).encode_utf16().collect();
    let len = tip.len().min(data.szTip.len() - 1);
    data.szTip[..len].copy_from_slice(&tip[..len]);
    data
}

/// Sends `message` to Explorer; whether it succeeded.
fn notify(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: a fully initialized structure with its size set.
    unsafe { Shell_NotifyIconW(message, data) }.as_bool()
}
