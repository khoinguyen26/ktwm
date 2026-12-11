# Recovery

ktwm never hides, cloaks, or minimizes windows. The only windows it moves off-screen are those on
hidden workspaces ("parked", [Workspaces](controls.md#workspaces)), and while any window is parked
it keeps a recovery file so a crash cannot strand them.

## Normal Restore

When ktwm first manages a window, it records the window's placement (position, size, and whether it
was maximized) in memory, before un-maximizing, tiling, or parking it. These all restore every
managed window to that placement, parked windows included, maximizing again the windows that were
maximized:

- `Alt+Shift+P` (pause), and `Alt+Shift+Q` (quit), or **Pause** and **Quit** in the tray icon's
  menu
- `Ctrl+C` or closing the console window `ktwm-cli.exe` runs in
- signing out, restarting, or shutting down Windows
- `--exit-after` expiring
- a panic inside ktwm (it restores, then exits)

Windows on the [remote workspace](controls.md#remote-workspace) are the exception: ktwm records
their placement again each time it parks one, so a parked remote window comes back to where it last
was on screen, and one that is on screen is not touched, because ktwm never moved it.

Restoring does not activate the windows, so focus stays where it was (maximizing has no
non-activating form, so windows that were maximized take focus briefly).

Windows that closed in the meantime are skipped. Windows that are not responding are skipped too;
if one of them was parked, it stays in the recovery file.

## The Recovery File

While at least one window is parked, ktwm keeps `%LOCALAPPDATA%\ktwm\parked.tsv`, one line per
parked window: its HWND, process ID, executable name, class name, and the placement it had before
ktwm first moved it (for a window of the remote workspace: before ktwm last parked it). It never contains window titles. The file is written before a window is first
parked, and deleted as soon as nothing is parked, so after a clean exit it does not exist.

## After a Crash or a Kill

If ktwm was killed (Task Manager, `Stop-Process`) or crashed hard, it could not restore. Tiled
windows stay where they were, visible and usable. Parked windows are still open, and still in the
taskbar and `Alt+Tab`, but off-screen. To bring them back, either:

- run `ktwm-cli recover`, or
- start ktwm again: it finds the recovery file and brings those windows back before tiling.

`ktwm-cli recover` restores each window in the file to its original placement, provided it is still the
same window (same HWND, process, executable, and class), and deletes the file. It then moves any
other app window that is entirely off every monitor onto the primary monitor, which also covers a
lost or damaged file. Minimized windows, and windows on other Windows virtual desktops, are left
alone. It refuses to run while ktwm is running; quit ktwm instead, which restores everything.

Without ktwm at hand:

- To bring a window back from another monitor: focus it, then press `Win+Shift+Left` or
  `Win+Shift+Right`.
- To bring back an off-screen window: focus it with `Alt+Tab` or its taskbar button, press
  `Alt+Space`, choose **Move**, press an arrow key once, then move the mouse to drag it back.

## Uninstall

1. Press `Alt+Shift+Q` and check that the windows are back.
2. Remove any startup shortcut you created for ktwm (`Win+R`, `shell:startup`, `ktwm.lnk`).
3. Delete `ktwm-cli.exe` and `ktwm.exe`, and the `%LOCALAPPDATA%\ktwm` folder if it exists. ktwm installs no service,
   driver, or registry key.
