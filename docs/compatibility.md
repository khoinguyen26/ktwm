# Compatibility

ktwm targets Windows 11 (x64). It may also work on Windows 10 1809+ but is not tested there. It
runs as a normal unelevated desktop process and declares per-monitor DPI awareness (v2), so every
coordinate it reads and writes is in physical pixels.

## Window Eligibility

ktwm looks only at top-level windows (`EnumWindows`, plus WinEvents for new ones). `ktwm list`
shows how each one is classified, with the reason in brackets (such as `float (owned)`). Rules are
checked in this order; the first match wins. They are implemented in `src/engine/classify.rs`.

**Ignored** (never touched):

| Reason | Rule |
| --- | --- |
| `hidden` | not visible (`IsWindowVisible` is false) |
| `cloaked` | `DWMWA_CLOAKED` is non-zero: suspended UWP apps, windows on other virtual desktops |
| `shell` | class `Progman`, `WorkerW`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`, `Windows.UI.Core.CoreWindow` (Start, search), or `XamlExplorerHostIslandWindow` (Alt+Tab, Task View, Snap Layouts) |
| `tool-window` | `WS_EX_TOOLWINDOW` |
| `no-activate` | `WS_EX_NOACTIVATE` |
| `own-process` | ktwm's own windows |
| `untitled` | empty title: usually hidden helper windows (the title is checked in memory only) |
| `minimized` | minimized; rejoins the layout at its old place when restored |

**Floated** (left where they are, kept out of the layout):

| Reason | Rule |
| --- | --- |
| `owned` | has an owner (`GetWindow(GW_OWNER)`), such as dialogs and tool palettes, unless it is forced onto the taskbar (`WS_EX_APPWINDOW`) |
| `maximized` | you maximized it while ktwm runs; rejoins the layout at its old place when restored. Windows that are already maximized when ktwm starts, or when you press `Alt+Shift+R`, are un-maximized and tiled instead; pause and quit maximize them again |
| `fullscreen` | no caption and covers its whole monitor (games, video); rejoins when restored |
| `not-resizable` | no `WS_THICKFRAME`, such as splash screens and fixed-size dialogs |
| `unmovable` | ktwm failed to move it, usually because it runs as administrator (see below); kept floating until it closes |
| `user` | you floated it with `Alt+Shift+Space` |

**Tiled**: everything else.

These rules are a starting point. When an app is classified wrongly, run `ktwm list`, note its
executable, class, and reason, and refine the rule with a test in `src/engine/classify.rs`.

## Known App Behaviors

- **Elevated (admin) windows**: Windows blocks an unelevated process from moving them (UIPI). ktwm
  floats them. To tile them, run ktwm as administrator (your choice; not recommended for daily use).
- **UWP / Store apps**: the managed window is the `ApplicationFrameWindow` owned by
  `ApplicationFrameHost.exe`, so `ktwm list` shows that executable, not the app's.
- **Minimum sizes**: some apps refuse to shrink below a minimum (VS Code and Teams, for example).
  ktwm notices on its settle pass, prints `will not shrink below WxH; making room`, and gives that
  window the space it needs from the others in its column or row. Only when the minimums cannot all
  fit on the monitor do tiles overlap; ktwm never fights the app.
- **Parked windows**: windows on hidden workspaces sit off-screen. Apps that redraw only while
  visible (Chromium, Electron) pause drawing there, which is harmless. An app that moves itself
  back on screen while parked is re-parked by the next re-tile. Elevated windows cannot be parked,
  so they float like elsewhere.
- **Workspace bar**: ktwm keeps the top of each work area free for its bar, but Windows does not
  know about it: a maximized window, a full-screen app, or an app that places itself at the top of
  the work area can cover the bar. `ktwm list` run beside ktwm shows each bar as
  `ignore (tool-window)`, executable `ktwm.exe`, class `ktwm-bar`.
- **Invisible borders**: Windows 10/11 windows have an invisible resize border of about 7 px. ktwm
  tiles the visible frame (`DWMWA_EXTENDED_FRAME_BOUNDS`), so gaps look even.
- **Mixed-DPI monitors**: moving a window between monitors with different scaling can make the app
  resize itself; ktwm applies the position, then the size, to settle it.

## Other Window Managers

Only one window manager can run at a time. Quit komorebi, GlazeWM, and PowerToys FancyZones before
starting ktwm. Windows Snap can stay on, but snapping a tiled window is undone by the next re-tile.
