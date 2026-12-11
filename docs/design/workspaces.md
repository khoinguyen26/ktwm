# Design: Workspaces

**Status: accepted and implemented.** The user-facing behaviour is documented in
`docs/controls.md` (Workspaces), `docs/recovery.md` and `docs/security-and-privacy.md`; this page
keeps the reasoning. Where the two differ, those docs and the code win.

## Goal

Several sets of tiled windows per monitor, switched with a hotkey, with the same safety promise as
today: pause, quit and crashes never leave a window lost.

Not in scope (the bar, the remote workspace and app rules came later: `bar.md`,
`remote-workspace.md`, `rules.md`): a bar or workspace indicator UI, named workspaces, per-app
routing rules, saving
workspaces across restarts, Windows virtual-desktop integration.

## What other tiling managers do

| | Spaceman (macOS) | komorebi | GlazeWM | Proposed for ktwm |
|---|---|---|---|---|
| Hides windows by | moving them off-screen ("parking") | undocumented `SetCloak` (default); `SW_HIDE` (end of life: "issues with Electron apps"); `SW_MINIMIZE` ("issues with frequent switching") | undocumented cloak (default); `hide` ("stability issues"); `place_in_corner` | moving them off-screen |
| Crash recovery | `parked-windows.json` | — | — | recovery file + `ktwm-cli recover` |
| Cap on windows per workspace | none | none | none | none |
| Moves windows when a workspace is full | never | never | never | never |

The two Windows managers default to an undocumented COM interface, which `AGENTS.md` rules out
without a design discussion. Parking uses only `SetWindowPos`, which ktwm already uses.

## Proposal

### Workspaces per monitor

Each monitor has its own workspaces 1–9, one of them shown. Switching changes only the monitor
that has the focused window; the other monitor stays as it is (a chat app on the second screen
keeps showing).

Alternatives:

- **Shared**: workspace N spans every monitor, and switching changes all monitors together.
  Simplest mental model, but the second monitor cannot stay put.
