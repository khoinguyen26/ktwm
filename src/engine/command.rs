//! Hotkey commands and their keys (`docs/controls.md` › Hotkeys). Every binding is
//! `Alt+Shift+<key>`, except moving a window to a workspace or a monitor:
//! `Ctrl+Alt+Shift+<key>`.

use std::fmt;
use std::sync::LazyLock;

use super::workspace::Workspace;

/// What a hotkey asks ktwm to do.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Command {
    FocusNext,
    FocusPrev,
    SwapMaster,
    ShrinkMaster,
    GrowMaster,
    NextLayout,
    ToggleFloat,
    Retile,
    /// Open the rules window, or close it (`docs/design/rules-window.md`).
    RulesWindow,
    Pause,
    Quit,
    /// Show this workspace on the focused monitor.
    ShowWorkspace(Workspace),
    /// Move the focused window to this workspace on its monitor.
    SendToWorkspace(Workspace),
    /// Focus the monitor beside the focused one (`docs/design/monitors.md`).
    FocusMonitor(Direction),
    /// Move the focused window to the monitor beside its own.
    SendToMonitor(Direction),
}

/// Which way to the monitor beside: by screen position, wrapping.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Direction {
    Left,
    Right,
}

/// The modifier keys held for a hotkey.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Modifiers {
    AltShift,
    CtrlAltShift,
}

/// The key pressed together with the modifiers.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Key {
    /// An uppercase ASCII letter; its code is also its Windows virtual-key code.
    Letter(char),
    /// A digit `0`–`9` on the main keyboard row (`0` is the remote workspace).
    Digit(u8),
    Enter,
    Space,
    /// `,`: the monitor to the left.
    Comma,
    /// `.`: the monitor to the right.
    Period,
}

/// One hotkey.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Binding {
    pub modifiers: Modifiers,
    pub key: Key,
    pub command: Command,
}

/// Every hotkey, in the order `docs/controls.md` lists them: the window commands, the workspace
/// keys, then the monitor keys.
pub static BINDINGS: LazyLock<Vec<Binding>> = LazyLock::new(|| {
    let alt_shift = |key, command| Binding {
        modifiers: Modifiers::AltShift,
        key,
        command,
    };
    let mut bindings = vec![
        alt_shift(Key::Letter('J'), Command::FocusNext),
        alt_shift(Key::Letter('K'), Command::FocusPrev),
        alt_shift(Key::Enter, Command::SwapMaster),
        alt_shift(Key::Letter('H'), Command::ShrinkMaster),
        alt_shift(Key::Letter('L'), Command::GrowMaster),
        alt_shift(Key::Letter('T'), Command::NextLayout),
        alt_shift(Key::Space, Command::ToggleFloat),
        alt_shift(Key::Letter('R'), Command::Retile),
        alt_shift(Key::Letter('S'), Command::RulesWindow),
        alt_shift(Key::Letter('P'), Command::Pause),
        alt_shift(Key::Letter('Q'), Command::Quit),
    ];
    for workspace in Workspace::all() {
        let key = Key::Digit(workspace.number());
        bindings.push(alt_shift(key, Command::ShowWorkspace(workspace)));
    }
    for workspace in Workspace::all() {
        bindings.push(Binding {
            modifiers: Modifiers::CtrlAltShift,
            key: Key::Digit(workspace.number()),
            command: Command::SendToWorkspace(workspace),
        });
    }
    for (key, direction) in [
        (Key::Comma, Direction::Left),
        (Key::Period, Direction::Right),
    ] {
        bindings.push(alt_shift(key, Command::FocusMonitor(direction)));
        bindings.push(Binding {
            modifiers: Modifiers::CtrlAltShift,
            key,
            command: Command::SendToMonitor(direction),
        });
    }
    bindings
});

/// `Alt+Shift+J`, `Ctrl+Alt+Shift+3`.
impl fmt::Display for Binding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.modifiers {
            Modifiers::AltShift => "Alt+Shift+",
            Modifiers::CtrlAltShift => "Ctrl+Alt+Shift+",
        })?;
        match self.key {
            Key::Letter(c) => write!(f, "{c}"),
            Key::Digit(d) => write!(f, "{d}"),
            Key::Enter => f.write_str("Enter"),
            Key::Space => f.write_str("Space"),
            Key::Comma => f.write_str(","),
            Key::Period => f.write_str("."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BINDINGS, Binding, Command, Direction, Key, Modifiers};
    use crate::engine::{WORKSPACES, Workspace};
    use std::collections::HashSet;

    #[test]
    fn every_key_and_command_is_bound_once() {
        let keys: HashSet<(Modifiers, Key)> =
            BINDINGS.iter().map(|b| (b.modifiers, b.key)).collect();
        let commands: HashSet<Command> = BINDINGS.iter().map(|b| b.command).collect();
        assert_eq!(keys.len(), BINDINGS.len());
        assert_eq!(commands.len(), BINDINGS.len());
        assert_eq!(BINDINGS.len(), 11 + 2 * WORKSPACES + 4);
    }

    #[test]
    fn keys_are_uppercase_letters_digits_or_named_keys() {
        for b in BINDINGS.iter() {
            match b.key {
                Key::Letter(c) => assert!(c.is_ascii_uppercase(), "{c}"),
                Key::Digit(d) => assert!(d <= 9, "{d}"),
                Key::Enter | Key::Space | Key::Comma | Key::Period => {}
            }
        }
    }

    #[test]
    fn bindings_print_with_their_modifiers() {
        let find = |command| {
            BINDINGS
                .iter()
                .find(|b| b.command == command)
                .map(Binding::to_string)
        };
        let three = Workspace::from_number(3).unwrap_or_default();
        assert_eq!(find(Command::Quit).as_deref(), Some("Alt+Shift+Q"));
        assert_eq!(find(Command::RulesWindow).as_deref(), Some("Alt+Shift+S"));
        assert_eq!(find(Command::NextLayout).as_deref(), Some("Alt+Shift+T"));
        assert_eq!(
            find(Command::SwapMaster).as_deref(),
            Some("Alt+Shift+Enter")
        );
        assert_eq!(
            find(Command::ShowWorkspace(three)).as_deref(),
            Some("Alt+Shift+3")
        );
        assert_eq!(
            find(Command::SendToWorkspace(three)).as_deref(),
            Some("Ctrl+Alt+Shift+3")
        );
        assert_eq!(
            find(Command::ShowWorkspace(Workspace::REMOTE)).as_deref(),
            Some("Alt+Shift+0")
        );
        assert_eq!(
            find(Command::SendToWorkspace(Workspace::REMOTE)).as_deref(),
            Some("Ctrl+Alt+Shift+0")
        );
        assert_eq!(
            find(Command::FocusMonitor(Direction::Left)).as_deref(),
            Some("Alt+Shift+,")
        );
        assert_eq!(
            find(Command::SendToMonitor(Direction::Right)).as_deref(),
            Some("Ctrl+Alt+Shift+.")
        );
    }
}
