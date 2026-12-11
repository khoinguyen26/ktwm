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
  workspace numbers. ktwm writes it only when you change a rule in the
  [rules window](configuration.md#the-rules-window), and then changes only that rule.
- **Writes**: window position and size (`SetWindowPos`, `SetWindowPlacement`; windows on hidden
  workspaces are moved off-screen), the foreground window (`SetForegroundWindow`), and the recovery
  file below. It sends no input or messages to other apps.
- **Shows**: one bar per monitor with workspace numbers only (no titles, icons, or app names), a
  tray icon whose tooltip and menu say only `ktwm`, app rules, pause or resume, and quit, the
  rules window (your rules, and the running apps by executable name and icon; never window
  titles) with every monitor dimmed behind it, and (without a console) message boxes for errors
  you must act on, which name hotkeys and config-file lines, never windows.

ktwm does not inject code into other processes, use undocumented APIs, or need administrator
rights.

## Data Handling

- No network access and no telemetry.
- Your config file is written only from the rules window, as described above; it never holds
  window titles or handles.
- One other file written, and only while windows are parked on hidden workspaces:
  `%LOCALAPPDATA%\ktwm\parked.tsv` ([Recovery](recovery.md)). It lists each parked window's HWND,
  process ID, executable name, class name, and original placement, never its title, and is deleted
  as soon as nothing is parked. Everything else, including workspace membership, is kept in memory
  only.
- Logs go to the console (stderr) of `ktwm-cli.exe`; `ktwm.exe`, which has no console, writes no
  log at all. Logs and the output of `ktwm-cli list` and `--dry-run` identify
  windows by HWND, executable name, and class name, **never by title**: titles often contain
  document names, e-mail subjects, or URLs.

When sharing output in a bug report, still check it first: executable names show which apps you
had open.

## Running as Administrator

An unelevated ktwm cannot move elevated windows (Windows' User Interface Privilege Isolation) and
floats them instead. Running ktwm as administrator lets it tile them, but gives a hotkey-driven
process full rights. Only do it if you need it.
