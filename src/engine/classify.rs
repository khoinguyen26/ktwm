//! Which windows ktwm tiles, floats, or ignores, decided from plain facts the Win32 layer
//! gathers. The rules and their order are documented in `docs/compatibility.md` › Window
//! Eligibility; keep the two in step.

use std::fmt;

use super::geometry::Rect;

/// Window classes that belong to the Windows shell (desktop, taskbars, Start, Alt+Tab, Task View,
/// Snap Layouts). Never touched.
pub const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
];

/// What the Win32 layer knows about a top-level window. No title: only whether it has one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WindowFacts {
    /// `IsWindowVisible`.
    pub visible: bool,
    /// `DWMWA_CLOAKED` is non-zero.
    pub cloaked: bool,
    /// `GetClassNameW`.
    pub class: String,
    /// The window belongs to ktwm's own process.
    pub own_process: bool,
    /// `WS_EX_TOOLWINDOW`.
    pub tool_window: bool,
    /// `WS_EX_NOACTIVATE`.
    pub no_activate: bool,
    /// `WS_EX_APPWINDOW`: forced onto the taskbar, so treated as a main window even when owned.
    pub app_window: bool,
    /// `GetWindowTextLengthW` > 0.
    pub has_title: bool,
    /// `IsIconic`.
    pub minimized: bool,
    /// `IsZoomed`.
    pub maximized: bool,
    /// `GetWindow(GW_OWNER)` is set.
    pub owned: bool,
    /// `WS_THICKFRAME`.
    pub resizable: bool,
    /// `WS_CAPTION`.
    pub has_caption: bool,
    /// The visible frame (`DWMWA_EXTENDED_FRAME_BOUNDS`).
    pub frame: Rect,
    /// The full rect (not the work area) of the monitor the window is on.
    pub monitor: Rect,
}

/// Why a window is never touched.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum IgnoreReason {
    Hidden,
    Cloaked,
    Shell,
    ToolWindow,
    NoActivate,
    OwnProcess,
    Untitled,
    Minimized,
}

/// Why a window is left where it is, outside the layout.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FloatReason {
    Owned,
    Maximized,
    Fullscreen,
    NotResizable,
    /// Floated with `Alt+Shift+Space`. Set by the model, never by [`classify`].
    User,
    /// Moving it failed (usually an elevated window). Set by the model, never by [`classify`].
    Unmovable,
}

/// The outcome of [`classify`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Decision {
    Tile,
    Float(FloatReason),
    Ignore(IgnoreReason),
}

impl IgnoreReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Cloaked => "cloaked",
            Self::Shell => "shell",
            Self::ToolWindow => "tool-window",
            Self::NoActivate => "no-activate",
            Self::OwnProcess => "own-process",
            Self::Untitled => "untitled",
            Self::Minimized => "minimized",
        }
    }
}

impl FloatReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Owned => "owned",
            Self::Maximized => "maximized",
            Self::Fullscreen => "fullscreen",
            Self::NotResizable => "not-resizable",
            Self::User => "user",
            Self::Unmovable => "unmovable",
        }
    }
}

/// `tile`, `float (owned)`, `ignore (cloaked)`: the form `ktwm list` prints.
impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tile => f.write_str("tile"),
            Self::Float(reason) => write!(f, "float ({})", reason.as_str()),
            Self::Ignore(reason) => write!(f, "ignore ({})", reason.as_str()),
        }
    }
}

/// Classifies a window. The first matching rule wins: ignore rules, then float rules, then tile.
#[must_use]
pub fn classify(facts: &WindowFacts) -> Decision {
    use Decision::{Float, Ignore, Tile};

    let ignore = if !facts.visible {
        Some(IgnoreReason::Hidden)
    } else if facts.cloaked {
        Some(IgnoreReason::Cloaked)
    } else if SHELL_CLASSES.contains(&facts.class.as_str()) {
        Some(IgnoreReason::Shell)
    } else if facts.tool_window {
        Some(IgnoreReason::ToolWindow)
    } else if facts.no_activate {
        Some(IgnoreReason::NoActivate)
    } else if facts.own_process {
        Some(IgnoreReason::OwnProcess)
    } else if !facts.has_title {
        Some(IgnoreReason::Untitled)
    } else if facts.minimized {
        Some(IgnoreReason::Minimized)
    } else {
        None
    };
    if let Some(reason) = ignore {
        return Ignore(reason);
    }

    if facts.owned && !facts.app_window {
        Float(FloatReason::Owned)
    } else if facts.maximized {
        Float(FloatReason::Maximized)
    } else if is_fullscreen(facts) {
        Float(FloatReason::Fullscreen)
    } else if !facts.resizable {
        Float(FloatReason::NotResizable)
    } else {
        Tile
    }
}

