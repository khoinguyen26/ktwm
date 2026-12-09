//! The workspace bars: one ktwm-owned window per monitor across the top of its work area,
//! listing the shown workspace and those that hold windows (`docs/design/bar.md`). The engine
//! decides what goes where (`engine::bar`); this module creates, moves and paints the windows.
//!
//! A bar is a `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` popup: no taskbar button, not in `Alt+Tab`,
//! never takes focus, not topmost. ktwm's classification ignores it (tool window, own process),
//! and the WinEvent hooks skip ktwm's own process, so it never enters the layout.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    EndPaint, FW_SEMIBOLD, FillRect, HDC, HGDIOBJ, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IDC_ARROW, LoadCursorW,
    MA_NOACTIVATE, RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow, WM_DPICHANGED, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCDESTROY,
    WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use super::{set_timer, timer};
use crate::engine::bar::{cells, scale};
use crate::engine::{Label, MonitorId, Rect, Size};

/// Colours as `0x00BBGGRR`: a dark strip, grey numbers, the shown workspace white on blue.
const BACKGROUND: COLORREF = COLORREF(0x0020_2020);
const TEXT: COLORREF = COLORREF(0x00A0_A0A0);
const SHOWN_BACKGROUND: COLORREF = COLORREF(0x00B1_6300);
const SHOWN_TEXT: COLORREF = COLORREF(0x00FF_FFFF);
/// Label text height at 96 DPI (9 pt).
const FONT_PX: i32 = 12;

/// What a bar draws: each label and its cell (relative to the bar), and the DPI for the font.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Content {
    cells: Vec<(Rect, Label)>,
    dpi: u32,
}

thread_local! {
    /// Each bar's content by `HWND` value, read by the paint handler. Kept apart from the
    /// runtime so a paint can never meet a busy runtime borrow.
    static CONTENT: RefCell<HashMap<isize, Content>> = RefCell::new(HashMap::new());
    /// ktwm's hidden window: a bar whose DPI changes asks it for a re-scan.
    static MAIN: Cell<isize> = const { Cell::new(0) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

struct Bar {
    hwnd: HWND,
    rect: Rect,
    dpi: u32,
    visible: bool,
}

/// The bars, one per monitor. Dropping it destroys them.
pub struct Bars {
    bars: HashMap<MonitorId, Bar>,
}

impl Bars {
    /// No bars yet; [`Bars::sync`] creates them. `main` is ktwm's hidden window.
    pub fn new(main: HWND) -> Self {
        MAIN.with(|m| m.set(main.0 as isize));
        Self {
            bars: HashMap::new(),
        }
    }

    /// Makes the bars match `wanted` (`(monitor, bar rect, DPI)`): creates missing ones,
    /// destroys those of monitors that went away, and moves and shows the rest.
    pub fn sync(&mut self, wanted: &[(MonitorId, Rect, u32)]) {
        let gone: Vec<MonitorId> = self
            .bars
            .keys()
            .filter(|id| !wanted.iter().any(|(w, ..)| w == *id))
            .copied()
            .collect();
        for id in gone {
            if let Some(bar) = self.bars.remove(&id) {
                destroy(bar.hwnd);
            }
        }
        for &(id, rect, dpi) in wanted {
            if !rect.is_visible() {
                if let Some(bar) = self.bars.remove(&id) {
                    destroy(bar.hwnd);
                }
                continue;
            }
            match self.bars.get_mut(&id) {
                Some(bar) => {
                    if bar.rect != rect || !bar.visible {
                        position(bar.hwnd, rect);
                    }
                    if bar.dpi != dpi || bar.rect != rect {
                        invalidate(bar.hwnd);
                    }
                    bar.rect = rect;
                    bar.dpi = dpi;
                    bar.visible = true;
                }
                None => {
                    let Some(hwnd) = create() else {
                        continue;
                    };
                    position(hwnd, rect);
                    self.bars.insert(
                        id,
                        Bar {
                            hwnd,
                            rect,
                            dpi,
                            visible: true,
                        },
                    );
                }
            }
        }
    }

    /// Shows `labels` on `monitor`'s bar, starting `inset` pixels from its left edge. Repaints
    /// only when something changed.
    pub fn set_labels(&mut self, monitor: MonitorId, labels: &[Label], inset: i32) {
        let Some(bar) = self.bars.get(&monitor) else {
            return;
        };
        let size = Size::new(bar.rect.w, bar.rect.h);
        let content = Content {
            cells: cells(size, labels.len(), inset)
                .into_iter()
                .zip(labels.iter().copied())
                .collect(),
            dpi: bar.dpi,
        };
        let key = bar.hwnd.0 as isize;
        let changed = CONTENT.with(|c| {
            let mut map = c.borrow_mut();
            if map.get(&key) == Some(&content) {
                false
            } else {
                map.insert(key, content);
                true
            }
        });
        if changed {
            invalidate(bar.hwnd);
        }
    }

    /// Hides every bar (pause); the next [`Bars::sync`] shows them again.
    pub fn hide(&mut self) {
        for bar in self.bars.values_mut() {
            // SAFETY: ktwm's own window on this thread; the return value is the old visibility.
            let _was_visible = unsafe { ShowWindow(bar.hwnd, SW_HIDE) };
            bar.visible = false;
        }
    }
}

impl Drop for Bars {
    fn drop(&mut self) {
        for (_, bar) in self.bars.drain() {
            destroy(bar.hwnd);
        }
    }
}

fn register() -> Option<HINSTANCE> {
    // SAFETY: no module name: the handle of ktwm's own executable.
    let module = unsafe { GetModuleHandleW(None) }
        .map_err(|e| eprintln!("ktwm: GetModuleHandleW failed: {}", e.message()))
        .ok()?;
    let instance = HINSTANCE::from(module);
    if REGISTERED.with(Cell::get) {
        return Some(instance);
    }
    // SAFETY: a system cursor; no instance needed.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(bar_proc),
        hInstance: instance,
        hCursor: cursor,
        lpszClassName: w!("ktwm-bar"),
        ..Default::default()
    };
    // SAFETY: a fully initialized class with a 'static name and procedure.
    if unsafe { RegisterClassExW(&raw const class) } == 0 {
        eprintln!("ktwm: could not register the bar window class");
        return None;
    }
    REGISTERED.with(|r| r.set(true));
    Some(instance)
}

fn create() -> Option<HWND> {
    let instance = register()?;
    // SAFETY: the class registered above; static strings; shown later without activation.
    let created = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ktwm-bar"),
            w!("ktwm-bar"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    };
    created
        .map_err(|e| eprintln!("ktwm: could not create a bar: {}", e.message()))
        .ok()
}

/// Moves a bar to `rect` and shows it without activating it or changing its Z-order.
fn position(hwnd: HWND, rect: Rect) {
    let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW;
    // SAFETY: ktwm's own window on this thread, so the call cannot wait on another app.
    if let Err(err) = unsafe { SetWindowPos(hwnd, None, rect.x, rect.y, rect.w, rect.h, flags) } {
        eprintln!("ktwm: could not place a bar: {}", err.message());
    }
}

fn invalidate(hwnd: HWND) {
    // SAFETY: ktwm's own window; marks the whole client area for the next WM_PAINT.
    let _queued = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

fn destroy(hwnd: HWND) {
    // SAFETY: ktwm's own window, destroyed once on the thread that created it.
    if let Err(err) = unsafe { DestroyWindow(hwnd) } {
        eprintln!("ktwm: could not destroy a bar: {}", err.message());
    }
}

unsafe extern "system" fn bar_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => paint(hwnd),
        // paint() fills every pixel.
        WM_ERASEBKGND => return LRESULT(1),
        // Clicks never take focus from the user's window.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => {
            // The monitor's scale changed: re-read monitors, which resizes and repaints the bars.
            let main = MAIN.with(Cell::get);
            if main != 0 {
                set_timer(HWND(main as *mut _), timer::DISPLAY, timer::DISPLAY_MS);
            }
        }
        WM_NCDESTROY => {
            CONTENT.with(|c| c.borrow_mut().remove(&(hwnd.0 as isize)));
            // SAFETY: the default procedure finishes the destruction.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        _ => {
            // SAFETY: the default procedure for messages the bar does not handle.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
    }
    LRESULT(0)
}

