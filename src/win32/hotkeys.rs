//! Registers [`BINDINGS`] as global hotkeys on ktwm's hidden window. Hotkey id `i + 1` is
//! `BINDINGS[i]`.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    UnregisterHotKey, VK_OEM_COMMA, VK_OEM_PERIOD, VK_RETURN, VK_SPACE,
};

use crate::engine::{BINDINGS, Binding, Command, Key, Modifiers};

/// Registers every hotkey. Returns the ones that failed (usually taken by another app) with the
/// reason; the others stay registered.
pub fn register(window: HWND) -> Vec<(Binding, String)> {
    let mut failed = Vec::new();
    for (id, binding) in (1..).zip(BINDINGS.iter()) {
        // SAFETY: plain values; WM_HOTKEY is posted to `window`.
        let result = unsafe {
            RegisterHotKey(
                Some(window),
                id,
                modifiers(binding.modifiers) | MOD_NOREPEAT,
                vk(binding.key),
            )
        };
        if let Err(err) = result {
            failed.push((*binding, err.message()));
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

/// The `WM_HOTKEY` id of `command` (the tray menu posts it to run a command as its hotkey does).
#[must_use]
pub fn id_of(command: Command) -> Option<usize> {
    BINDINGS
        .iter()
        .position(|binding| binding.command == command)
        .map(|i| i + 1)
}

/// The command for a `WM_HOTKEY` id.
#[must_use]
pub fn command(id: usize) -> Option<Command> {
    id.checked_sub(1)
        .and_then(|i| BINDINGS.get(i))
        .map(|binding| binding.command)
}

const fn modifiers(modifiers: Modifiers) -> HOT_KEY_MODIFIERS {
    match modifiers {
        Modifiers::AltShift => HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_SHIFT.0),
        Modifiers::CtrlAltShift => HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0),
    }
}

fn vk(key: Key) -> u32 {
    match key {
        // Letters and main-row digits share their ASCII codes with their virtual-key codes.
        Key::Letter(c) => u32::from(c),
        Key::Digit(d) => u32::from(b'0' + d),
        Key::Enter => u32::from(VK_RETURN.0),
        Key::Space => u32::from(VK_SPACE.0),
        // The `,` and `.` keys on any keyboard layout.
        Key::Comma => u32::from(VK_OEM_COMMA.0),
        Key::Period => u32::from(VK_OEM_PERIOD.0),
    }
}
