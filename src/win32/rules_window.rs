//! The rules window (`docs/design/rules-window.md`): a square per workspace listing the apps its
//! rules send there, `+` to add an app and `×` to remove a rule, with every monitor dimmed behind
//! it. Each change is saved to the config file at once; when the window closes, ktwm reloads the
//! rules and moves the open windows of apps whose rule changed ([`WM_APP_RULES_CLOSED`]).
//!
//! The window and the dims are ktwm's own windows on the main thread. Their state lives here,
//! apart from the runtime, so painting and clicks never meet a busy runtime borrow; no borrow of
//! it is held across a Win32 call. The dims are `WS_EX_NOACTIVATE` layered windows that swallow
//! clicks; ktwm ignores its own windows, so none of them is ever tiled.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IDC_ARROW, LWA_ALPHA, LoadCursorW,
    MA_NOACTIVATE, PostMessageW, RegisterClassExW, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOZORDER, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
    WHEEL_DELTA, WM_APP, WM_CLOSE, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, PWSTR, w};

use super::monitors;
use crate::config;
use crate::engine::bar::scale;
use crate::engine::rules::edit::{self, Target};
use crate::engine::rules_window::{
    Content, Part, Picker, View, apps, hit, layout, max_scroll, size,
};
use crate::engine::{Rect, RuleId, Rules, Size};

mod icons;
mod paint;

use icons::Icons;
use paint::Frame;

/// Posted to ktwm's window when the rules window has closed: reload the rules and apply them.
/// `WM_APP + 1` to `+ 3` are taken (`app.rs`).
pub const WM_APP_RULES_CLOSED: u32 = WM_APP + 4;
/// Posted to ktwm's window to close the rules window: `Esc`, its `×`, a click on the dim. The
/// window is not destroyed from inside its own procedure.
pub const WM_APP_RULES_CLOSE: u32 = WM_APP + 5;

/// How dark the dim is: about 40% black.
const DIM_ALPHA: u8 = 102;
/// The window's outline, as `0x00BBGGRR`.
const BORDER: COLORREF = COLORREF(0x0050_5050);
/// App icons at 96 DPI.
const ICON_PX: i32 = 16;
/// Rows the app list moves per notch of the mouse wheel.
const WHEEL_ROWS: usize = 3;

/// What the runtime hands over to open the window.
pub struct Opening {
    /// The config file the window edits: the one ktwm reads.
    pub path: PathBuf,
    /// The work area and DPI of the monitor to open on.
    pub work_area: Rect,
    pub dpi: u32,
    /// Every monitor's bounds, each dimmed.
    pub screens: Vec<Rect>,
    /// The running apps the list offers: executable name and full path (for the icon).
    pub apps: Vec<(String, Option<String>)>,
}