fn paint(hwnd: HWND) {
    // Copied out first: no borrow is held across the GDI calls below.
    let content = CONTENT.with(|c| c.borrow().get(&(hwnd.0 as isize)).cloned());
    let content = content.unwrap_or_default();
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: `ps` is filled in for this window; EndPaint below releases it.
    let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
    if !hdc.is_invalid() {
        let mut client = RECT::default();
        // SAFETY: writes one RECT; on failure it stays empty and nothing is drawn.
        if unsafe { GetClientRect(hwnd, &raw mut client) }.is_ok() {
            draw(hdc, client, &content);
        }
    }
    // SAFETY: pairs with the BeginPaint above.
    let _ended = unsafe { EndPaint(hwnd, &raw const ps) };
}

fn draw(hdc: HDC, client: RECT, content: &Content) {
    fill(hdc, client, BACKGROUND);
    // SAFETY: a font from constant parameters; deleted below after being deselected.
    let font = unsafe {
        CreateFontW(
            -scale(FONT_PX, content.dpi),
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    };
    // SAFETY: `hdc` is the paint DC; the previous font is put back before the DC is released.
    let previous = unsafe { SelectObject(hdc, font.into()) };
    // SAFETY: plain state changes on the paint DC.
    unsafe {
        SetBkMode(hdc, TRANSPARENT);
    }
    for (cell, label) in &content.cells {
        let mut r = RECT {
            left: cell.x,
            top: cell.y,
            right: cell.right(),
            bottom: cell.bottom(),
        };
        let color = if label.shown {
            fill(hdc, r, SHOWN_BACKGROUND);
            SHOWN_TEXT
        } else {
            TEXT
        };
        let mut text: Vec<u16> = label.workspace.to_string().encode_utf16().collect();
        // SAFETY: draws into the paint DC; `text` and `r` are live locals.
        unsafe {
            SetTextColor(hdc, color);
            DrawTextW(
                hdc,
                &mut text,
                &raw mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
    }
    // SAFETY: restores the DC's font, then deletes ours, which is no longer selected.
    unsafe {
        SelectObject(hdc, previous);
        let _deleted = DeleteObject(HGDIOBJ::from(font));
    }
}

fn fill(hdc: HDC, r: RECT, color: COLORREF) {
    // SAFETY: a brush used once and deleted; `r` is a live local.
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(hdc, &raw const r, brush);
        let _deleted = DeleteObject(brush.into());
    }
}
