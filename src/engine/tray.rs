//! What the tray icon shows (`docs/design/tray.md` › The tray icon): its tooltip and its menu,
//! whose items run the same commands as their hotkeys.

use super::command::{BINDINGS, Command};

/// The tray icon's tooltip.
#[must_use]
pub const fn tooltip(paused: bool) -> &'static str {
    if paused { "ktwm (paused)" } else { "ktwm" }
}

/// One menu entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MenuItem {
    /// Runs `command`. `label` is the text with its hotkey after a tab, which Windows aligns
    /// to the right of the menu.
    Command {
        command: Command,
        label: String,
    },
    Separator,
}

/// The tray menu: the rules window, pause or resume, then quit.
#[must_use]
pub fn menu(paused: bool) -> Vec<MenuItem> {
    let item = |command, text: &str| {
        let key = BINDINGS
            .iter()
            .find(|b| b.command == command)
            .map(ToString::to_string);
        let label = match key {
            Some(key) => format!("{text}\t{key}"),
            None => text.to_owned(),
        };
        MenuItem::Command { command, label }
    };
    vec![
        item(Command::RulesWindow, "App rules…"),
        item(Command::Pause, if paused { "Resume" } else { "Pause" }),
        MenuItem::Separator,
        item(Command::Quit, "Quit"),
    ]
}

#[cfg(test)]
mod tests {
    use super::{MenuItem, menu, tooltip};
    use crate::engine::Command;

    fn labels(items: &[MenuItem]) -> Vec<&str> {
        items
            .iter()
            .map(|item| match item {
                MenuItem::Command { label, .. } => label.as_str(),
                MenuItem::Separator => "-",
            })
            .collect()
    }

    #[test]
    fn the_menu_offers_the_rules_window_pause_then_quit_with_their_hotkeys() {
        assert_eq!(
            labels(&menu(false)),
            [
                "App rules…\tAlt+Shift+S",
                "Pause\tAlt+Shift+P",
                "-",
                "Quit\tAlt+Shift+Q"
            ]
        );
    }

    #[test]
    fn paused_the_menu_offers_resume_on_the_same_key() {
        let items = menu(true);
        assert_eq!(
            labels(&items),
            [
                "App rules…\tAlt+Shift+S",
                "Resume\tAlt+Shift+P",
                "-",
                "Quit\tAlt+Shift+Q"
            ]
        );
        assert!(matches!(
            items.get(1),
            Some(MenuItem::Command {
                command: Command::Pause,
                ..
            })
        ));
    }

    #[test]
    fn the_tooltip_says_when_ktwm_is_paused() {
        assert_eq!(tooltip(false), "ktwm");
        assert_eq!(tooltip(true), "ktwm (paused)");
    }
}
