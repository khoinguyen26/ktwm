//! Which windows ktwm tiles, floats, or ignores, decided from plain facts the Win32 layer
//! gathers. The rules and their order are documented in `docs/compatibility.md` › Window
//! Eligibility; keep the two in step.

use std::fmt;

use super::geometry::Rect;
use super::rules::{Action, Rules};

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

/// How [`REMOTE_APPS`] matches a window class.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClassMatch {
    Exact(&'static str),
    Prefix(&'static str),
}

/// Remote-session windows, by executable and window class: they float on their monitor's remote
/// workspace instead of tiling (`docs/design/remote-workspace.md`). Matching the class too picks
/// the session window and leaves the apps' dialogs to the other rules. `vmconnect` is a Windows
/// Forms app, whose class names end in a part generated at run time
/// (`WindowsForms10.Window.8.app.0.aa0c13_r9_ad1`), so only their prefix is matched.
pub const REMOTE_APPS: &[(&str, ClassMatch)] = &[
    ("mstsc.exe", ClassMatch::Exact("TscShellContainerClass")),
    (
        "vmconnect.exe",
        ClassMatch::Prefix("WindowsForms10.Window."),
    ),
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
    /// The executable's file name (`QueryFullProcessImageNameW`), such as `mstsc.exe`; empty
    /// when the process cannot be queried.
    pub exe: String,
    /// The window belongs to ktwm's own process.
    pub own_process: bool,
    /// Its process is elevated (runs as administrator) and ktwm's is not, so Windows refuses to
    /// move it (User Interface Privilege Isolation). False when the process cannot be queried.
    pub elevated: bool,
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
    /// Runs as administrator while ktwm does not ([`WindowFacts::elevated`]): Windows would
    /// refuse to move it.
    Elevated,
    Maximized,
    Fullscreen,
    NotResizable,
    /// A remote-session window ([`REMOTE_APPS`]) in its normal state: it floats on its monitor's
    /// remote workspace.
    Remote,
    /// A `float = true` rule in the config file ([`Rules`]).
    Rule,
    /// Floated with `Alt+Shift+Space`. Set by the model, never by [`classify`].
    User,
    /// Moving it failed: an elevated window [`classify`] could not tell was elevated, or Windows
    /// refused for another reason. Set by the model, never by [`classify`].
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
            Self::Elevated => "elevated",
            Self::Maximized => "maximized",
            Self::Fullscreen => "fullscreen",
            Self::NotResizable => "not-resizable",
            Self::Remote => "remote",
            Self::Rule => "rule",
            Self::User => "user",
            Self::Unmovable => "unmovable",
        }
    }
}

/// `tile`, `float (owned)`, `ignore (cloaked)`: the form `ktwm-cli list` prints.
impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tile => f.write_str("tile"),
            Self::Float(reason) => write!(f, "float ({})", reason.as_str()),
            Self::Ignore(reason) => write!(f, "ignore ({})", reason.as_str()),
        }
    }
}

/// When a window is being classified. Only maximized windows are treated differently.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Context {
    /// A full scan: startup or `Alt+Shift+R`. Windows that are already maximized are adopted:
    /// classified as if restored, so they tile (the Win32 layer un-maximizes them, after recording
    /// their placement so quit and pause can maximize them again).
    Scan,
    /// A window event while ktwm runs. A window the user maximizes floats until it is restored.
    Event,
}

/// Classifies a window. The first matching rule wins: ignore rules, then float rules, then tile.
/// The user's `rules` come after the ignore rules, `owned` and `elevated` (ktwm could not move
/// the window wherever a rule put it), and before the built-in
/// [`REMOTE_APPS`]: a float rule floats the window, and a workspace rule leaves it to the
/// remaining rules, skipping the remote check (the user's rule replaces it).
#[must_use]
pub fn classify(facts: &WindowFacts, context: Context, rules: &Rules) -> Decision {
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

    let rule = rules.find(facts).map(|(_, rule)| rule.action);
    if facts.owned && !facts.app_window {
        Float(FloatReason::Owned)
    } else if facts.elevated {
        Float(FloatReason::Elevated)
    } else if rule == Some(Action::Float) {
        Float(FloatReason::Rule)
    } else if rule.is_none() && is_remote(facts) {
        // Never adopted when maximized: un-maximizing would resize the remote screen.
        if facts.maximized {
            Float(FloatReason::Maximized)
        } else if is_fullscreen(facts) {
            Float(FloatReason::Fullscreen)
        } else {
            Float(FloatReason::Remote)
        }
    } else if facts.maximized && context == Context::Event {
        Float(FloatReason::Maximized)
    } else if !facts.maximized && is_fullscreen(facts) {
        // A maximized window (adopted by a scan) is judged as it will be once restored; its
        // current frame says nothing about that.
        Float(FloatReason::Fullscreen)
    } else if !facts.resizable {
        Float(FloatReason::NotResizable)
    } else {
        Tile
    }
}

