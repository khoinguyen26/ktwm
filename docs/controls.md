# Controls

All hotkeys use `Alt+Shift` (moving a window to a workspace or a monitor adds `Ctrl`) and are registered with
`RegisterHotKey` (with `MOD_NOREPEAT`). If another app already owns one, ktwm reports which one
failed at startup (in a message box from `ktwm.exe`, in the console from `ktwm-cli.exe`; see
[Running ktwm](#running-ktwm))
and that key does nothing; the others work. If `Alt+Shift+Q` (quit) cannot be registered, ktwm
exits without moving any window.

## Hotkeys

| Keys | Action |
| --- | --- |
| `Alt+Shift+J` | Focus the next tiled window on the same monitor, in layout order (wraps) |
| `Alt+Shift+K` | Focus the previous tiled window on the same monitor, in layout order (wraps) |
| `Alt+Shift+Enter` | Swap the focused window with the first one in layout order (the master); on that window, swap with the second |
| `Alt+Shift+H` | Shrink the master area by 5% on every monitor (minimum 20%); affects monitors with 2–3 windows, or 2 or more in dwindle mode |
| `Alt+Shift+L` | Grow the master area by 5% on every monitor (maximum 80%); affects monitors with 2–3 windows, or 2 or more in dwindle mode |
| `Alt+Shift+T` | Switch every monitor to the next [layout](#layout): from the default to dwindle mode, and back. The remote workspace stays floating |
| `Alt+Shift+Space` | Float the focused tiled window (it keeps its position), or tile a window you floated this way. Windows floated for another reason (dialogs, admin windows) stay floating, and so do windows on the remote workspace |
| `Alt+Shift+R` | Read the [config file](configuration.md) again, then re-scan windows and re-tile every monitor, un-maximizing and tiling maximized windows |
| `Alt+Shift+S` | Open the [rules window](configuration.md#the-rules-window), where you choose which app opens on which workspace; press again to close it. While it is open, only this key, `Alt+Shift+P` and `Alt+Shift+Q` work |
| `Alt+Shift+P` | Pause: restore every window and stop tiling. Press again to resume |
| `Alt+Shift+Q` | Quit: restore every window, then exit |
| `Alt+Shift+1` … `Alt+Shift+9` | Show workspace 1–9 on the focused monitor ([Workspaces](#workspaces)) |
| `Ctrl+Alt+Shift+1` … `Ctrl+Alt+Shift+9` | Move the focused tiled window to workspace 1–9 on its monitor; you stay on the current workspace |
| `Alt+Shift+0` | Show the remote workspace on the focused monitor ([Remote workspace](#remote-workspace)) |
| `Ctrl+Alt+Shift+0` | Move the focused window to the remote workspace on its monitor, where it floats |
| `Alt+Shift+,` / `Alt+Shift+.` | Focus the monitor to the left / right ([Monitors](#monitors)) |
| `Ctrl+Alt+Shift+,` / `Ctrl+Alt+Shift+.` | Move the focused tiled window to the monitor to the left / right; it keeps focus |

`Alt+Shift` on its own is Windows' default shortcut for switching keyboard layouts. ktwm only
registers `Alt+Shift+<key>` combinations, so that shortcut keeps working.

## Layout

Each monitor's work area (the screen minus the taskbar) is tiled on its own, below the
[workspace bar](#workspace-bar) at its top. By default the layout depends on the window count:

- 1–3 windows: **dwindle**. The first window fills the work area. Each further window splits the
  last tile in two along its longer side (side by side when it is wider than tall or square,
  otherwise one above the other) and takes the right or bottom part. On a landscape monitor, 2
  windows are left and right halves, and a third splits the right half into top and bottom; on a
  portrait monitor the first split is top and bottom instead. The first split gives the master
  (the first window) the `ratio` of the area (default 50%, an even split); `Alt+Shift+H` /
  `Alt+Shift+L` change it. A new window always splits the last tile, whichever window has focus.
- 4 or more: a **grid** of two equal rows (two columns on a portrait monitor). The first row holds
  half the windows (rounded down), the second the rest: 4 → 2+2, 5 → 2+3, 6 → 3+3, 7 → 3+4. Windows
  share their row's width equally. Layout order runs left to right along the top row, then the
  bottom row (on a portrait monitor, top to bottom down the left column, then the right one).
- **Dwindle mode** (`Alt+Shift+T`): dwindle at every window count, so the grid never appears. Each
  window gets half of what the one before it got: on a landscape monitor the fourth splits the
  bottom-right quarter side by side, the fifth splits that tile top and bottom, and so on, so the
  fifth and later windows are small. The mode applies to every monitor and workspace, and ktwm
  starts in the default mode each time.
- An 8 px gap (default) separates windows from each other and from the screen edge. On a work area
  too small for the gaps, they are dropped.
- The tiles always reach the edges exactly: leftover pixels go to the first windows in a grid row
  and to the later part of a dwindle split.
- **Minimum sizes**: some apps will not shrink below a minimum size. A quarter of a second after
  moving windows, ktwm checks for any that came out bigger than their tile and applies their size
  again; a window still too big at the next check has a minimum. ktwm remembers that size and
  re-tiles so it fits: the window keeps its size and the windows beside it share what is left (in
  the grid, a tall window makes its whole row taller). A dwindle split never changes direction to
  make room. If the minimums cannot
  all fit on the monitor, ktwm splits evenly and lets those windows overlap. Remembered sizes are
  forgotten when the window closes or moves to another monitor, and on `Alt+Shift+R`.

Windows keep their order:

- A new window joins the end of the layout on the monitor it opens on, in the workspace shown
  there. Remote Desktop and Hyper-V windows go to the [remote workspace](#remote-workspace)
  instead, and an app with a `workspace` [rule](configuration.md) sends its first window to that
  workspace.
- At startup, maximized windows are un-maximized and tiled.
- A window you minimize or maximize while ktwm runs leaves the layout; restored, it returns to its
  old place in its workspace, unless you moved it to another monitor meanwhile (a maximized
  window, with `Win+Shift+Left` or `Win+Shift+Right`): then it joins that monitor's layout. `Win+D` (show desktop) minimizes every window, parked ones too;
  pressing it again brings each back to its place, and the workspace bar stays on screen.
- A window dragged to another monitor joins the end of that monitor's layout.
- When a window closes, the rest close the gap.
- When a monitor goes away, ktwm waits 10 seconds for it to come back (monitors drop out for a
  moment on wake from sleep), leaving its windows where Windows put them. If it comes back, its
  windows return to it, workspaces and all; if not, they join the end of the primary monitor's
  layout, each workspace with the same-numbered one. Plug it in again later (docking a laptop)
  and those windows go back to it, on their old workspaces, except the ones you have moved to
  another workspace or monitor, or floated, since.

## Workspaces

Each monitor has its own workspaces 1–9 and shows one of them. Workspaces are numbers, not things
to create: at startup every window is on workspace 1, and the others are empty until you move
windows there or open windows while one is shown.

- `Alt+Shift+N` shows workspace N on the **focused monitor**: the monitor of the focused tiled
  window, or, when the desktop or a floating window has focus, the monitor under the mouse
  pointer. The other monitor does not change. ktwm focuses the window that had focus when you last
  left workspace N, else its first window, else the desktop.
- `Ctrl+Alt+Shift+N` moves the focused tiled window to the end of workspace N on the same monitor.
  The rest of the current workspace closes the gap, and focus moves to one of its windows.
- Windows on a hidden workspace are **parked**: moved, keeping their size, just past the right edge
  of the monitors, so they are out of sight but still running. They keep their taskbar button and
  appear in `Alt+Tab`.
- Activating a parked window (clicking its taskbar button, `Alt+Tab`, or restoring it from the
  taskbar) shows its workspace on its monitor. When Windows hands focus to a parked window on its
  own, because the focused window closed or was minimized, the workspace stays and ktwm focuses
  a window on it instead.
- Floating windows belong to no workspace and are never parked: a window you float with
  `Alt+Shift+Space` stays visible on every workspace. Windows floating on the
  [remote workspace](#remote-workspace) are the exception: they belong to it.
- A window dragged to another monitor joins that monitor's shown workspace. When a monitor is
  unplugged, each of its workspaces joins the same-numbered workspace of the primary monitor.
- Pause and quit bring every window back on screen, parked ones included. Resume puts parked
  windows back on their workspaces. Workspaces are not kept after quitting: the next start puts
  every window on workspace 1.
- The [workspace bar](#workspace-bar) shows which workspace each monitor shows, and ktwm prints
  `monitor M shows workspace N` when a monitor switches.

### Remote workspace

Each monitor also has a **remote workspace**, after workspace 9, for Remote Desktop and Hyper-V
sessions. Tiling them would resize the remote screen every time the layout changed, so windows on
it float: ktwm never moves or resizes them while it is shown.

- `Alt+Shift+0` shows it; `Ctrl+Alt+Shift+0` moves the focused window there. Any window can go
  there and float.
- Remote Desktop (`mstsc.exe`) and Hyper-V VM Connection (`vmconnect.exe`) session windows join it
  by themselves: the remote window of a session that opens joins the remote workspace of its
  monitor, and that monitor switches to it. At startup and on `Alt+Shift+R`, sessions ktwm does not
  know yet join it too, but the monitor keeps showing its workspace (1 at startup), so they are
  parked until you press `Alt+Shift+0`. Their dialogs (the connect dialog, settings) are handled
  like any other window.
- A window that opens while the remote workspace is shown joins it, like any new window joins the
  shown workspace, and floats there.
- When another workspace is shown, its windows are parked like any others, keeping their size.
  When it is shown again, each comes back to exactly where it was.
- `Alt+Shift+J` / `Alt+Shift+K` cycle through its windows in the order they joined.
  `Alt+Shift+Enter` and `Alt+Shift+Space` do nothing there; to tile a session, move it to a
  numbered workspace with `Ctrl+Alt+Shift+1` … `9`. It stays there until it closes.
- A session in full screen (or maximized) is never parked: moving a full-screen session off its
  monitor makes the app leave full screen. It stays on screen, on top of whatever workspace is
  shown, until you leave full screen (`Ctrl+Alt+Break`, or the connection bar); it is then a
  floating window on the remote workspace again. ktwm never un-maximizes a session, not even on a
  scan.
- Dragging one of its windows to another monitor moves it to that monitor's remote workspace,
  which that monitor then shows.

While any window is parked, ktwm keeps a recovery file so a crash cannot strand it off-screen; see
[Recovery](recovery.md).

## Monitors

With more than one monitor, the `,` and `.` keys reach the monitor to the left and to the right.
Monitors are taken in screen order, left to right (top to bottom for monitors stacked one above
the other), and the order wraps: from the rightmost monitor, `.` goes to the leftmost. With two
monitors, both keys reach the other one. With one, they do nothing.

- `Alt+Shift+,` / `Alt+Shift+.` focus the monitor beside the [focused monitor](#workspaces): the
  window that had focus there when you last left it, else the first window of its shown
  workspace, else a maximized window there. On a monitor with no window to focus, the desktop gets
  focus and the mouse pointer moves to the middle of that monitor, so the workspace keys act on
  it.
- `Ctrl+Alt+Shift+,` / `Ctrl+Alt+Shift+.` move the focused tiled window to the end of the layout
  on the workspace the other monitor shows, as dragging it there does. The window keeps focus, and
  the monitor it left closes the gap. Floating windows and windows of the remote workspace do not
  move (drag them), and nothing moves while the other monitor shows its remote workspace.

## Workspace bar

Each monitor has a dark bar docked across the top of its work area, edge to edge, with a thin
grey line along its bottom. It is 24 px tall at 100% scaling (scaled with the monitor's DPI).
Tiled windows start one gap (8 px) below it, and its numbers sit in the middle.

```text
┌──────────────────────────────────────────┐
│                 2 [4] 7                  │
├──────────────────────────────────────────┤
│  ┌──────────────────┐ ┌─────────────────┐│
```

- It lists the workspace the monitor shows (white on a lighter grey block) and every other
  workspace that holds windows (grey), in number order, with the remote workspace last as `RDP`. A workspace holds windows when it has
  tiled or parked windows, or a minimized or maximized one that will return to it; floating
  windows do not count. At startup it reads just `1`.
- Left-click a number to show that workspace on that bar's monitor, the same as `Alt+Shift+N`
  there (`RDP` as `Alt+Shift+0`). The click counts when the button comes up on the number it went
  down on. Other buttons, the wheel, and clicks beside the numbers do nothing; empty workspaces
  are not on the bar, so reach them with the keys. A number under the pointer lights up on a dim
  grey block, a little brighter while you hold the button on it. Clicking never gives the bar
  focus. It has no
  taskbar button and is not in `Alt+Tab`.
- It is not always on top: a window you maximize, a full-screen app, or a floating window can
  cover it.
- Pause hides it, resume shows it again, and quit removes it. It shows numbers only, never window
  titles.

## Running ktwm

ktwm comes as two programs. `ktwm.exe` is ktwm itself: it runs without a console window, so it is
the one to start with Windows. `ktwm-cli.exe` is the command line: it tiles exactly as `ktwm.exe`
does, printing what it does in its console, and runs the [commands below](#cli). Both take the
`--config <path>` and `--exit-after <secs>` flags. Everything that prints (the commands,
`--dry-run`, `--help`) stays in `ktwm-cli.exe`; `ktwm.exe` refuses it with a message box.

- **Tray icon**: both `ktwm-cli.exe` and `ktwm.exe` show an icon in the notification area (it may
  sit in the overflow behind `^`). Its tooltip reads `ktwm`, or `ktwm (paused)`. Clicking it (left
  or right) opens a menu with **App rules…**, **Pause** (**Resume** while paused) and **Quit**,
  which do what `Alt+Shift+S`, `Alt+Shift+P` and `Alt+Shift+Q` do: the first opens the
  [rules window](configuration.md#the-rules-window), the other two restore every window. The icon comes back by itself
  after Explorer restarts. If ktwm is killed, Windows leaves its icon behind until the pointer
  passes over it.
- **Errors**: `ktwm.exe` writes no log. Errors you must act on appear in a message box: ktwm is
  already running, a hotkey is taken by another app, the config file has an error (at startup or
  on `Alt+Shift+R`), or ktwm could not start. Everything else ktwm reports only in a console: to
  see it, quit `ktwm.exe` and run `ktwm-cli.exe` in a terminal.
- **Running twice**: a second copy of either program says ktwm is already running and exits
  without moving any window.

### Start with Windows

Put a shortcut to `ktwm.exe` in your Startup folder (`Win+R`, `shell:startup`). In PowerShell,
with `ktwm.exe` copied to a folder of its own:

```powershell
$exe = "$env:LOCALAPPDATA\Programs\ktwm\ktwm.exe"
$lnk = Join-Path ([Environment]::GetFolderPath('Startup')) 'ktwm.lnk'
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$shortcut.TargetPath = $exe
$shortcut.Save()
```

Delete `ktwm.lnk` from that folder to stop. ktwm never creates or changes the shortcut itself.
The shortcut runs ktwm unelevated; running it as administrator is a separate choice
([Security and privacy](security-and-privacy.md#running-as-administrator)).

## CLI

| Command | What it does |
| --- | --- |
| `ktwm` | Start tiling without a console ([above](#running-ktwm)) |
| `ktwm-cli` | Start tiling in the console, printing what ktwm does |
| `ktwm-cli --dry-run` | Run normally, but print the rects it would apply instead of moving windows (the workspace bar is still shown) |
| `ktwm --exit-after <secs>`, `ktwm-cli --exit-after <secs>` | Quit (and restore) on its own after `secs` seconds; used by live tests |
| `ktwm --config <path>`, `ktwm-cli --config <path>` | Read app rules from `path` instead of `%APPDATA%\ktwm\config.toml` ([Configuration](configuration.md)). The file must exist |
| `ktwm-cli list` | Print the monitors, then every visible top-level window (topmost first) with its monitor (`off` when it is on none, such as a parked window) and what startup would do with it: `tile`, `tile (unmaximize)`, `float (reason)`, or `ignore (reason)`. Read-only |
| `ktwm-cli list --rects` | Same, plus each window's visible frame as `x,y wxh` |
| `ktwm-cli list --all` | Also list hidden windows (usually hundreds) |
| `ktwm-cli list --config <path>` | Match windows against the rules in `path` instead of the default config file |
| `ktwm-cli config check [<path>]` | Check the config file (or `path`) and print the rules it holds, or the error and its line. Moves nothing |
| `ktwm-cli config path` | Print where ktwm looks for the config file |
| `ktwm-cli recover` | After a crash: restore the windows listed in the recovery file, then move any other app window that is entirely off-screen onto the primary monitor. Refuses to run while ktwm is running ([Recovery](recovery.md)) |
| `ktwm-cli --help`, `ktwm-cli --version` | Usage and version |

`ktwm-cli list` identifies windows by HWND, executable, and class name, never by title
([Security and privacy](security-and-privacy.md)). Monitors are numbered primary first, then
left to right. When an [app rule](configuration.md) applies to a listed window, a `RULE` column
shows its number.

```text
HWND        DECISION          MON  EXE                 CLASS
0x000a01b2  tile              1    notepad.exe         Notepad
0x000308a0  ignore (cloaked)  1    SystemSettings.exe  Windows.UI.Core.CoreWindow
```