struct Ui {
    main: HWND,
    panel: HWND,
    dims: Vec<HWND>,
    path: PathBuf,
    view: View,
    dpi: u32,
    /// The client size, from [`size`]: it changes with the rules.
    size: Size,
    /// The window on screen, which is all client area.
    frame: Rect,
    hover: Option<Part>,
    tracking: bool,
    /// The running apps' executables, for the list.
    running: Vec<String>,
    icons: Icons,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    /// The Open dialog is up: it is owned by the window, which must not be destroyed meanwhile.
    static BROWSING: Cell<bool> = const { Cell::new(false) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

/// Whether the window is open.
pub fn is_open() -> bool {
    UI.with_borrow(Option::is_some)
}

/// Whether the Open dialog is up; the window cannot close until it is dismissed.
pub fn is_browsing() -> bool {
    BROWSING.get()
}

/// Runs `f` on the window's state, if it is open; the borrow ends when `f` returns.
fn with_ui<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|ui| ui.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Opens the window, dimming every monitor. `main` is ktwm's hidden window.
pub fn open(main: HWND, opening: Opening) {
    if is_open() {
        return;
    }
    let Some(instance) = register() else {
        return;
    };
    let dims: Vec<HWND> = opening
        .screens
        .iter()
        .filter_map(|&screen| create_dim(instance, screen))
        .collect();
    let view = View {
        content: read(&opening.path).0,
        path: opening.path.display().to_string(),
        status: None,
        picker: None,
    };
    let size = size(&view, opening.dpi);
    let area = opening.work_area;
    let at = Rect::new(
        area.x + (area.w - size.w).max(0) / 2,
        area.y + (area.h - size.h).max(0) / 2,
        size.w,
        size.h,
    );
    // Owned by the dim of its monitor, so it always stays above the dims.
    let owner = opening
        .screens
        .iter()
        .zip(&dims)
        .find(|(screen, _)| screen.contains(Rect::new(at.x, at.y, 1, 1)))
        .map(|(_, &dim)| dim)
        .or_else(|| dims.first().copied());
    let Some(panel) = create_panel(instance, at, owner) else {
        dims.into_iter().for_each(destroy);
        return;
    };
    let icons = Icons::load(
        &opening.apps,
        u32::try_from(scale(ICON_PX, opening.dpi)).unwrap_or(16),
    );
    let ui = Ui {
        main,
        panel,
        dims,
        path: opening.path,
        view,
        dpi: opening.dpi,
        size,
        frame: at,
        hover: None,
        tracking: false,
        running: opening.apps.into_iter().map(|(exe, _)| exe).collect(),
        icons,
    };
    UI.with(|cell| *cell.borrow_mut() = Some(ui));
    eprintln!("ktwm: rules window opened");
    // SAFETY: ktwm's own window, just created; the return value is the old visibility.
    let _was_visible = unsafe { ShowWindow(panel, SW_SHOW) };
    // A hotkey or the tray menu just ran, so Windows lets ktwm take the foreground.
    // SAFETY: ktwm's own window.
    if !unsafe { SetForegroundWindow(panel) }.as_bool() {
        eprintln!("ktwm: Windows did not let the rules window take focus");
    }
}

/// Closes the window and the dims. With `notify`, tells ktwm's window to reload and apply the
/// rules ([`WM_APP_RULES_CLOSED`]); quitting does not, since windows are being restored.
pub fn close(notify: bool) {
    // Taken out first: destroying the windows sends them messages, which find no state.
    let Some(ui) = UI.with(|cell| cell.borrow_mut().take()) else {
        return;
    };
    destroy(ui.panel);
    for &dim in &ui.dims {
        destroy(dim);
    }
    eprintln!("ktwm: rules window closed");
    if notify {
        post(ui.main, WM_APP_RULES_CLOSED);
    }
}

/// The file's rules, or the error that keeps the window from editing it; and the text read.
fn read(path: &std::path::Path) -> (Content, String) {
    let text = match config::read(path) {
        Ok(text) => text,
        Err(e) => return (Content::Error(cannot_edit(&e)), String::new()),
    };
    if text.trim().is_empty() {
        return (Content::Rules(Rules::NONE), text);
    }
    match Rules::parse(&text) {
        Ok(rules) => (Content::Rules(rules), text),
        Err(e) => (Content::Error(cannot_edit(&e.to_string())), text),
    }
}

fn cannot_edit(error: &str) -> String {
    format!(
        "The config file has an error, so this window does not change it:\n\n{error}\n\n\
         Fix the file in a text editor (ktwm-cli config check shows what is wrong), then open this \
         window again."
    )
}

fn register() -> Option<HINSTANCE> {
    // SAFETY: no module name: the handle of ktwm's own executable.
    let module = unsafe { GetModuleHandleW(None) }
        .map_err(|e| eprintln!("ktwm: GetModuleHandleW failed: {}", e.message()))
        .ok()?;
    let instance = HINSTANCE::from(module);
    if REGISTERED.get() {
        return Some(instance);
    }
    // SAFETY: a system cursor; no instance needed.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    // SAFETY: a stock object, never deleted.
    let black = HBRUSH(unsafe { GetStockObject(BLACK_BRUSH) }.0);
    let classes = [
        WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(panel_proc),
            hInstance: instance,
            hCursor: cursor,
            lpszClassName: w!("ktwm-rules"),
            ..Default::default()
        },
        WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(dim_proc),
            hInstance: instance,
            hCursor: cursor,
            hbrBackground: black,
            lpszClassName: w!("ktwm-dim"),
            ..Default::default()
        },
    ];
    for class in &classes {
        // SAFETY: a fully initialized class with a 'static name and procedure.
        if unsafe { RegisterClassExW(class) } == 0 {
            eprintln!("ktwm: could not register the rules window's classes");
            return None;
        }
    }
    REGISTERED.set(true);
    Some(instance)
}