- **Assigned** (Spaceman's default, i3): 1–5 live on the primary monitor, 6–9 on the second.
  Switching to 7 shows it on the second monitor wherever focus is. Needs a rule for 1 monitor and
  for 3 or more.

Chosen: per monitor. It is the smallest change to the model (a monitor's window list
becomes nine lists and an index) and the easiest to explain.

### Hotkeys

| Keys | Action |
|---|---|
| `Alt+Shift+1`…`9` | Show workspace N on the focused monitor |
| `Ctrl+Alt+Shift+1`…`9` | Move the focused window to workspace N on its monitor (focus stays) |

`Alt+1`…`9` would collide with Office's Quick Access Toolbar shortcuts, and `Win+1`…`9` belongs to
the taskbar. `Ctrl+Alt` acts as `AltGr` on some keyboard layouts; with `Shift` added the risk is
small, and a failed registration is reported like any other hotkey today. A digit hotkey that
fails to register disables only that action.

There is no workspace indicator. Switching prints `monitor M shows workspace N` to the console.
`ktwm-cli list` runs as a separate process and cannot ask the running ktwm which workspace a window is
on, so it shows `off` as the monitor of any window that is on no monitor.

### Hiding: park windows off-screen

Windows on a hidden workspace keep their size and are moved just past the right edge of the
virtual screen (the union of all monitors), stacked at the same spot, so no part of them is on any
monitor. They stay normal windows:

- They keep their taskbar button and appear in `Alt+Tab`, with live thumbnails.
- Activating one (taskbar click, `Alt+Tab`, the app raising itself) shows its workspace; see
  [Following focus](#following-focus).
- Chromium and Electron apps treat off-screen windows as occluded and stop painting them, which
  saves work and is harmless.

If ktwm dies without restoring them, a parked window is still alive and in the taskbar, only out of
sight: `ktwm-cli recover` brings it back, and so does the keyboard route (`Alt+Space`, Move, an arrow
key, then move the mouse).

Parked windows are written as `SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOZORDER` like every other
move, and remembered as ktwm's own writes so their location events change nothing.

### Following focus

ktwm adds `EVENT_SYSTEM_FOREGROUND` to its hooks. When a parked window becomes the foreground
window, ktwm shows that window's workspace on its monitor. Without this, `Alt+Tab` to a parked
window would focus an invisible window. Windows' foreground lock already stops most apps from
stealing focus (they flash in the taskbar instead), so workspaces should not jump on their own;
if one app turns out to, it can be floated.

Windows itself moves focus when the focused window closes, hides or is minimized (or Explorer,
which owns the focused desktop, restarts): it activates the next window in z-order, which may be a
parked one. ktwm tells this apart by the window that had focus before: if it is still on screen,
the user moved focus and the workspace follows; if not, Windows fell back, so the workspace stays
and ktwm focuses it again (`Model::follow_focus`, `FocusChange`).

### Window rules

| Event | Result |
|---|---|
| A window opens | Joins the shown workspace of the monitor it opens on (as today). |
| A window closes | Leaves its workspace; if it was parked, also leaves the recovery file. |
| Minimize / maximize while ktwm runs | As today: leaves the layout and keeps its slot in its workspace. The same for a window that hides or is cloaked (the lock screen). It returns to its slot unless it changed monitor while out (seen on one monitor when it left, on another when it returns): only the user moves a maximized window that way. |
| `Win+D` (show desktop) and back | Windows minimizes every window, parked ones too, and restores them in its own order; each returns to its slot. Windows puts a parked window back on the primary monitor (its place is off-screen), so a window that was parked when it was minimized keeps its workspace wherever it reappears, and is parked again. |
| Dragged to another monitor | Joins that monitor's shown workspace. |
| Float (`Alt+Shift+Space`) | Floating windows belong to no workspace and are never parked. |
| Moved to a workspace | Parked at once, unless it is the shown one; the layout closes the gap. |
| Monitor gone | Detached for 10 s: its workspaces are kept and its windows stay wherever Windows moved them (scans and events do not re-home them), because on wake from sleep a monitor drops out and comes back, sometimes with a new `HMONITOR`. |
| Monitor still gone after 10 s | Unplugged: its workspaces merge into the primary monitor's workspaces of the same number; windows on the primary monitor's shown workspace are tiled, the rest stay parked. |
| Monitor back | Recognized by its device name (`\\.\DISPLAY2`) or handle: it gets its workspaces back, shown workspace included, and its windows are laid out on it again. For 5 s, while displays settle and apps rescale, Windows' moves of its windows do not move them to another monitor. |
| Unplugged monitor plugged in again | Recognized by its device name: the windows it had when it was merged go back to their workspaces on it, in their old order, and it shows the workspace it showed then. Windows the user moved since (sent to another workspace, dragged to another monitor, floated) stay where they are. Then the same 5 s settle period as above. |
| New monitor plugged in | Starts with empty workspaces; parked windows are re-parked past the new virtual-screen edge. |
| `Alt+Shift+R` | Re-scans windows on screen; parked windows keep their workspace. |

### Pause, quit and recovery

The restore promise stays: **pause and quit restore every managed window to the placement it had
before ktwm first touched it**, parked or not, so after quitting all windows are back on screen.
Workspace membership is kept in memory, so resume puts each window back on its workspace.

For a crash that skips the restore (killed from Task Manager, an abort), ktwm keeps a recovery
file, `%LOCALAPPDATA%\ktwm\parked.tsv`:

- One line per parked window: HWND, process id, executable name, class name, and the original
  placement (show state, normal rect, min/max positions). No titles, consistent with the privacy
  rules.
- Written before a window is first parked, through a temporary file and a rename, so a crash leaves
  either the old or the new file. A line is removed when its window is unparked or closes.
- Deleted once nothing is parked: after the restore on quit or pause.
- Plain tab-separated text, so no new dependency is needed.

`ktwm-cli recover` reads the file and restores each listed window whose HWND is still a top-level
window of the same executable and class, then deletes the file. It also moves any other app window
lying entirely outside every monitor onto the primary monitor, which covers a missing or damaged
file. On startup, `ktwm` runs the same recovery first when it finds the file.

This replaces the MVP rule "no persisted state". The file only exists while windows are parked.

## Code changes

**Engine** (`src/engine/`, unit-tested):

- `model.rs`: a monitor holds `workspaces: [Vec<WindowId>; 9]` and `shown: usize`. `layout()`
  places only shown workspaces. New operations: `show(monitor, n)`, `send(window, n)`,
  `workspace_of(window)`, and `parked()` (every window on a hidden workspace). Suspended slots
  remember their workspace.
- Pure helpers for the parking position from the monitor list, tested for any monitor arrangement
  (negative coordinates, stacked monitors).
- `command.rs`: `ShowWorkspace(u8)` and `SendToWorkspace(u8)`; `BINDINGS` grows from 9 to 27.
- The recovery file's line format (`to_line` / `from_line`), with round-trip tests.

**Win32** (`src/win32/`):

- `place.rs`: `park(id, origin)` and unparking through the normal `place`, with the recovery file
  updated before the move.
- `hooks.rs`: `EVENT_SYSTEM_FOREGROUND`, outside the current event ranges, as one more hook.
- `runtime.rs`: switching applies the new workspace before parking the old one, so the screen is
  never empty; a classification for parked windows (they are on no monitor, and
  `MonitorFromWindow` would otherwise answer the nearest one).
- `recovery.rs` (new): reading, writing and `ktwm-cli recover`.

## Risks to check live

- Whether Windows moves fully off-screen windows back on its own, after a display change or a DPI
  change.
- Apps that react badly to being off-screen: games, video players, apps that re-center
  themselves.
- Apps that restore their own last position on activation.
- How the parking position behaves with three monitors or monitors of different heights.
- Elevated windows cannot be moved, so they cannot be parked either. They are already floated and
  belong to no workspace.

## Testing

- Engine unit tests for every row of the window-rules table, the parking position, and the file
  format.
- Live, following the `live-window-test` skill: park and unpark Notepads; kill ktwm with
  `Stop-Process` while windows are parked and check that `ktwm-cli recover` brings every one back;
  `Alt+Tab` to a parked window; unplugging a monitor if one can be spared.

## Decisions

1. Workspaces are per monitor.
2. `Alt+Shift+1`…`9` shows a workspace; `Ctrl+Alt+Shift+1`…`9` moves the focused window.
3. Hidden workspaces' windows are parked off-screen; no undocumented cloaking.
4. Nine workspaces per monitor.
5. Activating a parked window shows its workspace.
