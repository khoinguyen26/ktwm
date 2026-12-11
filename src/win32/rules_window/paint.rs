//! Painting the rules window with GDI, in the bar's colours. The engine decides what goes where
//! (`engine::rules_window::layout`); this draws each element, off-screen first so a repaint never
//! flickers.

use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET,
    DRAW_TEXT_FORMAT, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    FW_NORMAL, FW_SEMIBOLD, FillRect, GetStockObject, HDC, HFONT, HGDIOBJ, LineTo, MoveToEx,
    NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SRCCOPY, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, GetClientRect};
use windows::core::w;

use super::icons::IconSet;
use crate::engine::Rect;
use crate::engine::bar::scale;
use crate::engine::rules_window::{Element, Part};

/// Colours as `0x00BBGGRR`, after the bar's.
const BACKGROUND: COLORREF = COLORREF(0x0020_2020);
const SQUARE: COLORREF = COLORREF(0x002B_2B2B);
const PICKER: COLORREF = COLORREF(0x0026_2626);
const CHIP: COLORREF = COLORREF(0x0038_3838);
const HOVER: COLORREF = COLORREF(0x0048_4848);
const HOVER_ON_CHIP: COLORREF = COLORREF(0x0058_5858);
const TEXT: COLORREF = COLORREF(0x00F0_F0F0);
const DIM_TEXT: COLORREF = COLORREF(0x00A0_A0A0);
const GLYPH: COLORREF = COLORREF(0x00D0_D0D0);
/// A light blue, for "Browse for an app…".
const LINK: COLORREF = COLORREF(0x00F0_C070);
/// A soft red, for the error that keeps the window from editing.
const ERROR: COLORREF = COLORREF(0x0080_80F0);

/// What one paint needs, copied out of the window's state so no borrow is held while drawing.
pub struct Frame {
    pub elements: Vec<Element>,
    pub hover: Option<Part>,
    pub dpi: u32,
    pub icons: IconSet,
}

/// Paints the window on `WM_PAINT`.
pub fn paint(hwnd: HWND, frame: &Frame) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: `ps` is filled in for this window; EndPaint below releases it.
    let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
    let mut client = RECT::default();
    // SAFETY: writes one RECT; on failure it stays empty and nothing is drawn.
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &raw mut client) }.is_ok() {
        let (w, h) = (client.right, client.bottom);
        // Drawn into a bitmap first, then copied in one go.
        // SAFETY: a memory DC and bitmap compatible with the paint DC, both deleted below after
        // the bitmap is deselected.
        unsafe {
            let memory = CreateCompatibleDC(Some(hdc));
            let bitmap = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(memory, bitmap.into());
            draw(memory, client, frame);
            let _copied = BitBlt(hdc, 0, 0, w, h, Some(memory), 0, 0, SRCCOPY);
            SelectObject(memory, old);
            let _deleted = DeleteObject(bitmap.into());
            let _deleted = DeleteDC(memory);
        }
    }
    // SAFETY: pairs with the BeginPaint above.
    let _ended = unsafe { EndPaint(hwnd, &raw const ps) };
}

/// The fonts of one paint, deleted when dropped.
struct Fonts {
    title: HFONT,
    bold: HFONT,
    normal: HFONT,
    small: HFONT,
}

