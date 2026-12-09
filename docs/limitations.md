# Known Limitations

ktwm is a minimal, pre-MVP tiling window manager:

- **Fixed layouts**: master/stack for 2–3 windows, two rows for 4 or more, chosen by the window
  count. No BSP, columns, or monocle mode, and no way to pick a layout.
- **No workspaces**: ktwm does not switch or move windows between workspaces, and ignores Windows
  virtual desktops (windows on other desktops are cloaked, so they are skipped until shown). There
  is no public API for moving windows between virtual desktops.
- **No config file**: hotkeys, the gap (8 px), and the master ratio (55%) are fixed at build time.
- **No per-app rules**: classification is heuristic ([Compatibility](compatibility.md)); a wrongly
  tiled app can be floated by hand with `Alt+Shift+Space`.
- **No mouse integration**: dragging a tiled window does not reorder it; the next re-tile snaps it
  back.
- **No Win-key hotkeys**: Windows reserves most `Win+` combinations, and overriding them needs a
  low-level keyboard hook, which the MVP avoids.
- **Elevated windows** are floated unless ktwm itself runs as administrator.
- **Window order is not remembered**: after a restart, windows are tiled in the order Windows lists
  them.
- **Focus changes can be refused**: Windows sometimes blocks `SetForegroundWindow`; the focus
  hotkeys may then flash the taskbar button instead of focusing.
