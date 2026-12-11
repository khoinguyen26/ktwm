# Design: Rules Window

**Status: accepted, not implemented** (2026-12-11). Until it is built, `docs/configuration.md`,
`docs/controls.md` and `docs/security-and-privacy.md` describe ktwm as it is; they change with the
code.

## Goal

Add, move and remove [app rules](rules.md) without editing `config.toml` by hand or looking up
an executable's name with `ktwm list`. A window shows the nine workspaces as squares. Each square
holds the apps that open there and has a `+` to add one. Removing an app from a square removes its
rule.

Not in scope:

- other settings (hotkeys, gap, ratio, bar): the file still holds only rules;
- `class` and `windows = "all"` in the window: they are shown, kept, and edited in the file;
- reordering rules, or dragging apps between squares (remove and add instead);
- rules that pick a monitor (still deferred, [monitors.md](monitors.md#rules-that-name-a-monitor));
- window titles anywhere in the window;
- a CLI to edit rules (`ktwm rules add`): possible later, on the same editing code.

## What Spaceman does

Spaceman (macOS) has a Settings window with a Rules pane: app icons are dragged between workspace
cards and a Floating area. The window and its `spaceman config` / `rules` commands all edit
`config.toml` in place with `toml_edit`, so comments and order survive; a value set back to its
default deletes the key, and a comment directly above a deleted key goes with it. The agent reloads
the file when it changes on disk and keeps the last valid config if the new one is invalid.
Spaceman draws the window with its own Rust UI toolkit, in the menu-bar process.

ktwm takes the same model (the window edits the one file, in place, keeping comments) and draws
with GDI like the [bar](bar.md), so it needs no UI library.

## Decisions

From the discussion on 2026-12-11:

1. **The window draws its own squares** (workspaces 1–9, the remote workspace, and a "Never tile"
   strip for float rules). Clicking `+` adds an app; clicking `×` on an app removes its rule.
2. **The rest of the screen is dimmed and blocks clicks** while the window is open. Clicking the
   dimmed area, `Esc`, or the window's `×` closes it.
3. **Every change is saved at once**, as a safe write of the whole file. ktwm reloads the rules
   when the window closes.
4. **New rules apply to windows that are already open** when the window closes: a window of an app
   whose rule was added or changed moves to its workspace, as if moved with `Ctrl+Alt+Shift+N`.
5. **ktwm keeps tiling underneath** while the window is open, but ignores its hotkeys except pause,
   quit and the one that closes the window.
6. **No titles.** The app picker lists running apps by icon and executable name. A rule applies to
   every window of an executable, so a title would only help pick a window, not an app.
7. **ktwm writes the config file**, but only from this window, and only to edit the `[[rules]]`
   tables in place. This changes AGENTS.md › Privacy ("never writes it").
8. **`toml_edit`** is approved as a dependency, to edit in place and keep comments.

## What it looks like

```text
┌─ App rules ──────────────────────────────────────────────── × ┐
│  ┌─ 1 ───────────────┐ ┌─ 2 ───────────────┐ ┌─ 3 ───────────────┐
│  │ [■ Code.exe     ×]│ │                   │ │                   │
│  │                 + │ │                 + │ │                 + │
│  └───────────────────┘ └───────────────────┘ └───────────────────┘
│  ┌─ 4 ─ ...             ┌─ 5 ─ ...            ┌─ 6 ─ ...
│  ┌─ 7 ───────────────┐ ┌─ 8 ───────────────┐ ┌─ 9 ───────────────┐
│  │                   │ │ [■ ms-teams.exe ×]│ │ [■ olk.exe      ×]│
│  │                 + │ │                 + │ │ [■ OUTLOOK.EXE ·  │
│  │                   │ │                   │ │    rctrl_ren… ×]  │
│  └───────────────────┘ └───────────────────┘ └───────────────────┘
│  ┌─ Remote ──────────┐ ┌─ Never tile ──────────────────────────────┐
│  │                 + │ │ [■ Spotify.exe  ×]                      + │
│  └───────────────────┘ └───────────────────────────────────────────┘
│  C:\Users\you\AppData\Roaming\ktwm\config.toml                     │
└────────────────────────────────────────────────────────────────────┘
          (every monitor dimmed behind the window)
```

- **Chips:** an app's icon (when it is running; a generic icon otherwise, since a rule holds only
  the file name) and its executable. A rule with a `class` shows `exe · class`; one with
  `windows = "all"` adds `(all)`. One chip per rule, so an app with two rules shows twice.
- **Squares** grow a scroll if they hold more chips than fit; in practice a square holds one to
  three apps.
- **Colours** follow the bar: dark greys, white text. No light theme in the first version.
- **Size:** about 720 × 560 px at 100%, scaled with the monitor's DPI, centered on the focused
  monitor.
- The file's path at the bottom says which file the window edits (`--config` included).

## Opening and closing

- **Open:** a new tray menu item, `App rules…`, above `Pause`, and a new hotkey, `Alt+Shift+S`
  (free today). If the hotkey cannot be registered it is reported like the others; the tray item
  still works. Pressing the hotkey again closes the window.
- **Dim:** one window per monitor, ktwm's own, covering the whole monitor (taskbar included),
  black at about 40% opacity (`WS_EX_LAYERED`, `SetLayeredWindowAttributes`), topmost and not
  activatable. It swallows clicks; a click on it closes the rules window. It hides and moves no
  other app's window, so the window safety rules are unchanged.
- **The rules window** is a topmost popup above the dim, owned by ktwm's hidden window, and takes
  the focus (allowed: the user just pressed a key or clicked the tray). It stays until closed; it
  does not close when it loses focus.
- **Close:** `Esc`, its `×`, a click on the dim, the hotkey, or tray `App rules…` again. Then ktwm
  reloads the rules (as `Alt+Shift+R` does, without the full rescan), applies changed rules to
  open windows (below), and gives focus back to the window that had it, if it is still on screen.
- **Pause and quit** work while it is open: quit closes it and exits as usual (every edit is
  already saved); pause closes it first. While paused the window can still open; closing it only
  saves and reloads, and resuming places windows by the rules, as startup does.
- **Meanwhile:** windows that open, close or move underneath are tiled as usual. Other hotkeys do
  nothing until the window closes, so nothing behind the dim switches workspace.

## Adding an app

`+` on a square opens a list, inside the window, of the apps that have a window ktwm lists or
floats (not ignored windows, not ktwm itself), one entry per executable, by icon and name, sorted
by name. An app that already has a rule shows where it goes (`→ 8`, `→ never tile`).
`Browse for an app…` at the end opens the standard Open dialog (`*.exe`) for an app that is not
running; only the file name is kept.

`ApplicationFrameHost.exe` is left out of the list with a line saying why: every Store app runs in
it, so a rule would catch all of them ([compatibility](../compatibility.md#known-app-behaviors)).

Choosing an app in square T (a workspace, the remote workspace, or never tile):

| The file already has | Result |
|---|---|
| No rule for the app | A new `[[rules]]` table at the end: `exe` and `workspace = T` (or `float = true`) |
| A rule for the app without `class` | That rule is changed in place to T. Its comments stay; `windows` is dropped when T is never tile |
| Only rules with a `class` for the app | A new rule without `class` at the end. The class rules stay above it, so they still win for their windows |

So an app has at most one rule without `class`, and adding it to another square moves it. A rule
added at the end may come after a rule that already matches the app with a `class`; that is
intended, since narrow rules go first.

## Removing an app

`×` removes that rule's `[[rules]]` table, with the comment lines directly above it (up to a
blank line or the previous table). A comment set apart by a blank line stays. Windows the rule
placed stay where they are; a window that floated because of it tiles again when the window closes,
as it does today after `Alt+Shift+R`.

## The file

- **Which file:** the one ktwm reads: `%APPDATA%\ktwm\config.toml`, or the `--config` path.
- **No file:** the first change creates the folder and the file, starting with a comment line
  and `version = 1`.
- **Read before every change.** Each change reads the file again, applies the edit to what is
  there now, writes it, and redraws from the result. An edit made in Notepad while the window is
  open is kept, and the window shows it after the next change or when reopened.
- **Safe write:** the new content goes to `config.toml.tmp` in the same folder, then replaces the
  file in one rename. A crash leaves either the old file or the new one.
- **Only rules change.** The edit touches only `[[rules]]` tables (adding, changing `workspace`,
  `float` or `windows`, removing). Every other line, comment and blank line is written back as it
  was.
- **A file with errors** (as `ktwm config check` sees them) opens the window read-only: it shows
  the error and its line where the squares would be, and changes nothing. Fixing the file and
  reopening the window brings the squares back.
- **Checked after writing:** the new content is parsed with the same parser as at startup before
  it is written. If it fails (a bug), nothing is written and the window shows the error.

## Applying rules to open windows

When the window closes, ktwm compares the rules from before it opened with the rules now. A rule
counts as changed when its `exe`, `class` and target are new, or its target changed.

- For each changed **workspace** rule, the windows ktwm lists that the rule now matches (tiled or
  parked; not minimized or maximized ones) move to the target workspace on their own monitor, like
  `Ctrl+Alt+Shift+N`; parked if that workspace is hidden. With `windows = "first"` only one moves:
  the one highest in z-order, the same pick as at startup.
- A changed rule to the **remote workspace** moves the windows as a rule does when they open: they
  float there, and the monitor does not switch.
- **Never tile** rules apply as they do after `Alt+Shift+R` today: the windows float where they
  are, and parked ones come back on screen.
- Rules that did not change move nothing, so a window the user moved by hand stays where it is
  unless its app's rule was just edited.
- Focus: if a move parks the window that had focus, ktwm focuses the shown workspace, as after a
  scan.

## Architecture

- **Engine (platform-free, unit-tested):**
  - `src/engine/rules_edit.rs` (new): the edits above on a `toml_edit::DocumentMut`: add or move an
    app to a target, remove rule N, and the comment handling. Each returns the new text, which is
    then checked with `Rules::parse`.
  - `src/engine/rules_view.rs` (new): what the window shows: squares, chips, the picker's entries,
    and the layout (rects for squares, chips, `+`, `×`, the list) from the window size and DPI,
    with hit-testing. Painting stays in `win32`, so most of the window is testable.
  - `src/engine/model`: "rules changed": which listed windows move, from the old and new rules.
- **Win32 (`src/win32/rules_window.rs`, new):** the dim windows, the popup, painting with GDI
  (double-buffered to avoid flicker), mouse and keyboard input, app icons (`SHGetFileInfoW` on the
  process's full path, which `window.rs` already reads with `QueryFullProcessImageNameW`), and the
  Open dialog (`GetOpenFileNameW`, feature `Win32_UI_Controls_Dialogs`).
- **Threading:** the window is modeless, so it runs no modal loop of its own and its messages come
  through ktwm's message loop like the bar's. The Open dialog and the tray menu do run modal loops:
  they open from the window procedure, outside any borrow of the runtime, as `src/win32/alert.rs`
  does for message boxes. File reads and writes are small and local, so they happen on the main
  thread.
- **Its own windows are never tiled:** ktwm already skips its own process.
- **Hotkeys and tray:** `Command::RulesWindow` in `src/engine/command.rs` (`Alt+Shift+S`), the
  menu item in `src/engine/tray.rs`; the runtime drops other commands while the window is open.

## Safety and privacy

- **Restore:** unchanged. Moves made when the window closes are ordinary workspace moves; parking
  writes the recovery file first.
- **Writes:** ktwm now writes a second file, the user's config, only when the user changes a rule
  in this window. It holds what the user chose: executable and class names and targets. Never
  titles, never window handles.
- **Shows:** executable names and icons of running apps, on the user's own screen. Nothing is
  logged except, in a console, `ktwm: rules window: added ms-teams.exe -> 8` and the like.
- **No new kinds of access:** no hooks, no injection, no network. Icons come from the executables'
  files through the shell, as Explorer shows them.
- **Elevated apps:** an unelevated ktwm can read an elevated process's executable name and icon
  but cannot move its windows; such windows still float as `elevated`, whatever the rule says.

## Dependencies

`toml_edit` (approved 2026-12-11), without default features:

```toml
toml_edit = { version = "0.25", default-features = false, features = ["parse", "display"] }
```

`cargo tree` in a scratch crate next to ktwm's `toml` and `serde` (2026-12-11, `toml_edit`
0.25.21): it shares `toml_parser`, `toml_datetime` and `winnow` with `toml`, and adds five crates:
`toml_edit`, `toml_writer`, `indexmap`, `hashbrown`, `equivalent`. All are platform-free, so the
engine may use them.

New `windows` features: `Win32_UI_Controls_Dialogs` (the Open dialog). `SHGetFileInfoW` is in
`Win32_UI_Shell`, already used by the tray.

## Alternatives

- **A separate process** (`ktwm settings`) that edits the file and posts "reload" to ktwm. Keeps
  the window out of the window manager's process, but the dim, the hotkey and "apply to open
  windows" all need ktwm's state, so it would need a way to talk to ktwm. Rejected for now; the
  engine split keeps it possible.
- **Native Win32 controls** (list views, buttons). Less painting code, but they do not draw the
  squares, look dated next to the bar, and dark mode needs undocumented APIs.
- **A UI library** (Slint, egui) or **WebView2**. A modern look, but a large dependency for nine
  squares.
- **A CLI only** (`ktwm rules add/remove`, `ktwm rules pick`). The smallest change, but not what
  the user wants to use day to day. Still possible later on `rules_edit.rs`.
- **Saving on close** instead of on every change. One write, and a Cancel would be possible, but a
  crash or a quit with the window open loses the edits.

## Known limits

- Keyboard: `Esc` only. No Tab navigation and no screen-reader support in the first version (the
  window is painted, not built from controls).
- An app that is not running shows a generic icon.
- Rules with `class` or `windows = "all"` can be removed and moved, but are made in the file.

## Code changes

- `Cargo.toml`: `toml_edit`; the `Win32_UI_Controls_Dialogs` feature.
- Engine: `rules_edit.rs`, `rules_view.rs`, the "rules changed" step in the model, the new command
  and tray item.
- Win32: `rules_window.rs`; `runtime.rs` (open, close, drop commands while open, reload and apply
  on close); `tray.rs` (the item); `app.rs` (window classes).
- Docs, with the code: `AGENTS.md` (done with this note), `README.md`, `docs/configuration.md`
  (the window; ktwm writes the file), `docs/controls.md` (`Alt+Shift+S`, the tray item),
  `docs/security-and-privacy.md`, [tray.md](tray.md), [rules.md](rules.md), the `ktwm-setup`
  skill.

## Testing

- Engine unit tests:
  - editing: each row of [Adding an app](#adding-an-app); removing with and without a comment
    above; comments, blank lines and other tables kept byte for byte; a missing file; the result
    always passes `Rules::parse`;
  - the view: chips for rules with `class` and `all`; the picker (one entry per executable,
    `ApplicationFrameHost.exe` left out, `→ N` for apps with a rule); layout and hit-testing at
    100% and 150%;
  - applying: a new rule moves the first window only, or all with `all`; an unchanged rule moves
    nothing; minimized windows stay; a rule to a hidden workspace parks.
- Live, following the `live-window-test` skill, with `--config` on a scratch file and
  `--exit-after`: open the window from the hotkey and the tray; add Notepad to 3 with Notepad open
  on 1 and check it parks on 3 when the window closes; remove the rule; add a float rule; a file
  with an error opens read-only; two monitors at different scales; quit with the window open; then
  compare `ktwm list --rects` before and after.
