//! The recovery file, `%LOCALAPPDATA%\ktwm\parked.tsv`, and `ktwm-cli recover` (`docs/recovery.md`).
//!
//! While windows are parked off-screen, the file lists each one with the placement it had before
//! ktwm first moved it. A clean exit restores them and deletes the file; after a crash,
//! `ktwm-cli recover` (or the next `ktwm` start) puts them back.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsHungAppWindow, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
    SWP_NOZORDER, SetWindowPos, WINDOWPLACEMENT, WINDOWPLACEMENT_FLAGS,
};
use windows::core::{PCWSTR, w};

use super::monitors::monitors;
use super::place::set_placement;
use super::window::{identity, is_alive, scan, window_rect};
use super::{hwnd, rect};
use crate::engine::park::{from_file, to_file};
use crate::engine::{
    Context, Decision, ParkedRecord, Rect, Rules, SavedPlacement, classify, off_screen,
};

/// Where the recovery file lives; `None` if `%LOCALAPPDATA%` is not set.
#[must_use]
pub fn path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("ktwm").join("parked.tsv"))
}

/// Replaces the file with `records` (through a temporary file and a rename, so a crash leaves
/// the old or the new file, never half of one), or deletes it when `records` is empty. Failures
/// are reported, not fatal: parking still works, only crash recovery loses the file.
pub fn save(records: &[ParkedRecord]) {
    let Some(path) = path() else {
        eprintln!("ktwm: LOCALAPPDATA is not set; no recovery file is kept");
        return;
    };
    if records.is_empty() {
        delete(&path);
        return;
    }
    let temp = path.with_extension("tmp");
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&temp, to_file(records)))
        .and_then(|()| fs::rename(&temp, &path));
    if let Err(err) = written {
        eprintln!("ktwm: could not write {}: {err}", path.display());
    }
}

fn delete(path: &PathBuf) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => eprintln!("ktwm: could not delete {}: {err}", path.display()),
    }
}

/// The records in the file, or `None` when there is no file.
fn load() -> Option<Vec<ParkedRecord>> {
    let path = path()?;
    match fs::read_to_string(&path) {
        Ok(text) => Some(from_file(&text)),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            eprintln!("ktwm: could not read {}: {err}", path.display());
            Some(Vec::new())
        }
    }
}

/// Whether a ktwm window manager is running (its hidden window exists).
#[must_use]
pub fn is_running() -> bool {
    // SAFETY: static class name, no window name; returns a handle or an error.
    unsafe { FindWindowW(w!("ktwm"), PCWSTR::null()) }.is_ok_and(|h| !h.is_invalid())
}

/// What [`recover`] brought back.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Recovered {
    /// Windows listed in the recovery file, restored to their original placement.
    pub from_file: usize,
    /// Other app windows found entirely off-screen, moved onto the primary monitor.
    pub off_screen: usize,
}

/// Restores every window in the recovery file that still exists (same handle, process,
/// executable and class), deletes the file, then moves any other app window that lies entirely
/// outside every monitor onto the primary monitor. Minimized, hidden and cloaked windows (such
/// as those on other virtual desktops) are left alone.
pub fn recover() -> Recovered {
    let mut recovered = Recovered::default();
    if let Some(records) = load() {
        for record in &records {
            if restore_record(record) {
                recovered.from_file += 1;
            }
        }
        if let Some(path) = path() {
            delete(&path);
        }
    }

    let monitors = monitors();
    let bounds: Vec<Rect> = monitors.iter().map(|m| m.bounds).collect();
    let Some(primary) = monitors.first().map(|m| m.work_area) else {
        return recovered;
    };
    // Rules only float or route windows; they never change which ones are ignored.
    let stray = scan(&monitors).into_iter().filter(|s| {
        !matches!(
            classify(&s.facts, Context::Scan, &Rules::NONE),
            Decision::Ignore(_)
        ) && off_screen(s.facts.frame, &bounds)
    });
    for (step, window) in (0..).zip(stray) {
        let outer = window_rect(hwnd(window.id));
        let offset = 32 * (step % 10);
        let (w, h) = (outer.w.min(primary.w), outer.h.min(primary.h));
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
        let (x, y) = (primary.x + offset, primary.y + offset);
        // SAFETY: plain values; the move is posted to the window's own thread.
        match unsafe { SetWindowPos(hwnd(window.id), None, x, y, w, h, flags) } {
            Ok(()) => recovered.off_screen += 1,
            Err(err) => eprintln!("ktwm: could not move {}: {}", window.id, err.message()),
        }
    }
    recovered
}

/// Restores one recorded window if it is still the same window.
fn restore_record(record: &ParkedRecord) -> bool {
    let id = record.window;
    if !is_alive(id) {
        return false;
    }
    let (pid, exe, class) = identity(id);
    if pid != record.pid || exe.as_deref() != Some(record.exe.as_str()) || class != record.class {
        eprintln!("ktwm: {id} is now a different window; not restored");
        return false;
    }
    let handle = hwnd(id);
    // SAFETY: reads window state only. SetWindowPlacement waits for the window's thread, so hung
    // windows are skipped rather than freezing ktwm.
    if unsafe { IsHungAppWindow(handle) }.as_bool() {
        eprintln!("ktwm: {id} is not responding; not restored");
        return false;
    }
    let placement = to_placement(&record.placement);
    match set_placement(handle, &placement) {
        Ok(()) => true,
        Err(err) => {
            eprintln!("ktwm: could not restore {id}: {}", err.message());
            false
        }
    }
}

/// A `WINDOWPLACEMENT` as plain numbers, for the file.
#[must_use]
pub fn to_saved(p: &WINDOWPLACEMENT) -> SavedPlacement {
    SavedPlacement {
        flags: p.flags.0,
        show: p.showCmd,
        min: (p.ptMinPosition.x, p.ptMinPosition.y),
        max: (p.ptMaxPosition.x, p.ptMaxPosition.y),
        normal: rect(p.rcNormalPosition),
    }
}

fn to_placement(s: &SavedPlacement) -> WINDOWPLACEMENT {
    let n = s.normal;
    WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        flags: WINDOWPLACEMENT_FLAGS(s.flags),
        showCmd: s.show,
        ptMinPosition: POINT {
            x: s.min.0,
            y: s.min.1,
        },
        ptMaxPosition: POINT {
            x: s.max.0,
            y: s.max.1,
        },
        rcNormalPosition: RECT {
            left: n.x,
            top: n.y,
            right: n.right(),
            bottom: n.bottom(),
        },
    }
}