/// Whether the window is a remote session's window ([`REMOTE_APPS`]). The executable is
/// compared ignoring case.
#[must_use]
pub fn is_remote(facts: &WindowFacts) -> bool {
    REMOTE_APPS.iter().any(|&(exe, class)| {
        facts.exe.eq_ignore_ascii_case(exe)
            && match class {
                ClassMatch::Exact(name) => facts.class == name,
                ClassMatch::Prefix(prefix) => facts.class.starts_with(prefix),
            }
    })
}

/// Covers its whole monitor without a caption: games, videos, kiosk-style apps.
fn is_fullscreen(facts: &WindowFacts) -> bool {
    !facts.has_caption && facts.monitor.is_visible() && facts.frame.contains(facts.monitor)
}

#[cfg(test)]
mod tests {
    use super::{Context, Decision, FloatReason, IgnoreReason, SHELL_CLASSES, WindowFacts};
    use crate::engine::Rect;
    use crate::engine::rules::Rules;

    /// Classifies with no rules, as without a config file.
    fn classify(facts: &WindowFacts, context: Context) -> Decision {
        super::classify(facts, context, &Rules::NONE)
    }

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

    /// Classifies in both contexts, checks they agree, and returns the decision. Only
    /// maximized windows may differ between a scan and an event.
    fn both(facts: &WindowFacts) -> Decision {
        let scan = classify(facts, Context::Scan);
        assert_eq!(scan, classify(facts, Context::Event), "contexts disagree");
        scan
    }

    /// A maximized ordinary window: frame equals the work area.
    fn maximized() -> WindowFacts {
        WindowFacts {
            maximized: true,
            frame: Rect::new(0, 0, 1920, 1048),
            ..app()
        }
    }

    #[test]
    fn window_maximized_while_running_floats() {
        assert_eq!(
            classify(&maximized(), Context::Event),
            floated(FloatReason::Maximized)
        );
    }

    #[test]
    fn scan_adopts_windows_that_are_already_maximized() {
        assert_eq!(classify(&maximized(), Context::Scan), Decision::Tile);
    }

    #[test]
    fn adopted_maximized_window_still_follows_the_other_float_rules() {
        let owned = WindowFacts {
            owned: true,
            ..maximized()
        };
        assert_eq!(classify(&owned, Context::Scan), floated(FloatReason::Owned));
        let fixed = WindowFacts {
            resizable: false,
            ..maximized()
        };
        assert_eq!(
            classify(&fixed, Context::Scan),
            floated(FloatReason::NotResizable)
        );
    }

    #[test]
    fn adopted_maximized_window_is_not_mistaken_for_fullscreen() {
        // With an auto-hiding taskbar, a captionless maximized window covers the monitor.
        let facts = WindowFacts {
            has_caption: false,
            frame: MONITOR,
            ..maximized()
        };
        assert_eq!(classify(&facts, Context::Scan), Decision::Tile);
    }