impl Fonts {
    fn new(dpi: u32) -> Self {
        Self {
            title: font(17, true, dpi),
            bold: font(14, true, dpi),
            normal: font(13, false, dpi),
            small: font(12, false, dpi),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [self.title, self.bold, self.normal, self.small] {
            // SAFETY: fonts created by `Fonts::new`, no longer selected into any DC.
            let _deleted = unsafe { DeleteObject(HGDIOBJ::from(f)) };
        }
    }
}

fn font(px: i32, bold: bool, dpi: u32) -> HFONT {
    let weight = if bold { FW_SEMIBOLD } else { FW_NORMAL };
    // SAFETY: a font from constant parameters; deleted by `Fonts`.
    unsafe {
        CreateFontW(
            -scale(px, dpi),
            0,
            0,
            0,
            weight.0 as i32,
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
    }
}

fn draw(hdc: HDC, client: RECT, frame: &Frame) {
    fill(hdc, rect_of(client), BACKGROUND);
    let fonts = Fonts::new(frame.dpi);
    // SAFETY: the original font goes back before the DC is deleted.
    let original = unsafe { SelectObject(hdc, fonts.normal.into()) };
    // SAFETY: a plain state change on the memory DC.
    unsafe { SetBkMode(hdc, TRANSPARENT) };
    let s = |px| scale(px, frame.dpi);
    let corner = s(8);
    for e in &frame.elements {
        let hovered = frame.hover.as_ref() == Some(&e.part);
        let r = e.rect;
        match &e.part {
            Part::Title(text) => text_in(hdc, fonts.title, r, text, TEXT, DT_LEFT),
            Part::Close => {
                if hovered {
                    fill_rounded(hdc, r, corner, HOVER);
                }
                cross(hdc, r.inset(s(7)), GLYPH, s(1).max(1));
            }
            Part::Square(_) => fill_rounded(hdc, r, corner, SQUARE),
            Part::SquareTitle(text) => text_in(hdc, fonts.bold, r, text, TEXT, DT_LEFT),
            Part::Add(_) => {
                if hovered {
                    fill_rounded(hdc, r, corner, HOVER);
                }
                plus(hdc, r.inset(s(6)), GLYPH, s(2).max(1));
            }
            Part::Chip(chip) => {
                fill_rounded(hdc, r, corner, CHIP);
                let icon = s(16);
                let left = r.x + s(6);
                if let Some(handle) = frame.icons.get(&chip.exe) {
                    // SAFETY: an icon handle kept alive by the window's `Icons`.
                    let _drawn = unsafe {
                        DrawIconEx(
                            hdc,
                            left,
                            r.y + (r.h - icon) / 2,
                            handle,
                            icon,
                            icon,
                            0,
                            None,
                            DI_NORMAL,
                        )
                    };
                }
                let text = Rect::new(left + icon + s(8), r.y, r.w - icon - s(44), r.h);
                text_in(hdc, fonts.normal, text, &chip.text, TEXT, DT_LEFT);
            }
            Part::Remove(_) => {
                if hovered {
                    fill_rounded(hdc, r, r.w, HOVER_ON_CHIP);
                }
                cross(hdc, r.inset(s(6)), GLYPH, s(1).max(1));
            }
            Part::More(text) => text_in(hdc, fonts.small, r, text, DIM_TEXT, DT_LEFT),
            // Up to two lines.
            Part::Note(text) => {
                draw_text(hdc, fonts.small, r, text, DIM_TEXT, DT_LEFT | DT_WORDBREAK);
            }
            Part::SectionLabel(text) => {
                text_in(hdc, fonts.bold, r, text, DIM_TEXT, DT_LEFT);
            }
            Part::Path(text) => {
                let format = DT_LEFT | DT_PATH_ELLIPSIS;
                text_in(hdc, fonts.small, r, text, DIM_TEXT, format);
            }
            Part::Status(text) => text_in(hdc, fonts.small, r, text, TEXT, DT_RIGHT),
            Part::Error(text) => {
                let inner = r.inset(s(16));
                draw_text(
                    hdc,
                    fonts.normal,
                    inner,
                    text,
                    ERROR,
                    DT_LEFT | DT_WORDBREAK,
                );
            }
            Part::PickerPanel => fill_rounded(hdc, r, corner, PICKER),
            Part::PickerTitle(text) => text_in(hdc, fonts.bold, r, text, TEXT, DT_LEFT),
            Part::Back => {
                fill_rounded(hdc, r, corner, if hovered { HOVER } else { CHIP });
                text_in(hdc, fonts.normal, r, "Back", TEXT, DT_SINGLE_CENTER);
            }
            Part::App { exe, current, .. } => {
                if hovered {
                    fill_rounded(hdc, r, corner, HOVER);
                }
                let icon = s(16);
                let left = r.x + s(10);
                if let Some(handle) = frame.icons.get(exe) {
                    // SAFETY: an icon handle kept alive by the window's `Icons`.
                    let _drawn = unsafe {
                        DrawIconEx(
                            hdc,
                            left,
                            r.y + (r.h - icon) / 2,
                            handle,
                            icon,
                            icon,
                            0,
                            None,
                            DI_NORMAL,
                        )
                    };
                }
                let name = Rect::new(left + icon + s(10), r.y, r.w / 2, r.h);
                text_in(hdc, fonts.normal, name, exe, TEXT, DT_LEFT);
                if let Some(current) = current {
                    let right = Rect::new(r.x + r.w / 2, r.y, r.w / 2 - s(12), r.h);
                    text_in(hdc, fonts.small, right, current, DIM_TEXT, DT_RIGHT);
                }
            }
            Part::Browse => {
                if hovered {
                    fill_rounded(hdc, r, corner, HOVER);
                }
                let text = Rect::new(r.x + s(10), r.y, r.w - s(20), r.h);
                text_in(hdc, fonts.normal, text, "Browse for an app…", LINK, DT_LEFT);
            }
        }
    }
    // SAFETY: restores the DC's font before `fonts` deletes ours.
    unsafe { SelectObject(hdc, original) };
}

/// Centered on one line.
const DT_SINGLE_CENTER: DRAW_TEXT_FORMAT =
    DRAW_TEXT_FORMAT(windows::Win32::Graphics::Gdi::DT_CENTER.0);

/// One line of text in `r`, vertically centered and cut with an ellipsis when too long.
fn text_in(hdc: HDC, font: HFONT, r: Rect, text: &str, color: COLORREF, align: DRAW_TEXT_FORMAT) {
    let format = align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
    draw_text(hdc, font, r, text, color, format);
}

fn draw_text(
    hdc: HDC,
    font: HFONT,
    r: Rect,
    text: &str,
    color: COLORREF,
    format: DRAW_TEXT_FORMAT,
) {
    let mut chars: Vec<u16> = text.encode_utf16().collect();
    let mut rect = to_rect(r);
    // SAFETY: draws into the memory DC; `chars` and `rect` are live locals. The previous font is
    // put back.
    unsafe {
        let previous = SelectObject(hdc, font.into());
        SetTextColor(hdc, color);
        DrawTextW(hdc, &mut chars, &raw mut rect, format | DT_NOPREFIX);
        SelectObject(hdc, previous);
    }
}

/// An `×` across `r`.
fn cross(hdc: HDC, r: Rect, color: COLORREF, width: i32) {
    lines(
        hdc,
        &[
            ((r.x, r.y), (r.right(), r.bottom())),
            ((r.right(), r.y), (r.x, r.bottom())),
        ],
        color,
        width,
    );
}

/// A `+` across `r`.
fn plus(hdc: HDC, r: Rect, color: COLORREF, width: i32) {
    let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
    lines(
        hdc,
        &[((r.x, cy), (r.right(), cy)), ((cx, r.y), (cx, r.bottom()))],
        color,
        width,
    );
}

/// A line from one point to another.
type Segment = ((i32, i32), (i32, i32));

fn lines(hdc: HDC, segments: &[Segment], color: COLORREF, width: i32) {
    // SAFETY: a pen used for these lines and deleted after the DC's own pen is put back.
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let old = SelectObject(hdc, pen.into());
        for &((x0, y0), (x1, y1)) in segments {
            let _moved = MoveToEx(hdc, x0, y0, None);
            let _drawn = LineTo(hdc, x1, y1);
        }
        SelectObject(hdc, old);
        let _deleted = DeleteObject(pen.into());
    }
}

/// Fills `r` with rounded corners `corner` pixels across, without an outline.
fn fill_rounded(hdc: HDC, r: Rect, corner: i32, color: COLORREF) {
    // SAFETY: a brush used once and deleted after the DC's own brush and pen are put back; the
    // null pen is a stock object, which is never deleted.
    unsafe {
        let brush = CreateSolidBrush(color);
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        // With a null pen the interior stops 1 px short on the right and bottom: extend by 1.
        let _drawn = RoundRect(hdc, r.x, r.y, r.right() + 1, r.bottom() + 1, corner, corner);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _deleted = DeleteObject(brush.into());
    }
}

fn fill(hdc: HDC, r: Rect, color: COLORREF) {
    let r = to_rect(r);
    // SAFETY: a brush used once and deleted; `r` is a live local.
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(hdc, &raw const r, brush);
        let _deleted = DeleteObject(brush.into());
    }
}

const fn to_rect(r: Rect) -> RECT {
    RECT {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

const fn rect_of(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}
