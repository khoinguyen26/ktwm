# Design: Tray Icon and Running Without a Console

**Status: accepted and implemented; live tests pending.** The user-facing behaviour is in `docs/controls.md` (Running ktwm);
this page keeps the reasoning.

## Goal

Run ktwm all day without a console window: start it with Windows, see that it is running, and
pause or quit it with the mouse. Every way out still restores windows.

Not in scope (AGENTS.md › Scope): menu items other than pause and quit, notifications or balloon
tips, a settings window (later accepted as the [rules window](rules-window.md), with an
`App rules…` menu item), a log file, ktwm writing its own startup entry, auto-update.

## Decisions so far

1. **Two binaries** from the one package: `ktwm.exe` (no console: only the window manager) and
   `ktwm-cli.exe` (console: the CLI and foreground runs). They were first `ktwmw.exe` and
   `ktwm.exe`, like `pythonw`/`python`; on 2026-12-11 they were renamed so the program users
   download and run is plain `ktwm.exe`, with the console one for troubleshooting.
2. **No diagnostics without a console.** `ktwm.exe` writes no log; to see what ktwm is doing, run
   `ktwm-cli.exe` in a console. Errors the user must act on appear in a message box (below).
3. **A real app icon**, drawn by the user, used for the tray and as the executables' icon.
4. **Start with Windows is a documented shortcut** in the Startup folder, pointing at
   `ktwm.exe`. ktwm never creates it, so the recovery file stays the only thing ktwm writes.

## Why two binaries

What the console does today, and what replaces it in `ktwm.exe`:

