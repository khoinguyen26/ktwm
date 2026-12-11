//! App icons for the rules window: read from each running app's executable through the shell,
//! as Explorer shows them, at the size for the window's DPI. An app that is not running has
//! only its file name in a rule, so it gets the generic application icon.

use std::collections::HashMap;

use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, IDI_APPLICATION, LoadIconW};
use windows::core::HSTRING;

/// Icons by executable name in lower case. Dropping it destroys them.
#[derive(Default)]
pub struct Icons {
    set: IconSet,
    size: u32,
}

/// The handles of [`Icons`], copied out for painting, which holds no borrow. Valid until the
/// [`Icons`] they came from is dropped.
#[derive(Clone, Default)]
pub struct IconSet {
    icons: HashMap<String, HICON>,
    /// The system's generic application icon: shared, never destroyed.
    generic: Option<HICON>,
}

impl IconSet {
    /// The icon for `exe`: its own if it was loaded, else the generic one.
    pub fn get(&self, exe: &str) -> Option<HICON> {
        self.icons
            .get(&exe.to_ascii_lowercase())
            .copied()
            .or(self.generic)
    }
}

impl Icons {
    /// Loads the icon of each `(exe, full path)` at `size` pixels.
    pub fn load(apps: &[(String, Option<String>)], size: u32) -> Self {
        // SAFETY: a system icon; no module.
        let generic = unsafe { LoadIconW(None, IDI_APPLICATION) }.ok();
        let mut icons = Self {
            set: IconSet {
                icons: HashMap::new(),
                generic,
            },
            size,
        };
        for (exe, path) in apps {
            if let Some(path) = path {
                icons.add(exe, path);
            }
        }
        icons
    }

    /// Loads `exe`'s icon from `path`, unless it has one already.
    pub fn add(&mut self, exe: &str, path: &str) {
        let key = exe.to_ascii_lowercase();
        if self.set.icons.contains_key(&key) {
            return;
        }
        let mut icon = HICON::default();
        let path = HSTRING::from(path);
        // The size goes in the low word for the large icon; no small icon is asked for.
        // SAFETY: `path` is a live string; writes one icon handle into `icon`, destroyed in drop.
        let result =
            unsafe { SHDefExtractIconW(&path, 0, 0, Some(&raw mut icon), None, self.size) };
        if result.is_ok() && !icon.is_invalid() {
            self.set.icons.insert(key, icon);
        }
    }

    /// The handles, for one paint.
    pub fn set(&self) -> IconSet {
        self.set.clone()
    }
}

impl Drop for Icons {
    fn drop(&mut self) {
        for (_, icon) in self.set.icons.drain() {
            // SAFETY: an icon this struct extracted and owns; no longer drawn.
            let _gone = unsafe { DestroyIcon(icon) }.is_err();
        }
    }
}
