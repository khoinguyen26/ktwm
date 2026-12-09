//! Registers [`BINDINGS`] as global hotkeys on ktwm's hidden window. Hotkey id `i + 1` is
//! `BINDINGS[i]`.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_RETURN, VK_SPACE,
};

use crate::engine::{BINDINGS, Command, Key};

/// Registers every hotkey. Returns the ones that failed (usually taken by another app) with the
/// reason; the others stay registered.
pub fn register(window: HWND) -> Vec<(Key, Command, String)> {
    let mut failed = Vec::new();
    for (id, (key, command)) in (1..).zip(BINDINGS) {
        // SAFETY: plain values; WM_HOTKEY is posted to `window`.
        let result = unsafe {
            RegisterHotKey(
                Some(window),
                id,
                MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                vk(key),
            )
        };
        if let Err(err) = result {
            failed.push((key, command, err.message()));
        }
    }
    failed
}

/// Unregisters every hotkey; ids that never registered fail harmlessly.
pub fn unregister(window: HWND) {
    for id in (1..).take(BINDINGS.len()) {
        // SAFETY: plain values.
        let _not_registered = unsafe { UnregisterHotKey(Some(window), id) }.is_err();
    }
}

/// The command for a `WM_HOTKEY` id.
#[must_use]
pub fn command(id: usize) -> Option<Command> {
    id.checked_sub(1)
        .and_then(|i| BINDINGS.get(i))
        .map(|&(_, command)| command)
}

fn vk(key: Key) -> u32 {
    match key {
        Key::Letter(c) => u32::from(c),
        Key::Enter => u32::from(VK_RETURN.0),
        Key::Space => u32::from(VK_SPACE.0),
    }
}
