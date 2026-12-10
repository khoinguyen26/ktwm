---
name: ktwm-setup
description: Build, install, run at startup, use, troubleshoot, or uninstall the ktwm tiling window manager for Windows 11. Use when a user asks to set up ktwm, start it with Windows, switch to it from komorebi/GlazeWM/FancyZones, find out why a window is not tiled or a hotkey does nothing, get windows back after a crash, or remove ktwm.
---

# ktwm setup

ktwm is a small tiling window manager for Windows 11: a dwindle layout per monitor (each new window
takes half of the last tile; a two-row grid from four windows), driven by `Alt+Shift` hotkeys, restoring every window on pause or quit. It is built from source and has no
installer. An optional config file holds app rules (`docs/configuration.md`).

## Build

Requires Rust (rustup) with the MSVC toolchain and Visual Studio Build Tools (C++ workload).

```powershell
cargo build --release
# binary: target\release\ktwm.exe
```

Optionally copy it somewhere stable, such as `$env:LOCALAPPDATA\Programs\ktwm\ktwm.exe`.

## First run

1. Quit any other window manager first; two managers fight over the same windows:
   - komorebi: `komorebic stop`
   - GlazeWM: quit it from its tray icon
   - PowerToys FancyZones: turn it off in PowerToys settings
2. Save unsaved work (ktwm moves every open app window, and un-maximizes maximized ones to tile
   them; quitting maximizes them again). `ktwm list` shows beforehand what it will tile.
3. Run `ktwm.exe`. If a hotkey is already taken by another app, ktwm says which one. If the quit
   hotkey is taken, it exits without moving anything.

## Controls

| Keys | Action |
| --- | --- |
| `Alt+Shift+J` / `K` | Focus next / previous window |
| `Alt+Shift+Enter` | Swap the focused window with the master (the first tile) |
| `Alt+Shift+H` / `L` | Shrink / grow the master area |
| `Alt+Shift+T` | Switch between the default layout and dwindle at every count |
| `Alt+Shift+Space` | Float / tile the focused window |
| `Alt+Shift+R` | Re-read the config file and re-tile now |
| `Alt+Shift+P` | Pause (restore windows) / resume |
| `Alt+Shift+Q` | Quit (restore windows) |
| `Alt+Shift+1`…`9` | Show workspace 1–9 on the focused monitor |
| `Ctrl+Alt+Shift+1`…`9` | Move the focused window to workspace 1–9 on its monitor |

Workspaces are per monitor and need no setup: all windows start on workspace 1. Windows on hidden
workspaces are parked off-screen but stay in the taskbar and `Alt+Tab`; activating one shows its
workspace.
A bar across the top of each monitor lists the workspace it shows (highlighted) and the other
workspaces that hold windows; tiles start below it. It is display only.

CLI: `ktwm list` (how each window is classified, read-only; `off` = on no monitor), `ktwm --dry-run`
(print rects instead of moving), `ktwm --exit-after <secs>`, `ktwm recover` (after a crash),
`ktwm config check` and `ktwm config path` (the config file).

## App rules

To open an app on a workspace every time, or never tile it, write `%APPDATA%\ktwm\config.toml`
(`ktwm config path` prints the full path; create the folder if needed):

```toml
version = 1

[[rules]]
exe = "ms-teams.exe"   # the EXE column of `ktwm list`
workspace = 8          # 1-9 or "RDP"; only the app's first window unless windows = "all"

[[rules]]
exe = "Spotify.exe"
float = true
```

Run `ktwm config check` to validate it, then press `Alt+Shift+R` (or restart ktwm) to apply it.
Rules match by executable and optional `class`, never by window title. Full reference:
`docs/configuration.md`.

## Start with Windows

Simplest: a shortcut in the Startup folder.

```powershell
$exe = "$env:LOCALAPPDATA\Programs\ktwm\ktwm.exe"
$lnk = "$([Environment]::GetFolderPath('Startup'))\ktwm.lnk"
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$s.TargetPath = $exe; $s.WindowStyle = 7   # minimized console
$s.Save()
```

Remove `ktwm.lnk` from that folder to stop it starting.

## Troubleshoot

- **A window is not tiled**: run `ktwm list` and find it by executable/class; the reason column says
  why (owned dialog, not resizable, maximized, elevated, cloaked...). Elevated (admin) apps can only
  be tiled if ktwm itself runs as administrator.
- **A window should float**: press `Alt+Shift+Space` on it, or add a `float = true` rule for its
  executable (see App rules) to float it every time.
- **A rule does nothing**: run `ktwm config check` (ktwm also prints config errors at startup and
  on `Alt+Shift+R`), then `ktwm list`: the `RULE` column shows which rule applies to each window.
  Rules never apply to dialogs or ignored windows, and a `workspace` rule moves only an app's
  first window (`windows = "all"` for every one), only when ktwm first sees it.
- **Hotkeys do nothing**: another app registered the same `Alt+Shift+<key>` (ktwm printed it at
  startup), or ktwm is paused (`Alt+Shift+P`).
- **Windows keep jumping around**: another window manager is running; quit it.
- **A window vanished**: it is probably on another workspace (the bar lists the ones that hold
  windows). Click its taskbar button or `Alt+Tab` to it, and ktwm shows its workspace.
- **Gaps or overlaps around one app**: some apps draw their own frame. Apps with a minimum size get
  room for it (ktwm prints `will not shrink below`), unless the minimums cannot all fit on the
  monitor. Report the executable and class from `ktwm list` (never the window title).

## Recover after a crash

Tiled windows stay visible where they were. Windows that were parked on hidden workspaces are
off-screen: run `ktwm recover`, or just start ktwm again (it recovers them first). Both use
`%LOCALAPPDATA%\ktwm\parked.tsv`, which exists only while windows are parked. Without ktwm: focus
the window with `Alt+Tab`, press `Alt+Space`, choose **Move**, press an arrow key, then move the
mouse. Details: `docs/recovery.md`.

## Uninstall

1. `Alt+Shift+Q` and check that the windows are back.
2. Delete `ktwm.lnk` from the Startup folder, if you created it.
3. Delete `ktwm.exe` and, if they exist, `%LOCALAPPDATA%\ktwm` and `%APPDATA%\ktwm` (the
   config file). Nothing else is installed.
