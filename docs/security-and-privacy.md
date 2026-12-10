# Security and Privacy

## What ktwm Reads and Does

ktwm uses ordinary, documented Win32 APIs:

- **Reads**: the list of top-level windows and, for each one, its class name, styles, owner,
  visibility, cloaked state, placement, frame rect, process ID and executable name, and title (title
  only to skip untitled helper windows; see below).
- **Listens**: out-of-context WinEvents (window shown, hidden, destroyed, minimized, restored,
  focused, moved or sized) and its own registered hotkeys. It installs no keyboard or mouse hook and
  never sees what you type.
- **Reads your config file**, `%APPDATA%\ktwm\config.toml`, if it exists
  ([Configuration](configuration.md)). It holds what you wrote: executable and class names and
  workspace numbers. ktwm never writes it.
- **Writes**: window position and size (`SetWindowPos`, `SetWindowPlacement`; windows on hidden
  workspaces are moved off-screen), the foreground window (`SetForegroundWindow`), and the recovery
  file below. It sends no input or messages to other apps.
- **Shows**: one bar per monitor with workspace numbers only (no titles, icons, or app names), a
  tray icon whose tooltip and menu say only `ktwm`, pause or resume, and quit, and (without a
  console) message boxes for errors you must act on, which name hotkeys and config-file lines,
  never windows.

ktwm does not inject code into other processes, use undocumented APIs, or need administrator
rights.

## Data Handling

- No network access and no telemetry.
- One file written, and only while windows are parked on hidden workspaces:
  `%LOCALAPPDATA%\ktwm\parked.tsv` ([Recovery](recovery.md)). It lists each parked window's HWND,
  process ID, executable name, class name, and original placement, never its title, and is deleted
  as soon as nothing is parked. Everything else, including workspace membership, is kept in memory
  only.
- Logs go to the console (stderr) of `ktwm.exe`; `ktwmw.exe`, which has no console, writes no
  log at all. Logs and the output of `ktwm list` and `--dry-run` identify
  windows by HWND, executable name, and class name, **never by title**: titles often contain
  document names, e-mail subjects, or URLs.

When sharing output in a bug report, still check it first: executable names show which apps you
had open.

## Running as Administrator

An unelevated ktwm cannot move elevated windows (Windows' User Interface Privilege Isolation) and
floats them instead. Running ktwm as administrator lets it tile them, but gives a hotkey-driven
process full rights. Only do it if you need it.
