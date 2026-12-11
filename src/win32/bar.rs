//! The workspace bars: one ktwm-owned window per monitor across the top of its work area,
//! listing the shown workspace and those that hold windows (`docs/design/bar.md`). The engine
//! decides what goes where (`engine::bar`); this module creates, moves and paints the windows,
//! lights up the label under the pointer, and turns a left click on a label into
//! [`WM_APP_BAR_CLICK`] (`docs/design/clickable-bar.md`).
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
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IDC_ARROW, LoadCursorW,
    MA_NOACTIVATE, PostMessageW, RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WM_APP, WM_CAPTURECHANGED, WM_DPICHANGED,
    WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use super::{set_timer, timer};
use crate::engine::bar::{Look, hit, look, place, scale};
use crate::engine::{Label, MonitorId, Rect, Workspace};

/// Posted to ktwm's hidden window when a label is clicked: `wparam` is the bar's `HWND`, which
/// [`Bars::monitor_of`] turns into its monitor, and `lparam` the workspace's number
/// ([`Workspace::number`]).
pub const WM_APP_BAR_CLICK: u32 = WM_APP + 6;

/// Colours as `0x00BBGGRR`: a dark bar with a grey line along its bottom, grey numbers, and the
/// shown workspace white on a lighter grey block. A label under the pointer turns white on a dim
/// block, brighter while the button is down on it, in steps up to the shown workspace's block.
const BACKGROUND: COLORREF = COLORREF(0x0020_2020);
const BOTTOM_LINE: COLORREF = COLORREF(0x0050_5050);
const TEXT: COLORREF = COLORREF(0x00A0_A0A0);
const HOVER_BACKGROUND: COLORREF = COLORREF(0x0033_3333);
const PRESSED_BACKGROUND: COLORREF = COLORREF(0x003C_3C3C);
const SHOWN_BACKGROUND: COLORREF = COLORREF(0x0048_4848);
const SHOWN_TEXT: COLORREF = COLORREF(0x00FF_FFFF);
/// Label text height at 96 DPI (9 pt).
const FONT_PX: i32 = 12;
/// Space around a label's block (shown, hovered or pressed) inside its cell, at 96 DPI.
const SHOWN_INSET: i32 = 3;
/// Corner diameter of a label's block, at 96 DPI.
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
    /// The bar (`HWND` value) and label the left button went down on; the click counts when it
    /// comes up on the same label.
    static PRESSED: Cell<Option<(isize, Workspace)>> = const { Cell::new(None) };
    /// The bar (`HWND` value) under the pointer and the pointer's place on it (client
    /// coordinates). A point, not a label: when the labels change under a still pointer, the
    /// paint finds the one now under it.
    static HOVER: Cell<Option<(isize, i32, i32)>> = const { Cell::new(None) };
    /// The bar asked to report the pointer leaving it (`TrackMouseEvent`); 0 for none.
    static TRACKING: Cell<isize> = const { Cell::new(0) };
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
        let placed = place(bar.strip, labels, inset);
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

    /// The monitor whose bar is `hwnd`; `None` for a bar destroyed since (a re-scan).
    pub fn monitor_of(&self, hwnd: HWND) -> Option<MonitorId> {
        self.bars
            .iter()
            .find(|(_, bar)| bar.hwnd == hwnd)
            .map(|(&id, _)| id)
    }

    /// Hides every bar (pause); the next [`Bars::set_labels`] shows it again.
    pub fn hide(&mut self) {
        for bar in self.bars.values_mut() {
            // SAFETY: ktwm's own window on this thread; the return value is the old visibility.
            let _was_visible = unsafe { ShowWindow(bar.hwnd, SW_HIDE) };
            bar.visible = false;
        }
        // Shown again later, under wherever the pointer is then.
        HOVER.set(None);
        TRACKING.set(0);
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
        WM_MOUSEMOVE => hover(hwnd, lparam),
        WM_MOUSELEAVE => leave(hwnd),
        WM_LBUTTONDOWN => press(hwnd, lparam),
        WM_LBUTTONUP => release(hwnd, lparam),
        // Capture taken away (another window, or ReleaseCapture below): no click.
        WM_CAPTURECHANGED => {
            if PRESSED.take().is_some() {
                invalidate(hwnd);
            }
        }
        WM_DPICHANGED => {
            // The monitor's scale changed: re-read monitors, which resizes and repaints the bars.
            let main = MAIN.with(Cell::get);
            if main != 0 {
                set_timer(HWND(main as *mut _), timer::DISPLAY, timer::DISPLAY_MS);
            }
        }
        WM_NCDESTROY => {
            let key = hwnd.0 as isize;
            CONTENT.with(|c| c.borrow_mut().remove(&key));
            if HOVER.get().is_some_and(|(bar, _, _)| bar == key) {
                HOVER.set(None);
            }
            if TRACKING.get() == key {
                TRACKING.set(0);
            }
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

/// A mouse message's point, from its `lparam` (client coordinates).
fn point(lparam: LPARAM) -> (i32, i32) {
    let x = i32::from((lparam.0 & 0xFFFF) as u16 as i16);
    let y = i32::from(((lparam.0 >> 16) & 0xFFFF) as u16 as i16);
    (x, y)
}

/// The workspace at `(x, y)` (client coordinates) on the bar `hwnd`.
fn label_at_point(hwnd: HWND, (x, y): (i32, i32)) -> Option<Workspace> {
    CONTENT.with(|c| {
        let map = c.borrow();
        let content = map.get(&(hwnd.0 as isize))?;
        hit(&content.cells, x, y)
    })
}

/// The workspace under the mouse, from a mouse message's `lparam`.
fn label_at(hwnd: HWND, lparam: LPARAM) -> Option<Workspace> {
    label_at_point(hwnd, point(lparam))
}

/// The workspace under the pointer on the bar `hwnd`, as last seen; `None` when the pointer is
/// elsewhere.
fn hovered(hwnd: HWND) -> Option<Workspace> {
    let (bar, x, y) = HOVER.get()?;
    if bar != hwnd.0 as isize {
        return None;
    }
    label_at_point(hwnd, (x, y))
}

/// The pointer moved over the bar (or anywhere, while it holds the capture): repaint when the
/// label under it changed, and ask to hear when it leaves.
fn hover(hwnd: HWND, lparam: LPARAM) {
    let before = hovered(hwnd);
    let (x, y) = point(lparam);
    HOVER.set(Some((hwnd.0 as isize, x, y)));
    if hovered(hwnd) != before {
        invalidate(hwnd);
    }
    if TRACKING.get() != hwnd.0 as isize {
        TRACKING.set(hwnd.0 as isize);
        let mut event = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: a fully initialized structure for ktwm's own window on this thread.
        if unsafe { TrackMouseEvent(&raw mut event) }.is_err() {
            TRACKING.set(0);
        }
    }
}

/// The pointer left the bar: nothing is under it any more.
fn leave(hwnd: HWND) {
    let key = hwnd.0 as isize;
    if TRACKING.get() == key {
        TRACKING.set(0);
    }
    if HOVER.get().is_some_and(|(bar, _, _)| bar == key) {
        let lit = hovered(hwnd).is_some();
        HOVER.set(None);
        if lit {
            invalidate(hwnd);
        }
    }
}

/// The left button went down: remember the label, and capture the mouse so the button coming
/// up off the bar still reaches it (and cancels the click).
fn press(hwnd: HWND, lparam: LPARAM) {
    if let Some(workspace) = label_at(hwnd, lparam) {
        // SAFETY: ktwm's own window on this thread, with the button down over it.
        let _previous = unsafe { SetCapture(hwnd) };
        PRESSED.set(Some((hwnd.0 as isize, workspace)));
        invalidate(hwnd);
    }
}

/// The left button came up: a click when it is over the label it went down on. The switch runs
/// in ktwm's hidden window, like a hotkey, never here.
fn release(hwnd: HWND, lparam: LPARAM) {
    let pressed = PRESSED.take();
    if pressed.is_some() {
        invalidate(hwnd);
    }
    // SAFETY: reads which window has the mouse captured; no side effects.
    if unsafe { GetCapture() } == hwnd {
        // SAFETY: ends the capture `press` took; sends WM_CAPTURECHANGED, which only clears
        // PRESSED, already taken above.
        let _released = unsafe { ReleaseCapture() };
    }
    // Ask again to hear when the pointer leaves, in case the capture ended the earlier request;
    // released off the bar, the leave arrives at once and clears the hover.
    TRACKING.set(0);
    hover(hwnd, lparam);
    let Some(workspace) = label_at(hwnd, lparam) else {
        return;
    };
    if pressed != Some((hwnd.0 as isize, workspace)) {
        return;
    }
    let main = MAIN.with(Cell::get);
    if main == 0 {
        return;
    }
    let (wparam, lparam) = (
        WPARAM(hwnd.0 as usize),
        LPARAM(isize::from(workspace.number())),
    );
    let main = HWND(main as *mut _);
    // SAFETY: posts to ktwm's own hidden window; nothing waits for it.
    let posted = unsafe { PostMessageW(Some(main), WM_APP_BAR_CLICK, wparam, lparam) };
    if let Err(err) = posted {
        eprintln!("ktwm: could not pass on a bar click: {}", err.message());
    }
}

fn paint(hwnd: HWND) {
    // Copied out first: no borrow is held across the GDI calls below.
    let content = CONTENT.with(|c| c.borrow().get(&(hwnd.0 as isize)).cloned());
    let content = content.unwrap_or_default();
    let key = hwnd.0 as isize;
    let pressed = PRESSED
        .get()
        .filter(|&(bar, _)| bar == key)
        .map(|(_, workspace)| workspace);
    let mouse = (hovered(hwnd), pressed);
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: `ps` is filled in for this window; EndPaint below releases it.
    let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
    if !hdc.is_invalid() {
        let mut client = RECT::default();
        // SAFETY: writes one RECT; on failure it stays empty and nothing is drawn.
        if unsafe { GetClientRect(hwnd, &raw mut client) }.is_ok() {
            draw(hdc, client, &content, mouse);
        }
    }
    // SAFETY: pairs with the BeginPaint above.
    let _ended = unsafe { EndPaint(hwnd, &raw const ps) };
}

/// Paints the bar. `mouse` is the label under the pointer and the label the left button went
/// down on, if any ([`look`]).
fn draw(
    hdc: HDC,
    client: RECT,
    content: &Content,
    (hovered, pressed): (Option<Workspace>, Option<Workspace>),
) {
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
        let (block, color) = match look(*label, hovered, pressed) {
            Look::Plain => (None, TEXT),
            Look::Hover => (Some(HOVER_BACKGROUND), SHOWN_TEXT),
            Look::Pressed => (Some(PRESSED_BACKGROUND), SHOWN_TEXT),
            Look::Shown => (Some(SHOWN_BACKGROUND), SHOWN_TEXT),
        };
        if let Some(fill_color) = block {
            let inset = scale(SHOWN_INSET, content.dpi);
            let block = RECT {
                left: r.left + inset,
                top: r.top + inset,
                right: r.right - inset,
                bottom: r.bottom - inset,
            };
            let corner = scale(SHOWN_CORNER, content.dpi);
            fill_rounded(hdc, block, corner, fill_color);
        }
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
