# Controls

All hotkeys use `Alt+Shift` and are registered with `RegisterHotKey` (with `MOD_NOREPEAT`). If
another app already owns one, ktwm prints which one failed at startup. If `Alt+Shift+Q` (quit) cannot
be registered, ktwm exits without moving any window.

## Hotkeys

| Keys | Action |
| --- | --- |
| `Alt+Shift+J` | Focus the next window in layout order (wraps) |
| `Alt+Shift+K` | Focus the previous window in layout order (wraps) |
| `Alt+Shift+Enter` | Swap the focused window with the master; on the master, swap with the first stack window |
| `Alt+Shift+H` | Shrink the master area by 5% (minimum 20%) |
| `Alt+Shift+L` | Grow the master area by 5% (maximum 80%) |
| `Alt+Shift+Space` | Float the focused window (it keeps its position), or tile it again |
| `Alt+Shift+R` | Re-scan windows and re-tile every monitor |
| `Alt+Shift+P` | Pause: restore every window and stop tiling. Press again to resume |
| `Alt+Shift+Q` | Quit: restore every window, then exit |

`Alt+Shift` on its own is Windows' default shortcut for switching keyboard layouts. ktwm only
registers `Alt+Shift+<key>` combinations, so that shortcut keeps working.

## Layout

Each monitor's work area (the screen minus the taskbar) is tiled on its own:

- 1 window: fills the work area.
- 2 or more: the master takes the left `ratio` of the width (default 55%); the rest share the right
  column equally, top to bottom.
- An 8 px gap (default) separates windows from each other and from the screen edge.

New windows join the end of the stack on the monitor they open on. When a window closes, the rest
re-tile.

## CLI

| Command | What it does |
| --- | --- |
| `ktwm` | Start tiling |
| `ktwm --dry-run` | Run normally, but print the rects it would apply instead of moving windows |
| `ktwm --exit-after <secs>` | Quit (and restore) on its own after `secs` seconds; used by live tests |
| `ktwm list` | Print every top-level window with its classification (`tile`, `float`, `ignore`) and the reason. Read-only |
| `ktwm list --rects` | Same, plus each window's visible frame rect |

`ktwm list` identifies windows by HWND, executable, and class name, never by title
([Security and privacy](security-and-privacy.md)).
