# Compatibility

ktwm targets Windows 11 (x64). It may also work on Windows 10 1809+ but is not tested there. The
release files are x64 only, and need no Visual C++ runtime: the C runtime is linked in. It
runs as a normal unelevated desktop process and declares per-monitor DPI awareness (v2), so every
coordinate it reads and writes is in physical pixels.

## Window Eligibility

ktwm looks only at top-level windows (`EnumWindows`, plus WinEvents for new ones). `ktwm-cli list`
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
| `elevated` | its process runs as administrator and ktwm does not, so Windows would refuse to move it (see below). App rules do not change this |
| `rule` | a `float = true` [app rule](configuration.md) matches it. A matching `workspace` rule does not float the window; it skips the `remote` check below, and the remaining rules decide |
| `remote` | a Remote Desktop session window (`mstsc.exe`, class `TscShellContainerClass`) or Hyper-V VM Connection window (`vmconnect.exe`, class starting `WindowsForms10.Window.`): floats on the [remote workspace](controls.md#remote-workspace). When such a window is maximized or full screen it shows `maximized` or `fullscreen` instead, and it is never un-maximized, not even by a scan |
| `maximized` | you maximized it while ktwm runs; rejoins the layout at its old place when restored. Windows that are already maximized when ktwm starts, or when you press `Alt+Shift+R`, are un-maximized and tiled instead; pause and quit maximize them again |
| `fullscreen` | no caption and covers its whole monitor (games, video); rejoins when restored |
| `not-resizable` | no `WS_THICKFRAME`, such as splash screens and fixed-size dialogs |
| `unmovable` | ktwm failed to move it, such as an admin window whose process ktwm could not query; kept floating until it closes |
| `user` | you floated it with `Alt+Shift+Space` |

**Tiled**: everything else.

These rules are a starting point. When an app is classified wrongly, run `ktwm-cli list`, note its
executable, class, and reason. To float it every time, add a `float` rule to your
[config file](configuration.md); if the built-in rule itself is wrong, refine it with a test in
`src/engine/classify.rs`.

## Known App Behaviors

- **Elevated (admin) windows**: Windows blocks an unelevated process from moving them (UIPI), so
  ktwm floats them as `elevated` without trying. Task Manager is the common one: Windows starts it
  as administrator for administrator accounts, without a UAC prompt. To tile them, run ktwm as
  administrator (your choice; not recommended for daily use).
- **Remote Desktop and Hyper-V**: their sessions go to the
  [remote workspace](controls.md#remote-workspace), because resizing their window resizes the
  remote screen. Things to know:
  - These apps can capture the keyboard, and then ktwm's hotkeys reach the remote machine while
    the session has focus. Click the taskbar or another window to get them back.
    - Remote Desktop captures it in full screen by default ("Apply Windows key combinations: Only
      when using the full screen", `keyboardhook:i:2`). "On this computer" (`keyboardhook:i:0`)
      never captures it.
    - Hyper-V VM Connection captures it as its Hyper-V setting says (Hyper-V Manager → Hyper-V
      Settings → Keyboard). With "Use on the virtual machine" it captures it **even when
      windowed**, so `Alt+Shift+0`, which focuses a session, leaves you in the VM. Choose "Use on
      the virtual machine only when running full screen" to keep ktwm's hotkeys while windowed.
  - Moving a full-screen session off its monitor makes the app leave full screen, so ktwm never
    parks one: it covers every workspace until you leave full screen.
  - VM Connection started from an elevated Hyper-V Manager runs as administrator, so ktwm cannot
    park it and floats it as `elevated`. Members of the local **Hyper-V Administrators** group
    can run it unelevated.
  - Other remote clients (Windows App / `msrdc.exe`, VMware, VirtualBox, VNC) are not recognised
    and tile like any app; `Ctrl+Alt+Shift+0` moves one to the remote workspace by hand, and an
    [app rule](configuration.md) with `workspace = "RDP"` sends it there when it opens.
- **UWP / Store apps**: the managed window is the `ApplicationFrameWindow` owned by
  `ApplicationFrameHost.exe`, so `ktwm-cli list` shows that executable, not the app's, and an
  [app rule](configuration.md) cannot tell one Store app from another.
- **Teams and the new Outlook**: their windows belong to `ms-teams.exe` (class `TeamsWebView`)
  and `olk.exe` (class `Outlook Host`), so app rules can name them. Each also keeps a hidden window
  of the same class, which ktwm ignores.
- **Minimum sizes**: some apps refuse to shrink below a minimum (VS Code and Teams, for example).
  ktwm notices on its settle pass, prints `will not shrink below WxH; making room`, and gives that
  window the space it needs from the windows beside it. Only when the minimums cannot all
  fit on the monitor do tiles overlap; ktwm never fights the app.
- **Parked windows**: windows on hidden workspaces sit off-screen. Apps that redraw only while
  visible (Chromium, Electron) pause drawing there, which is harmless. An app that moves itself
  back on screen while parked is re-parked by the next re-tile. Elevated windows cannot be parked,
  so they float like elsewhere.
- **Workspace bar**: ktwm keeps the top of each work area free for its bar, but Windows does not
  know about it: a maximized window, a full-screen app, or an app that places itself at the top of
  the work area can cover the bar. `ktwm-cli list` run beside ktwm shows each bar as
  `ignore (tool-window)`, executable `ktwm-cli.exe`, class `ktwm-bar`.
- **Invisible borders**: Windows 10/11 windows have an invisible resize border of about 7 px. ktwm
  tiles the visible frame (`DWMWA_EXTENDED_FRAME_BOUNDS`), so gaps look even.
- **Mixed-DPI monitors**: moving a window between monitors with different scaling can make the app
  resize itself; ktwm applies the position, then the size, to settle it.

## Other Window Managers

Only one window manager can run at a time. Quit komorebi, GlazeWM, and PowerToys FancyZones before
starting ktwm. Windows Snap can stay on, but snapping a tiled window is undone by the next re-tile.
