//! The workspace bars: one ktwm-owned window per monitor across the top of its work area, with
//! rounded corners and a grey outline, listing the shown workspace and those that hold windows (`docs/design/bar.md`). The engine
//! decides what goes where (`engine::bar`); this module creates, moves and paints the windows.
//!
//! A bar is a `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` popup: no taskbar button, not in `Alt+Tab`,
//! never takes focus, not topmost. ktwm's classification ignores it (tool window, own process),
//! and the WinEvent hooks skip ktwm's own process, so it never enters the layout.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    EndPaint, FW_SEMIBOLD, FillRect, GetStockObject, HDC, HGDIOBJ, InvalidateRect, NULL_PEN,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, RoundRect, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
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
use crate::engine::bar::{place, scale};
use crate::engine::{Label, MonitorId, Rect};

/// Colours as `0x00BBGGRR`: a dark bar with a grey line along its bottom, grey numbers, and the
/// shown workspace white on a lighter grey block.
const BACKGROUND: COLORREF = COLORREF(0x0020_2020);
const BOTTOM_LINE: COLORREF = COLORREF(0x0050_5050);
const TEXT: COLORREF = COLORREF(0x00A0_A0A0);
const SHOWN_BACKGROUND: COLORREF = COLORREF(0x0048_4848);
const SHOWN_TEXT: COLORREF = COLORREF(0x00FF_FFFF);
/// Label text height at 96 DPI (9 pt).
const FONT_PX: i32 = 12;
/// Space around the shown workspace's block inside its cell, at 96 DPI.
const SHOWN_INSET: i32 = 3;
/// Corner diameter of the shown workspace's block, at 96 DPI.
const SHOWN_CORNER: i32 = 6;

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
    /// Where the bar belongs: the top of the work area, edge to edge.
    strip: Rect,
    dpi: u32,
    /// Where the window is now.
    rect: Rect,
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

    /// Makes the bars match `wanted` (`(monitor, strip, DPI)`): creates missing ones and
    /// destroys those of monitors that went away. [`Bars::set_labels`] then sizes, places and
    /// shows each one.
    pub fn sync(&mut self, wanted: &[(MonitorId, Rect, u32)]) {
        let gone: Vec<MonitorId> = self
            .bars
            .keys()
            .filter(|id| {
                !wanted
                    .iter()
                    .any(|&(w, strip, _)| w == **id && strip.is_visible())
            })
            .copied()
            .collect();
        for id in gone {
            if let Some(bar) = self.bars.remove(&id) {
                destroy(bar.hwnd);
            }
        }
        for &(id, strip, dpi) in wanted.iter().filter(|(_, strip, _)| strip.is_visible()) {
            if let Some(bar) = self.bars.get_mut(&id) {
                bar.strip = strip;
                bar.dpi = dpi;
            } else if let Some(hwnd) = create() {
                let bar = Bar {
                    hwnd,
                    strip,
                    dpi,
                    rect: Rect::default(),
                    visible: false,
                };
                self.bars.insert(id, bar);
            }
        }
    }

    /// Shows `labels` centered on `monitor`'s bar, keeping `inset` pixels clear at each end;
    /// places and shows the bar, and repaints when anything changed.
    pub fn set_labels(&mut self, monitor: MonitorId, labels: &[Label], inset: i32) {
        let Some(bar) = self.bars.get_mut(&monitor) else {
            return;
        };
        let placed = place(bar.strip, labels.len(), inset);
        if !placed.rect.is_visible() {
            return;
        }
        if placed.rect != bar.rect || !bar.visible {
            position(bar.hwnd, placed.rect);
            bar.rect = placed.rect;
            bar.visible = true;
        }
        let content = Content {
            cells: placed
                .cells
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

    /// Hides every bar (pause); the next [`Bars::set_labels`] shows it again.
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
    let hwnd = created
        .map_err(|e| eprintln!("ktwm: could not create a bar: {}", e.message()))
        .ok()?;
    square_corners(hwnd);
    Some(hwnd)
}

/// Keeps Windows 11 from rounding the bar's corners or drawing a border around it: the bar is a
/// dock against the screen edges. Older Windows refuses the attributes and needs neither.
fn square_corners(hwnd: HWND) {
    let corners = DWMWCP_DONOTROUND;
    let border = DWMWA_COLOR_NONE;
    // SAFETY: each call reads one 4-byte value from a live local of the size passed.
    let results = unsafe {
        [
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            ),
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&raw const border).cast(),
                size_of_val(&border) as u32,
            ),
        ]
    };
    let _refused_by_older_windows = results;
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
    let line = RECT {
        top: client.bottom - 1,
        ..client
    };
    fill(hdc, line, BOTTOM_LINE);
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
            let inset = scale(SHOWN_INSET, content.dpi);
            let block = RECT {
                left: r.left + inset,
                top: r.top + inset,
                right: r.right - inset,
                bottom: r.bottom - inset,
            };
            let corner = scale(SHOWN_CORNER, content.dpi);
            fill_rounded(hdc, block, corner, SHOWN_BACKGROUND);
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

/// Fills `r` with rounded corners `corner` pixels across, without an outline.
fn fill_rounded(hdc: HDC, r: RECT, corner: i32, color: COLORREF) {
    // SAFETY: a brush used once and deleted after the DC's own brush and pen are put back; the
    // null pen is a stock object, which is never deleted.
    unsafe {
        let brush = CreateSolidBrush(color);
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        // With a null pen the interior stops 1 px short on the right and bottom: extend by 1.
        let _drawn = RoundRect(
            hdc,
            r.left,
            r.top,
            r.right + 1,
            r.bottom + 1,
            corner,
            corner,
        );
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _deleted = DeleteObject(brush.into());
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
