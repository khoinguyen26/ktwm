# Design: Remote Workspace

**Status: accepted and implemented** (2026-12-10); the live test is still to do (see
[Risks to check live](#risks-to-check-live)). The user-facing behaviour is documented in
`docs/controls.md` (Remote workspace), `docs/compatibility.md` and `docs/recovery.md`; this page
keeps the reasoning. Where they differ, those docs and the code win.

## Goal

Remote Desktop (`mstsc.exe`) and Hyper-V VM Connection (`vmconnect.exe`) windows tile badly. This
design gives them a place of their own: a separate workspace on each monitor where ktwm never
resizes them, but which still hides and shows them like any other workspace.

Not in scope: other remote clients (Windows App / `msrdc.exe`, VMware, VirtualBox, VNC), a list of
apps the user can edit, a config file, naming the other workspaces, and clicking the bar (added later: `clickable-bar.md`).

## The problem

- **Resizing a remote window resizes the remote screen.** With dynamic resolution (RDP to
  Windows 8.1 or later, Hyper-V enhanced sessions), every change of the window's size changes the
  remote or guest desktop's resolution: about a second of flicker, and the remote apps move around.
  ktwm resizes windows often:
  - every window opened or closed on the monitor changes the layout;
  - a move is applied as position first, then size;
  - after each layout change, up to four settle passes (`SETTLE_PASSES` in
    `src/win32/runtime.rs`) may resize the window again.
- **Some will not grow.** A Hyper-V basic session, or RDP without dynamic resolution, caps the
  window at the remote resolution. ktwm learns that a window refuses to shrink, but not that it
  refuses to grow, so the window sits smaller than its tile and is resized again on every settle
  pass.
- **They resize themselves.** A VM that reboots, or that switches between basic and enhanced
  session, resizes its window. ktwm sees an unexpected size and puts the tile size back.
- **Floating is not enough on its own.** `Alt+Shift+Space` keeps a window out of the layout, but
  floating windows belong to no workspace (`docs/design/workspaces.md`), so a floating RDP window
  covers every workspace on its monitor, and the float is lost when the window closes.

## What other tiling managers do

| | komorebi | GlazeWM | Proposed for ktwm |
|---|---|---|---|
| Send an app to a workspace | user rules in its config (workspace rules) | user rules in its config (`window_rules`) | a fixed built-in list of two apps |
| Float an app | user rules in its config | user rules in its config | windows on the remote workspace float |
| Named workspaces | yes | yes | only the remote workspace has a name |

Both use rules from a config file. ktwm has no config file (`docs/limitations.md`), so the list is
built in, in the same way as `SHELL_CLASSES` in `src/engine/classify.rs`.

## Proposal

### Detecting remote windows

A window is a **remote window** when its executable and class are on a built-in list:

| App | Executable | Class |
|---|---|---|
| Remote Desktop Connection | `mstsc.exe` | exactly `TscShellContainerClass` |
| Hyper-V VM Connection | `vmconnect.exe` | starts with `WindowsForms10.Window.` |

- Matching is case-insensitive on the executable name. Matching both executable and class picks the
  session window and leaves the app's other windows (the connect dialog, the VM resolution
  prompt, settings) to the normal rules.
- `vmconnect` is a Windows Forms app. Windows Forms generates the end of its class names when the
  app runs (`WindowsForms10.Window.8.app.0.aa0c13_r9_ad1` was seen), so only the prefix is
  stable.
- Measured with `ktwm-cli list --rects --all` (Windows 11, one RDP session and one VM, both in full
  screen):
  - `mstsc`'s connect dialog is a `#32770` window, kept hidden while the session runs.
  - Both apps' connection bars are separate top-level `BBarWindowClass` windows. `mstsc`'s is
    hidden, and `vmconnect`'s is a tool window, so ktwm ignores both.
  - Their other top-level windows (sound, clipboard, IME, WPF `HwndWrapper`, timers) are hidden.
  - Both ran unelevated: the user is in the Hyper-V Administrators group.
- The rule comes after the ignore rules and the `owned` rule, so remote apps' owned dialogs float as
  they do today.
- `WindowFacts` gains the executable name. The Win32 layer already reads it (`exe_name` in
  `src/win32/window.rs`); it is not a title, so the privacy rules allow it in `ktwm-cli list`.
- RemoteApp windows (single remote apps shown as local windows) are not on the list: they are
  ordinary app windows and keep tiling.

`ktwm-cli list` shows a remote window as `float (remote)`.

### The remote workspace

Each monitor gets a tenth workspace, the **remote workspace**, next to workspaces 1–9.

- **Hotkeys.** `Alt+Shift+0` shows it on the focused monitor. `Ctrl+Alt+Shift+0` moves the focused
  window there. `0` sits next to `9` on the keyboard, and 1–9 stay as they are.
- **Windows on it float.** ktwm never moves or resizes a window on the shown remote workspace, and
  location events for it change nothing: the user's own drags and resizes, and the app's own
  resizes, are left alone. So nothing ever resizes the remote screen.
- **Hidden like any workspace.** When another workspace is shown, its windows are parked
  off-screen, keeping their size (`src/win32/place.rs`). When it is shown again, each window comes
  back to the position and size it had when it was parked, not to a tile. The Win32 layer
  remembers that rect per window (`GetWindowRect`) just before parking it, next to the parked set
  it already keeps for the recovery file.
- **Focus.** `Alt+Shift+J` / `Alt+Shift+K` cycle through its windows in the order they joined.
  Swapping (`Alt+Shift+Enter`) and resizing the master (`Alt+Shift+H` / `Alt+Shift+L`) do nothing
  on it. `Alt+Shift+Space` does nothing to its windows: to tile one, move it to a numbered
  workspace with `Ctrl+Alt+Shift+N`.
- **Any window can go there.** `Ctrl+Alt+Shift+0` moves any window to the remote workspace, where
  it floats like the remote windows. This keeps the workspace a single, simple concept ("windows
  here float") rather than an exception for two apps.

### Which windows join it

| Event | Result |
|---|---|
| A remote window opens | Joins the remote workspace of the monitor it opens on, and that monitor shows its remote workspace. Parking it straight away would make the window vanish as it opens. |
| Startup and `Alt+Shift+R` | Remote windows that ktwm does not know yet join their monitor's remote workspace. The monitor keeps showing what it showed (workspace 1 at startup); they are parked until the remote workspace is shown. |
| The user moves a remote window to workspace N (`Ctrl+Alt+Shift+N`) | It tiles there, like any window, until it closes. `Alt+Shift+R` does not send it back. |
| A remote window is dragged to another monitor | Joins that monitor's remote workspace, and that monitor shows it (the user put it where they are looking). |
| Maximized or full screen (RDP full screen, VM full screen) | Keeps its slot on the remote workspace. A scan never un-maximizes a remote window, because that would resize the remote screen. It is never parked: it stays on screen until the user leaves full screen ([Full-screen sessions](#full-screen-sessions)). |
| Moving it fails (an elevated `vmconnect`) | Floats as `unmovable` and belongs to no workspace, as today. It cannot be parked, so it stays on screen. |
| Monitor unplugged | The remote workspace merges into the primary monitor's remote workspace, like numbered workspaces merge into the same-numbered ones. |

### The bar

The remote workspace appears on the bar under the same rules as the others: when it is shown or
holds windows. Its label is `RDP`, placed after `9`. The label is wider than the square number
cells, so it gets a cell sized to its text plus the usual inset. It is a fixed word, never a
window title.

```text
│                       1 [4] 7 RDP                            │
```

### Pause, quit and recovery

The restore promise stays. Because the user arranges remote windows, "restore" means putting each
one back **where it last was on screen**:

- ktwm records a remote window's placement just before it parks it, every time it parks it, both
  in memory and in the recovery file (`%LOCALAPPDATA%\ktwm\parked.tsv`). Tiled windows keep
  recording only once, when first managed.
- Pause and quit bring parked remote windows back to that placement. Remote windows already on
  screen are not touched, because ktwm never moved them.
- After a crash, `ktwm-cli recover` and the next startup restore them from the file as today. The file
  format does not change.
- Resume puts each remote window back on the remote workspace.

### Safety and privacy

- ktwm only moves remote windows to park and unpark them, both with the same asynchronous
  `SetWindowPos` as today. It never resizes, minimizes, hides or cloaks them.
- Matching uses the executable and class only; no titles. `ktwm-cli list` and `--dry-run` show
  `float (remote)` and the executable, as for any window.
- No new dependencies and no new `windows` features.

## Alternatives

- **Float remote windows, without a workspace.** Smallest change, but a floating window covers
  every workspace on its monitor.
- **Keep tiling them, but resize gently**: apply position and size in one call, skip the settle
  passes, and keep the size a window refuses to grow past. Less flicker, but every layout change
  still resizes the remote screen.
- **Reserve workspace 9 for them.** No new hotkey or label, but it takes a workspace away and
  still needs "windows here float".
- **User rules (exe → workspace) in a config file.** The general solution, but ktwm has no config
  file, and two apps do not justify one yet.

Chosen: a tenth, floating workspace with a fixed list of two apps.

## Code changes

**Engine** (`src/engine/`, unit-tested):

- `classify.rs`: `WindowFacts::exe`; `REMOTE_APPS` (executable and a `ClassMatch`, exact or
  prefix); `is_remote`; the remote rule after `owned`. A maximized or full-screen remote window
  floats for that reason in both contexts, so scans never adopt it. New `FloatReason::Remote`.
- `workspace.rs`: `WORKSPACES` is 10; `Workspace::REMOTE` (index 9, after workspaces 1–9) and
  `is_remote`; `Workspace::all()` includes it; `Display` prints `RDP`; `from_number(0)` and
  `number()` give `0` for the hotkeys.
- `model.rs`: `Seen::remote`; `layout()` places nothing for a shown remote workspace; `sync` lists
  new remote windows with `add_remote`; `move_to` and a suspended window's return keep a remote
  window on a remote workspace; `toggle_float` and `swap_with_master` leave the remote workspace
  alone. `parked()`, `occupied()`, focus cycling and monitor merging need no change: the remote
  workspace is one more list per monitor.
- `model/remote.rs`: `add_remote`, `on_remote`, `shown_floating` (the windows to bring back on
  screen), and `push_home` (a window dragged to another monitor), with their tests.
- `command.rs`: `Key::Digit(0)` comes from `Workspace::all()`, so `BINDINGS` grows by two.
- `bar.rs`: `place` takes the labels; `Label::squares` makes the `RDP` cell two squares wide.

**Win32** (`src/win32/`):

- `window.rs`: fill `WindowFacts::exe`.
- `runtime.rs`: `Float(Remote)` counts as listed (`listed`) on scans and events; `open_remote`
  lists a new remote window and shows the remote workspace; `return_floating` brings the windows
  of shown remote workspaces back on screen before `park_hidden` parks the rest. Remote windows
  are never in the layout, so the settle pass skips them by itself.
- `place.rs`: `park(.., floating)` records a floating window's placement again and remembers its
  rect (`PARKED_FROM`) each time it leaves the screen; `return_parked` puts it back and forgets its
  placement, so pause and quit leave a window on screen where the user has it.
- `bar.rs`: passes the labels to `place`; the label text comes from `Display`.

**Docs**: `AGENTS.md` (scope), `docs/controls.md`, `docs/compatibility.md`, `docs/limitations.md`,
`docs/recovery.md`, `docs/design/workspaces.md`, `docs/design/bar.md`, README.

## Full-screen sessions

Full-screen remote windows are never parked. They stay on screen in their slot on the remote
workspace, like maximized windows do today. When the user leaves full screen (`Ctrl+Alt+Break`, or
the connection bar), the window is an ordinary floating window on the remote workspace again.

This is what the user expects anyway. In full screen, both apps capture the keyboard, so ktwm's
hotkeys go to the remote machine: a full-screen session is a mode the user leaves through the app
itself, not through ktwm.

Parking them was considered and probed live (2026-12-10). Both windows were in full screen on
monitor 1. Each was moved with ktwm's parking flags (`SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE |
SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS`) and moved back after 3 seconds:

- `mstsc` left full screen and settled as a 1482×905 window at 122,82, which ktwm would tile.
- `vmconnect` left full screen and settled as a 1922×1184 window at 1,39 without `WS_THICKFRAME`
  (`not-resizable`).
- Neither returned to its full-screen rect.

The probe ran from a process that was not DPI-aware, so its target was in scaled coordinates. The
window went off monitor 1, either past every monitor or partly onto monitor 2. Parking also moves
a window off its monitor, so the result applies: parking a full-screen session ends full screen
and, with dynamic resolution, resizes the remote screen.

## Live test (2026-12-10)

One Remote Desktop and one VM Connection window, both windowed, on monitor 1 (100%; monitor 2 is
at 125%). ktwm ran with `--exit-after 60`; the hotkeys were sent with `keybd_event`, and the
windows were sampled every second with a per-monitor-aware process:

- Startup parked both at 3840,0 with their size unchanged (1496×912 and 1930×1188). Their DPI
  stayed 96 while parked: no self-resize, so no change of remote resolution.
- `Alt+Shift+0` brought both back to their exact rects (115,82 and -3,39), and they stayed there.
- `Alt+Shift+0` focused the VM window. VM Connection was set to "Use on the virtual machine"
  (`VMConnectKeyboardOption` = `Remote` in Hyper-V's `clientsettings.config`), so it captured the
  keyboard while windowed: none of the following hotkeys reached ktwm, and they went to the VM
  instead. Remote Desktop was at the default, `keyboardhook:i:2` (full screen only).
- The timer quit restored all six managed windows; `ktwm-cli list --rects` before and after matched,
  and no recovery file was left.

Decided after the test: showing the remote workspace keeps focusing a session, like any
workspace focuses a window. When that session captures the keyboard, the user clicks the taskbar
or another window to get ktwm's hotkeys back; ktwm adds no workaround
(`docs/compatibility.md` documents the setting).

## Risks to check live

- **Mixed DPI.** Parked windows sit past the right edge of the rightmost monitor. A session parked
  from a monitor of another scale could get `WM_DPICHANGED` and resize itself, which resizes the
  remote screen. Not seen in the live test (sessions parked from monitor 1 at 100%, monitor 2 at
  125%: they kept 96 DPI and their size); check again with sessions parked from monitor 2.
- Whether the connect dialog that `vmconnect` shows when started without arguments is also a
  `WindowsForms10.Window.*` window. If it is, the rule also needs it to be unowned and resizable,
  or the dialog will be sent to the remote workspace.
- Whether `vmconnect`'s visible connection bar (`BBarWindowClass`) follows the session window
  when that window is parked, or stays on screen.
- Whether `mstsc` creates its session window hidden and shows it later, and whether that counts as
  "opens" for the routing rule.
- Whether switching a VM between basic and enhanced session recreates the window (then it "opens"
  again and its monitor shows the remote workspace).
- Whether a parked RDP or VM window keeps its session healthy off-screen, and whether `mstsc`
  moves itself back on screen.
- Whether the executable of an elevated `vmconnect` can be read from an unelevated ktwm
  (`PROCESS_QUERY_LIMITED_INFORMATION`); if not, it is not detected and floats as `unmovable`
  anyway.
- RDP full screen spanning several monitors.
- Whether a *maximized* (not full-screen) remote window keeps its state when parked. If it does
  not, maximized remote windows stay on screen like full-screen ones.

## Testing

- Engine unit tests:
  - classification: an `mstsc` session window is remote, its connect dialog is not, an owned
    dialog of `vmconnect` floats as `owned`, a maximized remote window is not adopted by a scan;
  - every row of the "Which windows join it" table;
  - `layout()` places nothing for the remote workspace;
  - `parked()` with the remote workspace hidden and shown;
  - unparking to the remembered frame;
  - the bar label and its cell width;
  - the two new bindings.
- Live, following the `live-window-test` skill:
  - first, read-only: `ktwm-cli list --rects` with an RDP session and a VM window open, to confirm
    the classes;
  - then a bounded run (`--exit-after`): open an RDP window and check that its monitor switches to
    the remote workspace; switch away and back and check the window returns to the same spot at
    the same size, with no resolution change; close and open a Notepad on workspace 1 and check
    the RDP window is not touched; quit and compare `ktwm-cli list --rects` before and after.

## Decisions

1. Detect `mstsc.exe` and `vmconnect.exe` by executable and class, from a fixed built-in list.
2. A tenth workspace per monitor, the remote workspace, shown with `Alt+Shift+0`; windows are
   moved there with `Ctrl+Alt+Shift+0`.
3. Windows on it float: never resized by ktwm, only parked and unparked to where they were.
4. A remote window that opens switches its monitor to the remote workspace.
5. The bar labels it `RDP`, after `9`.
6. `Alt+Shift+Space` does nothing to its windows; `Ctrl+Alt+Shift+N` moves one to a numbered
   workspace, where it tiles.
7. Remote windows are restored to where they last were on screen, not to where they were before
   ktwm started.
8. Full-screen remote windows are never parked; the live probe showed that moving one off its
   monitor ends full screen.
9. Showing the remote workspace focuses a session even when it captures the keyboard; the user
   clicks elsewhere to get the hotkeys back.
