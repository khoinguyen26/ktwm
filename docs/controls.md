# Controls

All hotkeys use `Alt+Shift` and are registered with `RegisterHotKey` (with `MOD_NOREPEAT`). If
another app already owns one, ktwm prints which one failed at startup. If `Alt+Shift+Q` (quit) cannot
be registered, ktwm exits without moving any window.

## Hotkeys

| Keys | Action |
| --- | --- |
| `Alt+Shift+J` | Focus the next tiled window on the same monitor, in layout order (wraps) |
| `Alt+Shift+K` | Focus the previous tiled window on the same monitor, in layout order (wraps) |
| `Alt+Shift+Enter` | Swap the focused window with the first one in layout order (the master, or the top-left tile); on that window, swap with the second |
| `Alt+Shift+H` | Shrink the master area by 5% on every monitor (minimum 20%); affects monitors with 2–3 windows |
| `Alt+Shift+L` | Grow the master area by 5% on every monitor (maximum 80%); affects monitors with 2–3 windows |
| `Alt+Shift+Space` | Float the focused tiled window (it keeps its position), or tile a window you floated this way. Windows floated for another reason (dialogs, admin windows) stay floating |
| `Alt+Shift+R` | Re-scan windows and re-tile every monitor, un-maximizing and tiling maximized windows |
| `Alt+Shift+P` | Pause: restore every window and stop tiling. Press again to resume |
| `Alt+Shift+Q` | Quit: restore every window, then exit |

`Alt+Shift` on its own is Windows' default shortcut for switching keyboard layouts. ktwm only
registers `Alt+Shift+<key>` combinations, so that shortcut keeps working.

## Layout

Each monitor's work area (the screen minus the taskbar) is tiled on its own:

- 1 window: fills the work area.
- 2–3 windows: **master/stack**. The master takes the left `ratio` of the width (default 55%); the
  rest share the right column equally, top to bottom.
- 4 or more: **two rows** of equal height. The top row holds half the windows (rounded down), the
  bottom row the rest: 4 → 2+2, 5 → 2+3, 6 → 3+3, 7 → 3+4. Windows share their row's width equally.
  Layout order runs left to right along the top row, then the bottom row.
- An 8 px gap (default) separates windows from each other and from the screen edge. On a work area
  too small for the gaps, they are dropped.
- Leftover pixels go to the first windows in each column or row, so the tiles always reach the edges
  exactly.
- **Minimum sizes**: some apps will not shrink below a minimum size. A quarter of a second after
  moving windows, ktwm checks for any that came out bigger than their tile, remembers that size,
  and re-tiles so it fits: the window keeps its size and the other windows in its column or row
  share what is left (in rows, a tall window makes its whole row taller). If the minimums cannot
  all fit on the monitor, ktwm splits evenly and lets those windows overlap. Remembered sizes are
  forgotten when the window closes or moves to another monitor, and on `Alt+Shift+R`.

Windows keep their order:

- A new window joins the end of the layout on the monitor it opens on.
- At startup, maximized windows are un-maximized and tiled.
- A window you minimize or maximize while ktwm runs leaves the layout; restored, it returns to its
  old place.
- A window dragged to another monitor joins the end of that monitor's layout.
- When a window closes, the rest close the gap.
- When a monitor is unplugged, its windows join the end of the primary monitor's layout.

## CLI

| Command | What it does |
| --- | --- |
| `ktwm` | Start tiling |
| `ktwm --dry-run` | Run normally, but print the rects it would apply instead of moving windows |
| `ktwm --exit-after <secs>` | Quit (and restore) on its own after `secs` seconds; used by live tests |
| `ktwm list` | Print the monitors, then every visible top-level window (topmost first) with its monitor and what startup would do with it: `tile`, `tile (unmaximize)`, `float (reason)`, or `ignore (reason)`. Read-only |
| `ktwm list --rects` | Same, plus each window's visible frame as `x,y wxh` |
| `ktwm list --all` | Also list hidden windows (usually hundreds) |
| `ktwm --help`, `ktwm --version` | Usage and version |

`ktwm list` identifies windows by HWND, executable, and class name, never by title
([Security and privacy](security-and-privacy.md)). Monitors are numbered primary first, then
left to right.

```text
HWND        DECISION          MON  EXE                 CLASS
0x000a01b2  tile              1    notepad.exe         Notepad
0x000308a0  ignore (cloaked)  1    SystemSettings.exe  Windows.UI.Core.CoreWindow
```
