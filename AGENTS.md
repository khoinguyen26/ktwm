# ktwm Contributor Guide

This file is the engineering contract for ktwm, a small tiling window manager for Windows 11 written
in Rust. `README.md` and `docs/` describe user behavior; this file says how the code must be built.
The structure follows [Spaceman](https://github.com/anomalyco/spaceman) (a macOS tiling WM in Rust),
adapted to Win32 and kept deliberately small.

## Scope

- Goal: tile the normal app windows on each monitor (dwindle up to three, a two-row grid from
  four, or dwindle at every count on `Alt+Shift+T`), with nine workspaces per monitor shown on a
  bar where a left click on a number shows that workspace (`docs/design/bar.md`,
  `docs/design/clickable-bar.md`), plus a remote workspace where Remote Desktop and
  Hyper-V sessions float (`docs/design/remote-workspace.md`), driven by hotkeys, and always give
  windows back on pause, quit, or after a crash. Nothing more until that is solid.
- App rules: the config file (`docs/configuration.md`, `docs/design/rules.md`) holds app rules
  only: route an app's windows to a workspace, or float them. Rules match on executable and class,
  never on titles, and never override the ignore rules or `owned`. The built-in `REMOTE_APPS`
  list in `src/engine/classify.rs` stays at two apps, extended only after a discussion.
- Rules window (`docs/design/rules-window.md`, accepted 2026-12-11): ktwm's own window, opened
  from the tray or `Alt+Shift+S`, that shows workspaces as squares and adds, moves and removes app
  rules in the config file, with the rest of the screen dimmed. It edits rules only, never shows
  titles, and is the only UI besides the bar and the tray.
- Out of scope for the MVP (do not add without discussing first): virtual-desktop integration, any
  UI beyond the workspace bar and the rules window (other clicks on the bar, titles, widgets),
  animations, other settings in the config file or the rules window (hotkeys, gap, ratio, bar),
  rules that pick a monitor, mouse-drag reordering, tray menu items beyond the rules window,
  pause and quit, auto-update.
- Status: pre-MVP. `docs/` describe the planned MVP; code must match them, and they must be updated
  in the same change when the behavior differs.

## Working Here

- Read `docs/roadmap.md` first: what is done, what comes next, the live checks still owed, and the
  decisions that shape future work. Update it in the same change as the work it describes.
- Run `scripts/check.ps1` before calling a change done, and say that you ran it.
- Running ktwm moves the user's real windows. Follow the `live-window-test` skill
  (`.claude/skills/live-window-test/SKILL.md`) before launching anything that applies window
  positions; prefer unit tests, `ktwm-cli list` and `ktwm-cli --dry-run` first.
- Win32 gotchas live in the `win32-windowing` skill (`.claude/skills/win32-windowing/SKILL.md`);
  read it before touching `src/win32/`. Verify `windows` crate signatures against the pinned
  version's docs, not memory.
- Code shape: keep Rust files under 800 non-test lines (1,500 hard cap; `scripts/check.ps1`
  enforces it). When a module grows a family (`x.rs` + 2 or more `x_*.rs`), move it into `x/`.

## Architecture

- One package: a library (`src/lib.rs`) and two binaries: `ktwm` (`src/main.rs`; no console:
  only the window manager, what users run and start with Windows) and `ktwm-cli`
  (`src/bin/ktwm-cli.rs`; console: the CLI and foreground runs that print what they do;
  `docs/design/tray.md`). Two layers:
  - `src/engine/`: platform-free logic on plain data: the window model, layout
    (`n windows + area + ratio + gap -> rects`), eligibility classification from a `WindowFacts`
    struct, and the event-to-action state machine. No `windows` crate imports, no `unsafe`; fully
    unit-tested and runnable on any target. (Not named `core`: that clashes with Rust's `core`
    crate.)
  - `src/win32/`: the only place that calls Win32. It gathers `WindowFacts`, translates WinEvents
    and hotkeys into engine events, and applies the rects that the engine decides on. Every
    `unsafe` block lives here, behind safe functions.
- `win32::run` (called by both binaries) wires them: set DPI awareness, create the hidden top-level
  window, register hotkeys and WinEvent hooks, add the tray icon, run the message loop.
- The engine identifies windows by a `WindowId` newtype, not `HWND`; only `src/win32/` converts
  between them.

## Thread And FFI Invariants

- Single-threaded: the main thread owns the message loop, the WinEvent hooks
  (`WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS`), the hotkeys, and all WM state. Hook
  callbacks run on that thread through the message loop.
- Callbacks only record: a WinEvent callback filters (top-level window, `OBJID_WINDOW`,
  `CHILDID_SELF`) and queues an engine event, then returns. Re-tiling happens after coalescing (a short
  `SetTimer` debounce), never inside the callback.
- Never hold a `RefCell` borrow (or any lock) across a Win32 call: calls such as `SendMessage` pump
  sent messages and can re-enter a callback. Message boxes and the tray menu run modal loops that
  dispatch ktwm's own messages: open them only from the window procedure, outside any borrow
  (`src/win32/alert.rs`).
- Never block the message loop: no `thread::sleep`, no synchronous cross-process `SendMessage` to
  other apps' windows. Move windows with `SetWindowPos(..., SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE |
  SWP_NOZORDER)` so a hung app cannot freeze ktwm.
- Other threads (the console Ctrl+C handler, a panic hook) never touch WM state; they post a message
  to the main thread (`PostThreadMessageW`) and let it restore windows.
- No DLL injection, no in-context hooks (`WINEVENT_INCONTEXT`), no global `SetWindowsHookEx` hooks
  except a future `WH_KEYBOARD_LL` that has been discussed first, no undocumented COM interfaces
  (such as `IVirtualDesktopManagerInternal`) without a design discussion.
- Crate-wide `unsafe_code = "deny"`; `src/win32/` opts in with `#[allow(unsafe_code)]`, and every
  `unsafe` block carries a `// SAFETY:` comment (`clippy::undocumented_unsafe_blocks = "deny"`).