| Today | Without a console |
| --- | --- |
| `eprintln!` messages: startup summary, hotkey conflicts, config errors, diagnostics | Errors to act on in a message box; the rest is dropped (Rust's stdio ignores a missing handle) |
| Ctrl+C or closing the console restores and quits | The tray menu's Quit, the hotkey, sign-out and the panic hook, which already work |
| A second copy fails on the quit hotkey and prints why | A message box says ktwm is already running |
| CLI commands print and the shell waits for them | Stay in `ktwm-cli.exe` |

Alternatives:

- **One exe without a console that attaches to its parent's console** for CLI commands. The
  shell does not wait for a windows-subsystem program: the prompt returns before `ktwm list`
  prints, and cmd loses its exit code. That breaks the CLI, which the live-test procedure uses.
- **The console exe hides its own console** at startup. A terminal window (or Windows Terminal
  tab) flashes at every login.

## The second binary

`src/main.rs`, with `#![windows_subsystem = "windows"]`, calls the same `win32::run` as
`ktwm-cli.exe`. It takes `--config PATH` and `--exit-after SECS` (the latter for live tests);
`--dry-run` prints rects, which would go nowhere, so `ktwm.exe` refuses it and points at
`ktwm-cli.exe --dry-run`. CLI subcommands are refused the same way. A usage error is a message box.

`ktwm-cli.exe` keeps everything it does today, and shows the tray icon too: one code path, and a
mouse way to quit a console run.

## Errors to act on

`win32::run` reports through a small sink instead of `eprintln!` for these messages: the console
binary prints them, `ktwm.exe` shows them in a message box (`MB_ICONWARNING`, title `ktwm`):

| When | Message box, then |
| --- | --- |
| ktwm is already running (`win32::is_running`, checked first) | exit; nothing moved |
| The quit hotkey is taken by another app | exit; nothing moved (unchanged rule) |
| Other hotkeys are taken | keep running; the box lists them |
| `--config PATH` names a missing file, or startup fails (hooks, window) | exit; nothing moved |
| The config file has an error, at startup or on `Alt+Shift+R` | keep running without rules (unchanged) |

Everything else (the startup summary, `restored N windows`, rules applied, monitor moves,
`will not shrink below`) stays console-only.

A message box runs a modal loop that keeps dispatching ktwm's messages, so it must never open
while the runtime is borrowed (AGENTS.md › Thread and FFI invariants). Once the loop is running,
the sink queues the text and posts a message to ktwm's window, which shows the box from the
window procedure outside any borrow. One box at a time; messages queued meanwhile join the next.

## The tray icon

- **Added** at startup with `Shell_NotifyIconW(NIM_ADD)` on ktwm's hidden window, identified by
  window and `uID` (not a GUID, which Windows ties to the executable's path), with
  `NOTIFYICON_VERSION_4`. Tooltip `ktwm`, or `ktwm (paused)`.
- **Menu**, on left or right click: `Pause` / `Resume` with `Alt+Shift+P` beside it, a separator,
  then `Quit` with `Alt+Shift+Q`. The key names come from the hotkey table. Choosing an item posts
  that command's `WM_HOTKEY` to ktwm's window, so it takes exactly the hotkey's path (including the
  retry when the runtime is busy). The menu opens with `TrackPopupMenu` after
  `SetForegroundWindow` on ktwm's own window (otherwise it does not close when you click away),
  from the window procedure outside any borrow.
- **Paused**: the icon stays (it is how you resume with the mouse); the bars hide as today.
  The same icon is shown; only the tooltip says `ktwm (paused)`. A paused icon may come later.
- **Explorer restarts** or **starts after ktwm** (at login, ktwm may start before the taskbar
  exists): ktwm registers the `TaskbarCreated` message and adds the icon again when it arrives.
  A failed `NIM_ADD` at startup is not an error.
- **Removed** (`NIM_DELETE`) on every exit path, including after the panic hook restores windows.
  If ktwm is killed, Windows leaves a dead icon until the pointer passes over it; documented.
- **Size**: the small-icon size for the taskbar's DPI (16 px at 100%, 20 at 125%, 24 at 150%),
  loaded with `LoadImageW` from the executable's icon group, and loaded again on `WM_DPICHANGED`
  and `TaskbarCreated`.
- **Explorer is called synchronously**: `Shell_NotifyIconW` waits for Explorer. It is the only
  way to own a tray icon, and ktwm calls it only on add, pause, scale change and exit, never per
  window event.

## The app icon

The user's `.ico` lives at `assets/ktwm.ico`: one file of PNG images at 16, 24, 32, 48, 64 and
256 px. 20 and 40 px (125% and 250% small icons) may be added later; until then Windows scales
the 24 px image down for the tray at 125%. It becomes icon resource 1 of both executables, so Explorer, Task Manager and the
Startup shortcut show it, and the tray loads it from the module at runtime.

Embedding it needs a resource compiled into the binaries. Options:

- **`build.rs` writes the `.res` file itself** from the `.ico` (an icon group plus one icon per
  image; about 60 lines of plain Rust) and passes it to the MSVC linker, which accepts `.res`
  files as input (`cargo:rustc-link-arg-bins`). No new dependency, no Windows SDK tool.
  **Chosen** (2026-12-10).
- **The `embed-resource` build dependency**, which runs the SDK's `rc.exe` on a one-line `.rc`
  file. Less of our own code, but a new dependency (needs approval) and the SDK on every build
  machine.
- **`include_bytes!` and `CreateIconFromResourceEx`** at runtime: no build step, but only the
  tray gets the icon; the executables keep the generic one.

`build.rs` includes `src/icon_res.rs` (`#[path]`; since renamed `src/res.rs`, which also writes
version information: [release.md](release.md)), which the library compiles only for its
tests; it writes `ktwm.res` to `OUT_DIR` for MSVC targets and does nothing elsewhere, so the engine
still builds anywhere.

## Start with Windows

Documented in `README.md`, `docs/controls.md` and the `ktwm-setup` skill: a shortcut to
`ktwm.exe` in the Startup folder (`shell:startup`), with a PowerShell snippet to create it and
the instruction to delete it to stop. It runs ktwm unelevated, as AGENTS.md requires.

Alternatives, not chosen: the per-user `Run` registry key (same effect, harder to see), Task
Scheduler (can delay the start or run elevated without a prompt; elevation stays the user's
documented choice), or a `ktwm startup on|off` command (ktwm would write outside the recovery
file).

## Safety and privacy

- Restore on exit is unchanged; Quit in the menu takes the hotkey's path.
- No new state on disk, no network. The tooltip and menu carry no window titles.
- The menu is ktwm's own window: no hooks, no injection.

## Code changes

- `src/main.rs`: the windowless entry point (Cargo finds it; no `[[bin]]` entry needed);
  `src/cli.rs`: its flags (`RunOptions::parse_windowless`).
- `src/alerts.rs`: the platform-free alert queue; `src/win32/alert.rs`: printing, posting and the
  message box; `src/engine/tray.rs`: the menu's items and the tooltip.
- `src/win32/tray.rs`: add, re-add, remove, the menu, the icon loading.
- `src/win32/app.rs`: the "already running" check, the tray callback and `TaskbarCreated`
  messages, removing the icon on exit and after a panic.
- `build.rs` and `assets/ktwm.ico`: the icon resource.
- `windows` features: `Win32_UI_Shell` (`Shell_NotifyIconW`); the rest is in features ktwm
  already uses.
- Docs: `AGENTS.md` (two binaries; the tray is in scope), `README.md`, `docs/controls.md`,
  `docs/recovery.md` (Ctrl+C applies to `ktwm-cli.exe`; the tray's Quit), `docs/security-and-privacy.md`
  (logs only in a console), `docs/development.md`, and the `ktwm-setup` skill.

## Testing

- Unit tests: `ktwm.exe` flag parsing and refusals, the menu's labels from the hotkey table, the
  alert queue, and (with the icon) the `.res` writer (directory and image offsets for a sample
  `.ico`).
- A panic in ktwm's window procedure aborts the process after the panic hook restores windows
  and removes the icon; `ktwm.exe` shows no box for it (a box in the panic hook would dispatch
  messages into a half-unwound runtime). The icon disappearing is the sign.
- Live, bounded runs (live-window-test skill): `ktwm.exe --exit-after` shows the icon and
  restores windows; Pause and Quit from the menu; a second copy shows "already running";
  Explorer restart brings the icon back; a config error shows a box and tiling continues;
  sign out and back in with the Startup shortcut.

## Live test (2026-12-10)

Run 1: `ktwm.exe --exit-after 90` with three Notepad windows and the user's apps open. The user
saw the tray icon and its `ktwm` / `ktwm (paused)` tooltip, used the menu's Pause, Resume and
Quit, and a second `ktwm.exe` showed the "already running" box without moving anything. Every
window was back at its recorded frame afterwards, and no recovery file was left.

Run 2: `ktwm.exe --exit-after 30 --config <file with workspace = 12>`. The user saw the box
naming the line; tiling went on without rules while it was open, and `--exit-after` quit and
restored cleanly with the box still up.

Run 3: `ktwm.exe --exit-after 60`, Explorer killed while it ran (Windows restarted it). The
icon was gone for about 3 s and came back on `TaskbarCreated` (checked with
`Shell_NotifyIconGetRect`); at exit it was removed. All app windows were back at their recorded
frames; the one File Explorer window closed with Explorer, as it always does.

Still to run: sign-in with the Startup shortcut (the user, at a convenient time).
