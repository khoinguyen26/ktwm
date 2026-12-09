//! Screen rectangles in physical pixels (ktwm is per-monitor DPI aware, so every coordinate it
//! reads or writes is physical).

/// A width and height in pixels. As a minimum size, zero means no constraint.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Size {
    pub w: i32,
    pub h: i32,
}

impl Size {
    #[must_use]
    pub const fn new(w: i32, h: i32) -> Self {
        Self { w, h }
    }
}

/// An axis-aligned rectangle: top-left corner plus size. Win32 `RECT`s (left/top/right/bottom) are
/// converted at the `win32` boundary.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    #[must_use]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Exclusive right edge.
    #[must_use]
    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    /// Exclusive bottom edge.
    #[must_use]
    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    /// Shrinks the rect by `by` pixels on every side.
    #[must_use]
    pub const fn inset(self, by: i32) -> Self {
        Self::new(self.x + by, self.y + by, self.w - 2 * by, self.h - 2 * by)
    }

    /// Whether the rect has a positive width and height.
    #[must_use]
    pub const fn is_visible(self) -> bool {
        self.w > 0 && self.h > 0
    }

    /// Whether `other` lies entirely within `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    /// Whether the two rects share any area (touching edges do not count).
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

/// The window rect to set so that a window's **visible** frame lands exactly on `target`.
///
/// Windows 10/11 windows carry invisible resize borders: `window` (`GetWindowRect`) is larger than
/// `frame` (`DWMWA_EXTENDED_FRAME_BOUNDS`). The difference on each side is added back around
/// `target`. Without a usable frame, `target` is returned as is.
#[must_use]
pub const fn outer_for_visible(target: Rect, window: Rect, frame: Rect) -> Rect {
    if !frame.is_visible() {
        return target;
    }
    let left = target.x - (frame.x - window.x);
    let top = target.y - (frame.y - window.y);
    let right = target.right() + (window.right() - frame.right());
    let bottom = target.bottom() + (window.bottom() - frame.bottom());
    Rect::new(left, top, right - left, bottom - top)
}

#[cfg(test)]
mod tests {
    use super::{Rect, outer_for_visible};

    #[test]
    fn invisible_borders_are_added_around_the_target() {
        // Typical Windows 11 window: 7 px invisible borders left, right and bottom; none on top.
        let window = Rect::new(93, 100, 814, 607);
        let frame = Rect::new(100, 100, 800, 600);
        assert_eq!(
            outer_for_visible(Rect::new(8, 8, 1042, 1064), window, frame),
            Rect::new(1, 8, 1056, 1071)
        );
    }

    #[test]
    fn borderless_windows_are_placed_as_is() {
        let r = Rect::new(0, 0, 500, 400);
        let target = Rect::new(8, 8, 100, 100);
        assert_eq!(outer_for_visible(target, r, r), target);
    }

    #[test]
    fn missing_frame_falls_back_to_the_target() {
        let target = Rect::new(8, 8, 100, 100);
        assert_eq!(
            outer_for_visible(target, Rect::new(0, 0, 50, 50), Rect::default()),
            target
        );
    }

    #[test]
    fn edges_are_exclusive() {
        let r = Rect::new(-1920, 48, 1920, 1032);
        assert_eq!(r.right(), 0);
        assert_eq!(r.bottom(), 1080);
    }

    #[test]
    fn inset_shrinks_every_side() {
        assert_eq!(Rect::new(0, 0, 100, 50).inset(8), Rect::new(8, 8, 84, 34));
    }

    #[test]
    fn touching_rects_do_not_overlap() {
        let left = Rect::new(0, 0, 10, 10);
        assert!(!left.overlaps(Rect::new(10, 0, 10, 10)));
        assert!(!left.overlaps(Rect::new(0, 10, 10, 10)));
        assert!(left.overlaps(Rect::new(9, 9, 10, 10)));
    }

    #[test]
    fn contains_includes_equal_rects() {
        let r = Rect::new(5, 5, 10, 10);
        assert!(r.contains(r));
        assert!(!r.contains(Rect::new(4, 5, 10, 10)));
    }
}
