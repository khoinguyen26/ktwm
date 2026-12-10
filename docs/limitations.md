# Known Limitations

ktwm is a minimal, pre-MVP tiling window manager:

- **Fixed layouts**: master/stack for 2–3 windows, two rows for 4 or more, chosen by the window
  count. No BSP, columns, or monocle mode, and no way to pick a layout.
- **Workspaces are ktwm's own**: nine numbered ones per monitor plus the remote workspace (`RDP`),
  not renamable, and not remembered after quitting. They are separate from Windows virtual desktops,
  which ktwm ignores (windows on other desktops are cloaked, so they are skipped until shown); there
  is no public API for moving other apps' windows between virtual desktops.
- **Parked windows stay in the taskbar and `Alt+Tab`**: workspaces hide windows by moving them
  off-screen, so Windows still lists them. Activating one shows its workspace.
- **A minimal bar**: the workspace bar shows numbers only. It cannot be clicked, hidden, moved,
  or restyled, and windows you maximize cover it.
- **Only app rules are configurable**: the [config file](configuration.md) holds app rules
  (open an app on a workspace, or float it). Hotkeys, the gap (8 px), the master ratio (50%), and
  the bar's size and colours are fixed at build time.
- **App rules are simple**: they match an app by executable and window class, never by title, so
  Store apps (all `ApplicationFrameHost.exe`) cannot be told apart. A rule cannot pick a monitor:
  the window goes to the workspace of the monitor it opens on. Rules are read at startup and on
  `Alt+Shift+R`, not when the file changes.
- **Classification is heuristic** ([Compatibility](compatibility.md)): a wrongly tiled app can be
  floated by hand with `Alt+Shift+Space`, or every time with a `float` rule. Built in, ktwm knows
  only Remote Desktop (`mstsc.exe`) and Hyper-V VM Connection (`vmconnect.exe`) by name; they go
  to the remote workspace.
- **Full-screen remote sessions cover every workspace**: ktwm cannot park them without ending full
  screen, so they stay on screen until you leave full screen.
- **No mouse integration**: dragging a tiled window does not reorder it; the next re-tile snaps it
  back.
- **No Win-key hotkeys**: Windows reserves most `Win+` combinations, and overriding them needs a
  low-level keyboard hook, which the MVP avoids.
- **Elevated windows** are floated unless ktwm itself runs as administrator.
- **Window order is not remembered**: after a restart, windows are tiled in the order Windows lists
  them.
- **Sleep can move a window to the primary monitor**: when a monitor flickers off and on during
  wake, its workspaces and parked windows stay with it, but a window shown on it may end up tiled
  on the primary monitor. Move it back by dragging it, or with `Win+Shift+Left`/`Right`.
- **Focus changes can be refused**: Windows sometimes blocks `SetForegroundWindow`; the focus
  hotkeys may then flash the taskbar button instead of focusing.
