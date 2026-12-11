---
name: live-window-test
description: Safe procedure for running ktwm against the real Windows desktop - preflight checks for other window managers and unsaved work, read-only probes first, disposable test windows, a bounded run with --exit-after, and before/after verification that every window was restored. Use before any command that applies window positions (cargo run without list/--dry-run, the built ktwm-cli.exe), when asked to "try it", "run it live", "test on my desktop", or to reproduce a tiling, focus, or restore bug.
---

# Live window test

A live ktwm run moves **every** eligible window on the user's desktop, including the terminal this
session runs in. Treat it as an outward-facing action.

## 1. Try not to need it

Prefer, in order:

1. Unit tests in `src/engine/` (layout, classification, event handling).
2. `cargo run -- list` / `list --rects`: read-only.
3. `cargo run -- --dry-run`: full event loop, prints rects, moves nothing.

Go live only to check something these cannot: real apps' reactions, focus, restore, DPI.

## 2. Preflight

Run these and report the results:

```powershell
# Other window managers fight over the same windows
Get-Process komorebi, glazewm, PowerToys.FancyZones -ErrorAction SilentlyContinue |
  Select-Object Name, Id
# Elevation (an elevated ktwm can move admin windows too)
([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
  [Security.Principal.WindowsBuiltInRole]::Administrator)
```

- If another window manager is running, ask the user to quit it. Do not stop it yourself.
- **Ask the user before the run**, unless they have already authorized live runs in this session.
  Name the action: "Run ktwm live for 20 seconds? It will rearrange all open windows, then put them
  back." Mention any unsaved work they should save first.

## 3. Disposable windows

Open a few windows that are safe to move. Classic Notepad works well; the modern Notepad restores
tabs between sessions, which is also fine:

```powershell
1..3 | ForEach-Object { Start-Process notepad }
```

## 4. Bounded run with before/after

```powershell
cargo build
.\target\debug\ktwm-cli.exe list --rects > $env:TEMP\ktwm-before.txt
.\target\debug\ktwm-cli.exe --exit-after 20     # restores and exits on its own
.\target\debug\ktwm-cli.exe list --rects > $env:TEMP\ktwm-after.txt
Compare-Object (Get-Content $env:TEMP\ktwm-before.txt) (Get-Content $env:TEMP\ktwm-after.txt)
```

- Always pass `--exit-after`, so the run ends and restores even if a hotkey fails to register or the
  terminal loses focus.
- Expect `Compare-Object` to show nothing except windows that opened or closed during the run. Any
  other difference is a restore bug: report it with the rows involved.
- `list` output has no titles; keep it that way in anything you paste.

## 5. If something goes wrong

- `Alt+Shift+Q` quits and restores.
- Last resort: `Stop-Process -Name ktwm`. This skips restore: tiled windows stay visible where they
  were, and windows parked on hidden workspaces stay off-screen until `ktwm-cli recover` runs. Run it,
  then compare with `ktwm-before.txt` (`ktwm-cli list` shows `off` as the monitor of anything still
  off-screen).
- When testing workspaces, check after the run that `%LOCALAPPDATA%\ktwm\parked.tsv` is gone; a
  leftover file means a parked window was not restored.
- Note what happened (event sequence, executable/class of the affected window) and turn it into an
  engine test before fixing.

## 6. After

Close the Notepad windows you opened (they have no content to save) and tell the user the run is
finished and whether the windows were restored.