/// Covers its whole monitor without a caption: games, videos, kiosk-style apps.
fn is_fullscreen(facts: &WindowFacts) -> bool {
    !facts.has_caption && facts.monitor.is_visible() && facts.frame.contains(facts.monitor)
}

#[cfg(test)]
mod tests {
    use super::{Decision, FloatReason, IgnoreReason, SHELL_CLASSES, WindowFacts, classify};
    use crate::engine::Rect;

    const MONITOR: Rect = Rect::new(0, 0, 1920, 1080);

    /// One change to an ordinary window's facts.
    type Change = fn(&mut WindowFacts);

    /// An ordinary app window, such as Notepad.
    fn app() -> WindowFacts {
        WindowFacts {
            visible: true,
            class: "Notepad".into(),
            has_title: true,
            resizable: true,
            has_caption: true,
            frame: Rect::new(100, 100, 800, 600),
            monitor: MONITOR,
            ..WindowFacts::default()
        }
    }

    fn ignored(reason: IgnoreReason) -> Decision {
        Decision::Ignore(reason)
    }

    fn floated(reason: FloatReason) -> Decision {
        Decision::Float(reason)
    }

    #[test]
    fn ordinary_app_windows_tile() {
        assert_eq!(classify(&app()), Decision::Tile);
    }

    #[test]
    fn ignore_rules() {
        let cases: [(Change, IgnoreReason); 7] = [
            (|f| f.visible = false, IgnoreReason::Hidden),
            (|f| f.cloaked = true, IgnoreReason::Cloaked),
            (|f| f.tool_window = true, IgnoreReason::ToolWindow),
            (|f| f.no_activate = true, IgnoreReason::NoActivate),
            (|f| f.own_process = true, IgnoreReason::OwnProcess),
            (|f| f.has_title = false, IgnoreReason::Untitled),
            (|f| f.minimized = true, IgnoreReason::Minimized),
        ];
        for (change, reason) in cases {
            let mut facts = app();
            change(&mut facts);
            assert_eq!(classify(&facts), ignored(reason), "{reason:?}");
        }
    }

    #[test]
    fn shell_windows_are_ignored() {
        for class in SHELL_CLASSES {
            let facts = WindowFacts {
                class: (*class).into(),
                ..app()
            };
            assert_eq!(classify(&facts), ignored(IgnoreReason::Shell), "{class}");
        }
    }

    #[test]
    fn float_rules() {
        let cases: [(Change, FloatReason); 3] = [
            (|f| f.owned = true, FloatReason::Owned),
            (|f| f.maximized = true, FloatReason::Maximized),
            (|f| f.resizable = false, FloatReason::NotResizable),
        ];
        for (change, reason) in cases {
            let mut facts = app();
            change(&mut facts);
            assert_eq!(classify(&facts), floated(reason), "{reason:?}");
        }
    }

    #[test]
    fn owned_windows_on_the_taskbar_tile() {
        let facts = WindowFacts {
            owned: true,
            app_window: true,
            ..app()
        };
        assert_eq!(classify(&facts), Decision::Tile);
    }

    #[test]
    fn captionless_window_covering_the_monitor_is_fullscreen() {
        let facts = WindowFacts {
            has_caption: false,
            frame: MONITOR,
            ..app()
        };
        assert_eq!(classify(&facts), floated(FloatReason::Fullscreen));
    }

    #[test]
    fn window_covering_the_monitor_with_a_caption_still_tiles() {
        let facts = WindowFacts {
            frame: MONITOR,
            ..app()
        };
        assert_eq!(classify(&facts), Decision::Tile);
    }

    #[test]
    fn captionless_window_smaller_than_the_monitor_tiles() {
        // Frameless apps (Electron, Windows Terminal) draw their own title bar.
        let facts = WindowFacts {
            has_caption: false,
            ..app()
        };
        assert_eq!(classify(&facts), Decision::Tile);
    }

    #[test]
    fn ignore_rules_win_over_float_rules() {
        let facts = WindowFacts {
            cloaked: true,
            owned: true,
            ..app()
        };
        assert_eq!(classify(&facts), ignored(IgnoreReason::Cloaked));
    }

    #[test]
    fn first_matching_float_rule_names_the_reason() {
        let facts = WindowFacts {
            owned: true,
            maximized: true,
            resizable: false,
            ..app()
        };
        assert_eq!(classify(&facts), floated(FloatReason::Owned));
    }

    #[test]
    fn decisions_print_as_list_shows_them() {
        assert_eq!(Decision::Tile.to_string(), "tile");
        assert_eq!(
            floated(FloatReason::NotResizable).to_string(),
            "float (not-resizable)"
        );
        assert_eq!(
            ignored(IgnoreReason::ToolWindow).to_string(),
            "ignore (tool-window)"
        );
    }
}