## Window Safety Invariants

- Restore on exit: record each window's `WINDOWPLACEMENT` when ktwm first manages it. Pause, quit
  (hotkey, Ctrl+C, console close, `WM_ENDSESSION`), and panic all restore every managed window to
  its recorded placement before exiting.
- Never hide (`SW_HIDE`), cloak, or minimize another app's window (ktwm's own bars are hidden on
  pause). The only off-screen move is parking a
  hidden workspace's window (`src/win32/place.rs`), and it must write the recovery file
  (`%LOCALAPPDATA%\ktwm\parked.tsv`, `docs/recovery.md`) before the window moves; unparking and
  restoring update it. The next startup and `ktwm-cli recover` bring parked windows back after a crash,
  so recovery-file changes need tests and docs.
- Parked windows are moved only by ktwm: location events for them never re-tile or reassign them,
  and a full scan keeps them on their workspace wherever it sees them.
- Never tile what we cannot safely control: skip cloaked, tool, no-activate, and owned (dialog)
  windows, our own process, the shell (`Progman`, `WorkerW`, `Shell_TrayWnd`,
  `Shell_SecondaryTrayWnd`), and windows we fail to move (elevated windows under UIPI). Unsure means
  float, never force.
- User intent wins: a window the user maximizes, minimizes, or makes full-screen while ktwm runs
  leaves the layout until it is restored; ktwm never fights it.
- Windows already maximized at a full scan (startup, `Alt+Shift+R`) are adopted: un-maximized and
  tiled (`Context::Scan` in `src/engine/classify.rs`). Record the placement *before*
  un-maximizing, so pause and quit maximize them again.
- The quit hotkey must register. If it cannot, ktwm reports the conflict and exits without moving
  any window; other failed hotkeys are reported but do not stop tiling.
- Ignore our own writes: remember the rect last applied per window, so the resulting location events
  do not trigger another re-tile.

## Privacy And Security Invariants

- Window titles are read only in memory (for example, to skip untitled helper windows). They never
  go into logs, `ktwm-cli list` output, `--dry-run` output, test fixtures, or bug reports; identify
  windows by HWND, process executable name, and class name.
- No network access, no telemetry. The only state ktwm writes is the recovery file, which exists
  only while windows are parked and never holds titles, and the user's config file, which it
  writes only when the user changes a rule in the rules window: in place with `toml_edit`, keeping
  every other line and comment, through a temporary file and a rename, and checked with the same
  parser before it is written.
- ktwm runs unelevated by default. Running as administrator to manage elevated windows is the
  user's explicit choice and must be documented, not automatic.

## Verification And Live-Test Safety

- Prefer `engine` unit tests. Every layout or classification change gets a focused test.
- Before any live run: no other window manager (komorebi, GlazeWM, PowerToys FancyZones) is
  running, the user has agreed to their windows being rearranged, and only disposable windows are
  open, or the user has confirmed there is no unsaved work.
- Live runs use `--exit-after <secs>` so ktwm quits and restores on its own; check positions before
  and after (`ktwm-cli list --rects`) to prove restoration.

## Rust Conventions

- Edition 2024; toolchain pinned in `rust-toolchain.toml`.
- `Cargo.toml` carries:

  ```toml
  [lints.rust]
  unsafe_code = "deny"
  unsafe_op_in_unsafe_fn = "deny"
  unused_must_use = "deny"

  [lints.clippy]
  undocumented_unsafe_blocks = "deny"
  dbg_macro = "deny"
  unwrap_used = "warn"
  expect_used = "warn"
  todo = "warn"
  let_underscore_must_use = "deny"
  ```

- Errors: return `windows::core::Result` or a small error enum from `src/win32/`; log and skip a
  single bad window rather than aborting the loop.
- Dependencies: `windows` (official Microsoft crate), plus `serde` and `toml` for the config file
  (approved 2026-12-10) and `toml_edit` for the rules window (approved 2026-12-11). Ask before
  adding others; keep feature lists minimal.

## Documentation Rules

- Update `README.md` and `docs/` in the same change whenever hotkeys, CLI flags, window
  eligibility, recovery behavior, privacy output, or compatibility change. Check every key and
  command against the source.
- `docs/configuration.md` documents every config key; update it with any change to the file's
  format or to how rules apply.
