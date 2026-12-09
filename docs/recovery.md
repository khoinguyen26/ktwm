# Recovery

ktwm never hides, minimizes, or moves windows off-screen. The worst a crash can do is leave windows
where they were tiled: visible and usable.

## Normal Restore

When ktwm first manages a window, it records the window's placement (position, size, and whether it
was maximized) in memory, before un-maximizing it to tile it. These all restore every managed window
to that placement, maximizing again the windows that were maximized:

- `Alt+Shift+P` (pause), and `Alt+Shift+Q` (quit)
- `Ctrl+C` or closing the console window ktwm runs in
- signing out, restarting, or shutting down Windows
- `--exit-after` expiring
- a panic inside ktwm (it restores, then exits)

Windows that closed in the meantime are skipped.

## After a Crash or a Kill

If ktwm was killed (Task Manager, `Stop-Process`) or crashed hard, it could not restore. Nothing is
hidden, so:

- Move or resize windows as usual, or press `Win+Up` to maximize one.
- To bring a window back from another monitor: focus it, then press `Win+Shift+Left` or
  `Win+Shift+Right`.
- If a window is off-screen anyway (another app put it there): focus it with `Alt+Tab`, press
  `Alt+Space`, choose **Move**, press an arrow key once, then move the mouse to drag it back.

ktwm keeps no state files, so there is nothing to clean up. Starting ktwm again re-tiles from the
current positions.

## Uninstall

1. Press `Alt+Shift+Q` and check that the windows are back.
2. Remove any startup shortcut you created for ktwm.
3. Delete `ktwm.exe`. ktwm installs no service, driver, or registry key.
