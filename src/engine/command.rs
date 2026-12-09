//! Hotkey commands and their keys (`docs/controls.md` › Hotkeys). Every binding is `Alt+Shift+<key>`.

use std::fmt;

/// What a hotkey asks ktwm to do.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Command {
    FocusNext,
    FocusPrev,
    SwapMaster,
    ShrinkMaster,
    GrowMaster,
    ToggleFloat,
    Retile,
    Pause,
    Quit,
}

/// The key pressed together with `Alt+Shift`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Key {
    /// An uppercase ASCII letter; its code is also its Windows virtual-key code.
    Letter(char),
    Enter,
    Space,
}

/// Every hotkey, in the order `docs/controls.md` lists them.
pub const BINDINGS: [(Key, Command); 9] = [
    (Key::Letter('J'), Command::FocusNext),
    (Key::Letter('K'), Command::FocusPrev),
    (Key::Enter, Command::SwapMaster),
    (Key::Letter('H'), Command::ShrinkMaster),
    (Key::Letter('L'), Command::GrowMaster),
    (Key::Space, Command::ToggleFloat),
    (Key::Letter('R'), Command::Retile),
    (Key::Letter('P'), Command::Pause),
    (Key::Letter('Q'), Command::Quit),
];

/// `Alt+Shift+J`, `Alt+Shift+Enter`.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Alt+Shift+")?;
        match self {
            Self::Letter(c) => write!(f, "{c}"),
            Self::Enter => f.write_str("Enter"),
            Self::Space => f.write_str("Space"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BINDINGS, Command, Key};
    use std::collections::HashSet;

    #[test]
    fn every_key_and_command_is_bound_once() {
        let keys: HashSet<Key> = BINDINGS.iter().map(|(k, _)| *k).collect();
        let commands: HashSet<Command> = BINDINGS.iter().map(|(_, c)| *c).collect();
        assert_eq!(keys.len(), BINDINGS.len());
        assert_eq!(commands.len(), BINDINGS.len());
    }

    #[test]
    fn letters_are_uppercase_ascii() {
        for (key, _) in BINDINGS {
            if let Key::Letter(c) = key {
                assert!(c.is_ascii_uppercase(), "{c}");
            }
        }
    }

    #[test]
    fn keys_print_with_their_modifiers() {
        assert_eq!(Key::Letter('Q').to_string(), "Alt+Shift+Q");
        assert_eq!(Key::Enter.to_string(), "Alt+Shift+Enter");
    }
}