fn create_dim(instance: HINSTANCE, screen: Rect) -> Option<HWND> {
    let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    // SAFETY: the class registered above; static strings; shown below without activation.
    let dim = unsafe {
        CreateWindowExW(
            ex,
            w!("ktwm-dim"),
            w!("ktwm-dim"),
            WS_POPUP,
            screen.x,
            screen.y,
            screen.w,
            screen.h,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| eprintln!("ktwm: could not dim a monitor: {}", e.message()))
    .ok()?;
    // SAFETY: ktwm's own layered window.
    if let Err(e) = unsafe { SetLayeredWindowAttributes(dim, COLORREF(0), DIM_ALPHA, LWA_ALPHA) } {
        eprintln!("ktwm: could not dim a monitor: {}", e.message());
    }
    // SAFETY: ktwm's own window; the return value is the old visibility.
    let _was_visible = unsafe { ShowWindow(dim, SW_SHOWNOACTIVATE) };
    Some(dim)
}

fn create_panel(instance: HINSTANCE, at: Rect, owner: Option<HWND>) -> Option<HWND> {
    // SAFETY: the class registered above; static strings; shown by `open`.
    let panel = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("ktwm-rules"),
            w!("ktwm app rules"),
            WS_POPUP,
            at.x,
            at.y,
            at.w,
            at.h,
            owner,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| eprintln!("ktwm: could not open the rules window: {}", e.message()))
    .ok()?;
    let corners = DWMWCP_ROUND;
    let border = BORDER;
    // SAFETY: each call reads one 4-byte value from a live local of the size passed. Older
    // Windows refuses the attributes; the window is then square without an outline.
    let _refused_by_older_windows = unsafe {
        [
            DwmSetWindowAttribute(
                panel,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            ),
            DwmSetWindowAttribute(
                panel,
                DWMWA_BORDER_COLOR,
                (&raw const border).cast(),
                size_of_val(&border) as u32,
            ),
        ]
    };
    Some(panel)
}

fn destroy(hwnd: HWND) {
    // SAFETY: ktwm's own window, destroyed once on the thread that created it.
    if let Err(err) = unsafe { DestroyWindow(hwnd) } {
        eprintln!("ktwm: could not destroy a rules window: {}", err.message());
    }
}

fn post(window: HWND, msg: u32) {
    // SAFETY: posts a message to ktwm's own window.
    if let Err(err) = unsafe { PostMessageW(Some(window), msg, WPARAM(0), LPARAM(0)) } {
        eprintln!("ktwm: could not post {msg:#x}: {}", err.message());
    }
}

/// Asks ktwm's window to close the rules window, from inside one of its windows.
fn request_close() {
    if let Some(main) = with_ui(|ui| ui.main) {
        post(main, WM_APP_RULES_CLOSE);
    }
}