    #[test]
    fn ordinary_app_windows_tile() {
        assert_eq!(both(&app()), Decision::Tile);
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
            assert_eq!(both(&facts), ignored(reason), "{reason:?}");
        }
    }

    #[test]
    fn shell_windows_are_ignored() {
        for class in SHELL_CLASSES {
            let facts = WindowFacts {
                class: (*class).into(),
                ..app()
            };
            assert_eq!(both(&facts), ignored(IgnoreReason::Shell), "{class}");
        }
    }

    #[test]
    fn float_rules() {
        let cases: [(Change, FloatReason); 2] = [
            (|f| f.owned = true, FloatReason::Owned),
            (|f| f.resizable = false, FloatReason::NotResizable),
        ];
        for (change, reason) in cases {
            let mut facts = app();
            change(&mut facts);
            assert_eq!(both(&facts), floated(reason), "{reason:?}");
        }
    }

    #[test]
    fn elevated_windows_float_before_any_move_and_whatever_the_rules_say() {
        // Task Manager, which Windows starts elevated for administrators, as `ktwm-cli list` showed it.
        let task_manager = WindowFacts {
            exe: "Taskmgr.exe".into(),
            class: "TaskManagerWindow".into(),
            elevated: true,
            ..app()
        };
        assert_eq!(both(&task_manager), floated(FloatReason::Elevated));
        let maximized = WindowFacts {
            elevated: true,
            ..maximized()
        };
        assert_eq!(
            classify(&maximized, Context::Scan),
            floated(FloatReason::Elevated),
            "never adopted: un-maximizing it would be refused too"
        );
        let route = "version = 1\n[[rules]]\nexe = \"taskmgr.exe\"\nworkspace = 3\n";
        assert_eq!(
            with_rules(&task_manager, route),
            floated(FloatReason::Elevated)
        );
        let vm = WindowFacts {
            elevated: true,
            ..vm()
        };
        assert_eq!(
            both(&vm),
            floated(FloatReason::Elevated),
            "cannot be parked"
        );
    }

    #[test]
    fn elevated_windows_still_follow_the_ignore_rules_and_owned() {
        let tool = WindowFacts {
            elevated: true,
            tool_window: true,
            ..app()
        };
        assert_eq!(both(&tool), ignored(IgnoreReason::ToolWindow));
        let dialog = WindowFacts {
            elevated: true,
            owned: true,
            ..app()
        };
        assert_eq!(both(&dialog), floated(FloatReason::Owned));
    }

    #[test]
    fn owned_windows_on_the_taskbar_tile() {
        let facts = WindowFacts {
            owned: true,
            app_window: true,
            ..app()
        };
        assert_eq!(both(&facts), Decision::Tile);
    }

    #[test]
    fn captionless_window_covering_the_monitor_is_fullscreen() {
        let facts = WindowFacts {
            has_caption: false,
            frame: MONITOR,
            ..app()
        };
        assert_eq!(both(&facts), floated(FloatReason::Fullscreen));
    }

    #[test]
    fn window_covering_the_monitor_with_a_caption_still_tiles() {
        let facts = WindowFacts {
            frame: MONITOR,
            ..app()
        };
        assert_eq!(both(&facts), Decision::Tile);
    }

    #[test]
    fn captionless_window_smaller_than_the_monitor_tiles() {
        // Frameless apps (Electron, Windows Terminal) draw their own title bar.
        let facts = WindowFacts {
            has_caption: false,
            ..app()
        };
        assert_eq!(both(&facts), Decision::Tile);
    }

    #[test]
    fn ignore_rules_win_over_float_rules() {
        let facts = WindowFacts {
            cloaked: true,
            owned: true,
            ..app()
        };
        assert_eq!(both(&facts), ignored(IgnoreReason::Cloaked));
    }

    #[test]
    fn first_matching_float_rule_names_the_reason() {
        let facts = WindowFacts {
            owned: true,
            maximized: true,
            resizable: false,
            ..app()
        };
        assert_eq!(both(&facts), floated(FloatReason::Owned));
    }

    /// A windowed Remote Desktop session, as `ktwm-cli list` showed it.
    fn rdp() -> WindowFacts {
        WindowFacts {
            exe: "mstsc.exe".into(),
            class: "TscShellContainerClass".into(),
            frame: Rect::new(122, 82, 1482, 905),
            ..app()
        }
    }

    /// A windowed Hyper-V VM Connection, as `ktwm-cli list` showed it: not resizable.
    fn vm() -> WindowFacts {
        WindowFacts {
            exe: "vmconnect.exe".into(),
            class: "WindowsForms10.Window.8.app.0.aa0c13_r9_ad1".into(),
            resizable: false,
            frame: Rect::new(1, 39, 1922, 1184),
            ..app()
        }
    }

    #[test]
    fn remote_sessions_float_on_the_remote_workspace() {
        assert_eq!(both(&rdp()), floated(FloatReason::Remote));
        assert_eq!(both(&vm()), floated(FloatReason::Remote));
        let upper = WindowFacts {
            exe: "MSTSC.EXE".into(),
            ..rdp()
        };
        assert_eq!(both(&upper), floated(FloatReason::Remote));
    }

    #[test]
    fn remote_apps_other_windows_follow_the_usual_rules() {
        // mstsc's connect dialog, a vmconnect dialog it owns, a class from another app.
        let dialog = WindowFacts {
            class: "#32770".into(),
            ..rdp()
        };
        assert_eq!(both(&dialog), Decision::Tile);
        let owned = WindowFacts {
            owned: true,
            ..vm()
        };
        assert_eq!(both(&owned), floated(FloatReason::Owned));
        let other_app = WindowFacts {
            exe: "CylanceUI.exe".into(),
            ..vm()
        };
        assert_eq!(both(&other_app), floated(FloatReason::NotResizable));
        let bar = WindowFacts {
            class: "BBarWindowClass".into(),
            tool_window: true,
            ..vm()
        };
        assert_eq!(both(&bar), ignored(IgnoreReason::ToolWindow));
    }

    #[test]
    fn full_screen_and_maximized_remote_sessions_are_never_adopted() {
        let full_screen = WindowFacts {
            has_caption: false,
            frame: MONITOR,
            ..rdp()
        };
        assert_eq!(both(&full_screen), floated(FloatReason::Fullscreen));
        let maximized = WindowFacts {
            maximized: true,
            ..vm()
        };
        assert_eq!(both(&maximized), floated(FloatReason::Maximized));
    }

    /// Classifies in both contexts with `rules`, checks they agree, and returns the decision.
    fn with_rules(facts: &WindowFacts, rules: &str) -> Decision {
        let rules = Rules::parse(rules).unwrap_or_else(|e| panic!("{e}"));
        let scan = super::classify(facts, Context::Scan, &rules);
        let event = super::classify(facts, Context::Event, &rules);
        assert_eq!(scan, event, "contexts disagree");
        scan
    }

    const FLOAT_NOTEPAD: &str = "version = 1\n[[rules]]\nexe = \"notepad.exe\"\nfloat = true\n";

    fn notepad() -> WindowFacts {
        WindowFacts {
            exe: "Notepad.exe".into(),
            ..app()
        }
    }

    #[test]
    fn a_float_rule_floats_the_app() {
        assert_eq!(
            with_rules(&notepad(), FLOAT_NOTEPAD),
            floated(FloatReason::Rule)
        );
        assert_eq!(
            with_rules(&app(), FLOAT_NOTEPAD),
            Decision::Tile,
            "another app"
        );
        let maximized = WindowFacts {
            exe: "notepad.exe".into(),
            ..maximized()
        };
        assert_eq!(
            with_rules(&maximized, FLOAT_NOTEPAD),
            floated(FloatReason::Rule)
        );
    }

    #[test]
    fn rules_never_override_the_ignore_rules_or_owned_dialogs() {
        let tool = WindowFacts {
            tool_window: true,
            ..notepad()
        };
        assert_eq!(
            with_rules(&tool, FLOAT_NOTEPAD),
            ignored(IgnoreReason::ToolWindow)
        );
        let hidden = WindowFacts {
            visible: false,
            ..notepad()
        };
        assert_eq!(
            with_rules(&hidden, FLOAT_NOTEPAD),
            ignored(IgnoreReason::Hidden)
        );
        let dialog = WindowFacts {
            owned: true,
            ..notepad()
        };
        let route = "version = 1\n[[rules]]\nexe = \"notepad.exe\"\nworkspace = 3\n";
        assert_eq!(
            with_rules(&dialog, FLOAT_NOTEPAD),
            floated(FloatReason::Owned)
        );
        assert_eq!(with_rules(&dialog, route), floated(FloatReason::Owned));
    }

    #[test]
    fn a_workspace_rule_leaves_the_decision_alone() {
        let route = "version = 1\n[[rules]]\nexe = \"notepad.exe\"\nworkspace = 3\n";
        assert_eq!(with_rules(&notepad(), route), Decision::Tile);
        let fixed = WindowFacts {
            resizable: false,
            ..notepad()
        };
        assert_eq!(
            with_rules(&fixed, route),
            floated(FloatReason::NotResizable)
        );
    }

    #[test]
    fn a_user_rule_replaces_the_built_in_remote_rule() {
        let tile_rdp = "version = 1\n[[rules]]\nexe = \"mstsc.exe\"\nworkspace = 3\n";
        assert_eq!(with_rules(&rdp(), tile_rdp), Decision::Tile);
        let float_vm = "version = 1\n[[rules]]\nexe = \"vmconnect.exe\"\nfloat = true\n";
        assert_eq!(with_rules(&vm(), float_vm), floated(FloatReason::Rule));
        let other = "version = 1\n[[rules]]\nexe = \"vmconnect.exe\"\nfloat = true\n";
        assert_eq!(with_rules(&rdp(), other), floated(FloatReason::Remote));
    }

    #[test]
    fn decisions_print_as_list_shows_them() {
        assert_eq!(floated(FloatReason::Rule).to_string(), "float (rule)");
        assert_eq!(floated(FloatReason::Remote).to_string(), "float (remote)");
        assert_eq!(
            floated(FloatReason::Elevated).to_string(),
            "float (elevated)"
        );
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
