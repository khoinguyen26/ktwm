# Compatibility

ktwm targets Windows 11 (x64). It may also work on Windows 10 1809+ but is not tested there. It
runs as a normal unelevated desktop process and declares per-monitor DPI awareness (v2), so every
coordinate it reads and writes is in physical pixels.

## Window Eligibility

ktwm looks only at top-level windows (`EnumWindows`, plus WinEvents for new ones). `ktwm list`
shows how each one is classified and why. Rules are checked in this order; the first match wins.

**Ignored** (never touched):

- not visible (`IsWindowVisible` is false) or cloaked (`DWMWA_CLOAKED` is non-zero: suspended UWP
  apps, windows on other virtual desktops)
- shell windows: `Progman`, `WorkerW`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`
- tool windows (`WS_EX_TOOLWINDOW`) and no-activate windows (`WS_EX_NOACTIVATE`)
- ktwm's own windows
- windows with an empty title (usually hidden helper windows; the title is checked in memory only)
- minimized windows; they rejoin the layout when restored

**Floated** (left where they are, kept out of the layout):

- owned windows (`GetWindow(GW_OWNER)` is set), such as dialogs and tool palettes
- windows that are not resizable (no `WS_THICKFRAME`), such as splash screens and fixed-size
  dialogs
- maximized windows and full-screen windows (covering the whole monitor with no caption); they
  rejoin when restored
- windows that ktwm failed to move, usually because they run as administrator (see below)
- windows you float with `Alt+Shift+Space`

**Tiled**: everything else.

These rules are a starting point. When an app is classified wrongly, run `ktwm list`, note its
executable, class, and reason, and refine the rule with a test in `src/engine/`.

## Known App Behaviors

- **Elevated (admin) windows**: Windows blocks an unelevated process from moving them (UIPI). ktwm
  floats them. To tile them, run ktwm as administrator (your choice; not recommended for daily use).
- **UWP / Store apps**: the managed window is the `ApplicationFrameWindow` owned by
  `ApplicationFrameHost.exe`, so `ktwm list` shows that executable, not the app's.
- **Minimum sizes**: some apps refuse to shrink below a minimum. Their tile overflows; ktwm does not
  fight it.
- **Invisible borders**: Windows 10/11 windows have an invisible resize border of about 7 px. ktwm
  tiles the visible frame (`DWMWA_EXTENDED_FRAME_BOUNDS`), so gaps look even.
- **Mixed-DPI monitors**: moving a window between monitors with different scaling can make the app
  resize itself; ktwm applies the position, then the size, to settle it.

## Other Window Managers

Only one window manager can run at a time. Quit komorebi, GlazeWM, and PowerToys FancyZones before
starting ktwm. Windows Snap can stay on, but snapping a tiled window is undone by the next re-tile.