fn invalidate(hwnd: HWND) {
    // SAFETY: ktwm's own window; marks the whole client area for the next WM_PAINT.
    let _queued = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

/// Moves and sizes ktwm's own window, without activating it.
fn set_frame(hwnd: HWND, at: Rect) {
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: ktwm's own window; plain values.
    if unsafe { SetWindowPos(hwnd, None, at.x, at.y, at.w, at.h, flags) }.is_err() {
        eprintln!("ktwm: rules window: SetWindowPos failed");
    }
}

/// Gives the window the size its rules need after a change ([`size`]: the remote workspace's and
/// never tile's rows grow and shrink with their apps). Its top stays put, unless that would push
/// its bottom past its monitor's work area.
fn fit() {
    let Some((panel, frame, wanted)) = with_ui(|ui| (ui.panel, ui.frame, size(&ui.view, ui.dpi)))
    else {
        return;
    };
    if (frame.w, frame.h) == (wanted.w, wanted.h) {
        return;
    }
    let area = monitors::monitors()
        .into_iter()
        .map(|m| m.work_area)
        .find(|a| a.contains(Rect::new(frame.x, frame.y, 1, 1)));
    let y = area.map_or(frame.y, |a| frame.y.min(a.bottom() - wanted.h).max(a.y));
    let at = Rect::new(frame.x, y, wanted.w, wanted.h);
    with_ui(|ui| {
        ui.size = wanted;
        ui.frame = at;
    });
    set_frame(panel, at);
}

/// Repaints the window after a change to its state.
fn redraw() {
    if let Some(panel) = with_ui(|ui| ui.panel) {
        invalidate(panel);
    }
}

unsafe extern "system" fn dim_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // A click on the dimmed screen closes the window, and reaches nothing else.
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            if !is_browsing() {
                request_close();
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // SAFETY: the default procedure for messages the dim does not handle.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn panel_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let (x, y) = point(lparam);
    match msg {
        WM_PAINT => {
            let frame = with_ui(|ui| Frame {
                elements: layout(&ui.view, ui.size, ui.dpi),
                hover: ui.hover.clone(),
                dpi: ui.dpi,
                icons: ui.icons.set(),
            });
            match frame {
                Some(frame) => paint::paint(hwnd, &frame),
                // SAFETY: no state (closing): let the default procedure validate the window.
                None => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
            }
        }
        // paint() fills every pixel.
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => hover(hwnd, x, y),
        WM_MOUSELEAVE => {
            let changed = with_ui(|ui| {
                ui.tracking = false;
                ui.hover.take().is_some()
            });
            if changed == Some(true) {
                invalidate(hwnd);
            }
        }
        WM_LBUTTONUP => click(x, y),
        WM_MOUSEWHEEL => {
            let delta = i32::from(((wparam.0 >> 16) & 0xFFFF) as u16 as i16);
            scroll(delta);
        }
        WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => escape(),
        // Alt+F4.
        WM_CLOSE => {
            if !is_browsing() {
                request_close();
            }
        }
        WM_DPICHANGED => {
            let dpi = u32::from((wparam.0 & 0xFFFF) as u16);
            // SAFETY: Windows passes the suggested window rect in lParam with WM_DPICHANGED.
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            // Windows suggests where; the size is the one the rules need at the new DPI.
            let at = with_ui(|ui| {
                ui.dpi = dpi;
                ui.size = size(&ui.view, dpi);
                ui.frame = Rect::new(suggested.left, suggested.top, ui.size.w, ui.size.h);
                ui.frame
            });
            if let Some(at) = at {
                set_frame(hwnd, at);
            }
            invalidate(hwnd);
        }
        _ => {
            // SAFETY: the default procedure for messages the window does not handle.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
    }
    LRESULT(0)
}

/// The client point in a mouse message's lParam.
fn point(lparam: LPARAM) -> (i32, i32) {
    let x = i32::from((lparam.0 & 0xFFFF) as u16 as i16);
    let y = i32::from(((lparam.0 >> 16) & 0xFFFF) as u16 as i16);
    (x, y)
}

/// Highlights the clickable part under the pointer.
fn hover(hwnd: HWND, x: i32, y: i32) {
    let Some((changed, track)) = with_ui(|ui| {
        let elements = layout(&ui.view, ui.size, ui.dpi);
        let now = hit(&elements, x, y).map(|e| e.part.clone());
        let changed = now != ui.hover;
        ui.hover = now;
        let track = !ui.tracking;
        ui.tracking = true;
        (changed, track)
    }) else {
        return;
    };
    if track {
        let mut event = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: a fully initialized structure for ktwm's own window.
        if unsafe { TrackMouseEvent(&raw mut event) }.is_err() {
            with_ui(|ui| ui.tracking = false);
        }
    }
    if changed {
        invalidate(hwnd);
    }
}

/// What a click does.
fn click(x: i32, y: i32) {
    let Some(part) = with_ui(|ui| {
        let elements = layout(&ui.view, ui.size, ui.dpi);
        hit(&elements, x, y).map(|e| e.part.clone())
    })
    .flatten() else {
        return;
    };
    match part {
        Part::Close => request_close(),
        Part::Add(target) => open_picker(target),
        Part::Back => {
            with_ui(|ui| ui.view.picker = None);
            redraw();
        }
        Part::App { exe, .. } => {
            let target = with_ui(|ui| ui.view.picker.as_ref().map(|p| p.target)).flatten();
            if let Some(target) = target {
                add(&exe, target);
            }
        }
        Part::Browse => browse(),
        Part::Remove(rule) => remove(rule),
        _ => {}
    }
}

fn escape() {
    if is_browsing() {
        return;
    }
    let had_picker = with_ui(|ui| ui.view.picker.take().is_some());
    match had_picker {
        Some(true) => redraw(),
        Some(false) => request_close(),
        None => {}
    }
}

fn scroll(delta: i32) {
    with_ui(|ui| {
        let (size, dpi) = (ui.size, ui.dpi);
        if let Some(picker) = ui.view.picker.as_mut() {
            let notches =
                usize::try_from((delta.abs() / i32::from(WHEEL_DELTA as u16)).max(1)).unwrap_or(1);
            let rows = notches * WHEEL_ROWS;
            picker.scroll = if delta > 0 {
                picker.scroll.saturating_sub(rows)
            } else {
                (picker.scroll + rows).min(max_scroll(picker, size, dpi))
            };
        }
    });
    redraw();
}

fn open_picker(target: Target) {
    with_ui(|ui| {
        let rules = match &ui.view.content {
            Content::Rules(rules) => rules.clone(),
            Content::Error(_) => return,
        };
        let (list, store_left_out) = apps(ui.running.iter().map(String::as_str), &rules);
        ui.view.picker = Some(Picker {
            target,
            apps: list,
            store_left_out,
            scroll: 0,
        });
        ui.hover = None;
    });
    redraw();
}

/// Where a target sends an app, for the status line.
fn destination(target: Target) -> String {
    match target {
        Target::Workspace(w) if w.is_remote() => "goes to the remote workspace".into(),
        Target::Workspace(w) => format!("goes to workspace {w}"),
        Target::Float => "never tiles".into(),
    }
}

fn add(exe: &str, target: Target) {
    let done = format!("Saved: {exe} {}", destination(target));
    change(|text| edit::add(text, exe, target), done);
}

fn remove(rule: RuleId) {
    let shown = with_ui(|ui| match &ui.view.content {
        Content::Rules(rules) => rules
            .iter()
            .find(|(id, _)| *id == rule)
            .map(|(_, r)| r.clone()),
        Content::Error(_) => None,
    })
    .flatten();
    let Some(shown) = shown else {
        return;
    };
    let done = format!("Saved: removed the rule for {}", shown.exe);
    change(|text| edit::remove(text, rule, &shown), done);
}

/// Applies an edit to the file as it is now, saves it if it changed, and shows the result. A file changed by
/// hand since the window opened is read again first, so that change is kept.
fn change(edit: impl FnOnce(&str) -> Result<String, String>, done: String) {
    let Some(path) = with_ui(|ui| ui.path.clone()) else {
        return;
    };
    // An edit that changes nothing (an app added where it already goes) leaves the file alone.
    let result = config::read(&path).and_then(|old| {
        let new = edit(&old)?;
        if new == old {
            Ok(())
        } else {
            config::save(&path, &new)
        }
    });
    match &result {
        Ok(()) => eprintln!("ktwm: rules window: {}", done.trim_start_matches("Saved: ")),
        Err(e) => eprintln!("ktwm: rules window: {e}"),
    }
    let (content, _) = read(&path);
    with_ui(|ui| {
        ui.view.content = content;
        ui.view.picker = None;
        ui.hover = None;
        ui.view.status = Some(match result {
            Ok(()) => done,
            Err(e) => format!("Not saved: {e}"),
        });
    });
    fit();
    redraw();
}

/// "Browse for an app…": the Open dialog, for an app that is not running. Only the file name is
/// kept. The dialog runs a modal loop, so it opens here, with no borrow held.
fn browse() {
    let Some((panel, target)) = with_ui(|ui| (ui.panel, ui.view.picker.as_ref().map(|p| p.target)))
    else {
        return;
    };
    let Some(target) = target else {
        return;
    };
    let mut file = [0u16; 1024];
    let filter: Vec<u16> = "Programs (*.exe)\0*.exe\0\0".encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: panel,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: w!("Choose an app for the rule"),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY,
        ..Default::default()
    };
    BROWSING.set(true);
    // SAFETY: the structure points at live locals (`file`, `filter`) for the whole call, which
    // returns only once the dialog is dismissed.
    let chosen = unsafe { GetOpenFileNameW(&raw mut dialog) }.as_bool();
    BROWSING.set(false);
    if !chosen {
        return;
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    let path = String::from_utf16_lossy(&file[..len]);
    let Some(exe) = path
        .rsplit('\\')
        .next()
        .filter(|e| !e.is_empty())
        .map(str::to_owned)
    else {
        return;
    };
    with_ui(|ui| ui.icons.add(&exe, &path));
    add(&exe, target);
}
