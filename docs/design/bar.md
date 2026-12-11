# Design: Workspace Bar

**Status: accepted and implemented.** The user-facing behaviour is documented in
`docs/controls.md` (Workspace bar); this page keeps the reasoning. Where the two differ, those docs
and the code win.

## Goal

See at a glance which workspace each monitor shows and which other workspaces hold windows,
without pressing a key or reading the console. Today the only signal is the console line
`monitor M shows workspace N`.

Not in scope: clicking the bar (added later: `clickable-bar.md`), window titles or app icons, a clock or other widgets, a tray icon,
colours or size from a config file, a hotkey to hide the bar, animations.

## What other tiling managers do

| | komorebi | GlazeWM | Proposed for ktwm |
|---|---|---|---|
| Bar | `komorebi-bar`, a separate process | Zebar, a separate process | inside the `ktwm` process |
| Talks to the WM over | a named pipe | an IPC socket | nothing: same thread, same state |
| Space for the bar | the WM leaves an offset at the top of the work area | the WM's top gap is set to the bar's height | ktwm leaves the bar's height out of the area it tiles |
| Registers a Windows AppBar | no | no | no |

Neither reserves space through the shell; the window manager simply tiles below the bar. ktwm has
no IPC and no config file, so a separate bar process would need both. One process also means the
bar can never outlive ktwm or show stale state.

## Proposal

### What it looks like

One bar per monitor docked across the top of the monitor's work area (the screen minus the
taskbar), edge to edge, 24 px tall at 100% scaling and scaled with the monitor's DPI. The tiles
start one gap below it.

```text
┌──────────────────────────────────────────────────────────────┐
│                           2 [4] 7                            │  ← the bar, 24 px
├──────────────────────────────────────────────────────────────┤  ← grey line
│  ┌──────────────┐ ┌──────────┐                               │  ← gap, then tiles
```

- It lists the **shown workspace and every workspace that holds windows**, in number order. A
  workspace holds windows when it has a tiled or parked window, or a minimized or maximized one
  that will return to it. Floating windows belong to no workspace and do not count.
- The shown workspace is drawn as a filled block (white text on a lighter grey); the others as
  plain grey text. Empty workspaces that are not shown are left out.
- At startup every window is on workspace 1, so the bar reads just `1` until windows are moved.
- Each label is a square cell as wide as the bar is tall, side by side, the group centered in
  the bar; it grows from the middle as workspaces fill up. The shown workspace's
  block is inset 3 px (scaled) in its cell, with small rounded corners (GDI `RoundRect`).
- Square corners and no DWM border: against the screen edges, Windows 11's rounding
  (`DWMWA_WINDOW_CORNER_PREFERENCE` set to `DWMWCP_DONOTROUND`, `DWMWA_BORDER_COLOR` set to
  `DWMWA_COLOR_NONE`) would only show gaps. A 1 px grey line painted along the bottom separates
  the bar from what is below and keeps it visible on a dark desktop.
- History: the first version was edge to edge; after the first live test it became a pill
  centered and sized to its labels, with rounded corners and a DWM outline; then a full-width
  version floating one gap in like a tile; then edge to edge again as a dock, keeping the pill's
  colours and current-workspace block, with the numbers first at the left, then centered.
- Fixed colours: a dark background (`#202020`) with a grey bottom line (`#505050`), grey numbers
  (`#A0A0A0`), and the shown workspace in white on a lighter grey (`#484848`). An earlier blue
  block was replaced by the grey after the live test. Font: Segoe UI semibold, 9 pt, scaled with
  DPI. No config file, so these are constants like the gap and the ratio. Hover and press
  blocks (`#333333`, `#3C3C3C`) came with the clickable bar (`clickable-bar.md`).
- Numbers only, and the fixed label `RDP` for the remote workspace (`remote-workspace.md`), in a
  cell two squares wide: no titles, consistent with the privacy rules.

Alternatives:

- **Corner overlay**: a small always-on-top badge that clicks pass through. Takes no space, but
  covers a corner of a tiled window, and covers full-screen apps unless ktwm detects them.
- **Transient OSD**: a large number in the middle of the monitor for about 0.7 s after a switch.
  No persistent UI and no layout change, but nothing to glance at later.
- **All nine numbers**, empty ones dimmed: steadier, but wider and mostly empty.

Chosen: a bar docked edge to edge at the top, showing the shown and occupied workspaces.

### Space for the bar

The engine tiles each monitor's work area minus the bar's 24 px (scaled) at the top, and the
tiles keep their usual gap below it. Nothing tiled ever overlaps the bar, so the bar need not be
topmost.

Not a Windows AppBar (`SHAppBarMessage`). An AppBar shrinks the system work area for every app,
which would also make maximized windows stop under the bar, but:

- It changes shell state that is supposed to be released when the bar goes; after a crash Windows
  can keep the reserved strip until Explorer notices.
- Every registration change broadcasts `SPI_SETWORKAREA`, which ktwm already handles with a full
  re-scan: ktwm would react to its own bar.
- It needs the `Win32_UI_Shell` feature and a callback protocol for full-screen apps and taskbar
  moves.

The cost of not registering: a window the user maximizes covers the bar until it is restored, and
apps that place themselves at the top of the work area may overlap it. Both are acceptable: user
intent wins, and the bar is only a display.

### The bar window

- A `WS_POPUP` window of ktwm's own class `ktwm-bar`, with `WS_EX_TOOLWINDOW` (no taskbar button,
  not in `Alt+Tab`) and `WS_EX_NOACTIVATE` (clicking it never takes focus; `WM_MOUSEACTIVATE`
  returns `MA_NOACTIVATE`). Clicks did nothing at first; a left click on a label now shows that
  workspace (`clickable-bar.md`).
- **Not topmost.** Full-screen apps, maximized windows and floating windows can cover it. Nothing
  tiled can.
- Shown with `SW_SHOWNOACTIVATE`; moved with `SetWindowPos(..., SWP_NOACTIVATE | SWP_NOZORDER)`.
  The bar is ktwm's own window on ktwm's own thread, so these calls cannot hang on another app.
- Painted with GDI in `WM_PAINT`: fill the background, then `DrawTextW` per label. The labels to
  draw live in a thread-local of their own, copied out before any GDI call, never inside the
  `Runtime` borrow, so a paint re-entered from a Win32 call cannot hit a busy `RefCell`.
- Repainted (`InvalidateRect`) only when a monitor's labels change: after a switch, a move to
  another workspace, a window opening or closing, or a re-scan.
- Created, moved, and destroyed to match the monitor list on every re-scan (startup,
  `Alt+Shift+R`, display and work-area changes). DPI comes from `GetDpiForMonitor`, already in
  `Win32_UI_HiDpi`.

### Safety

- The bar is ktwm's own window. ktwm already ignores its own process when tiling (and the bar is a
  tool window, which is ignored first), and its WinEvent hooks skip its own process, so the bar
  never enters the layout and its moves trigger nothing.
- **Pause** hides the bars and **resume** shows them again. **Quit** destroys them. After a
  **crash** they disappear with the process: there is nothing to recover and the recovery file is
  unchanged.
- The window-safety rule "never hide a window" is about other apps' windows; hiding ktwm's own bar
  on pause is fine. `AGENTS.md` will say so.
- `--dry-run` shows the bar too, so the rects it prints are the ones a real run would apply.
- `ktwm-cli list` run beside a running ktwm lists each bar as `ignore (tool-window)`, executable
  `ktwm-cli.exe`, class `ktwm-bar`.
- No new dependencies and no new `windows` features: `Win32_Graphics_Gdi`,
  `Win32_Graphics_Dwm`, `Win32_UI_HiDpi` and `Win32_UI_WindowsAndMessaging` were already
  enabled.

## Code changes

**Engine** (`src/engine/`, unit-tested):

- `bar.rs` (new): `BAR_HEIGHT` (at 96 DPI); `split(work_area, height) -> (bar, tiles)`;
  `labels(shown, occupied) -> Vec<Label>` (shown and occupied workspaces in order, the shown one
  marked); `place(rect, count, inset) -> Bar` (each label's cell, centered).
- `model.rs`: `occupied(monitor) -> Vec<Workspace>`, counting tiled, parked and suspended windows.
  `set_monitors` keeps taking the area to tile; the runtime passes the area below the bar.

**Win32** (`src/win32/`):

- `bar.rs` (new): register the class, create, move, show and hide bars per monitor, paint, and
  scale with DPI. Every `unsafe` block with a `// SAFETY:` comment.
- `runtime.rs`: after `rescan`, split each work area, sync the bars, and pass the tile areas to the
  model; after every `apply`, push each monitor's labels to the bars; hide and show them on pause
  and resume.
- `app.rs`: destroy the bars on every exit path before destroying the hidden window.

**Docs**, in the implementing change: `AGENTS.md` (scope: the workspace bar is in, other UI is not;
the rule about hiding applies to other apps' windows), `docs/controls.md` (Layout: tiles start
below the bar; Workspaces: replace "there is no on-screen indicator"), `docs/limitations.md`,
`docs/compatibility.md` (maximized and full-screen windows cover the bar), README, and this page
marked accepted.

## Risks to check live

- `Win+D` (show desktop) and `Win+M`: whether the bar disappears with the other windows, and comes
  back when they do. Checked live: the bar is not minimized and stays on screen, like the taskbar.
- Explorer restarting, and the taskbar moving to another edge or auto-hiding: the work area
  changes and the bar should follow on the next re-scan.
- Moving between monitors of different DPI, and changing the scale while ktwm runs.
- Clicking the bar: focus must stay where it was.
- Text crispness at 125%, 150% and 175% scaling.

## Testing

- Engine unit tests: `split` (bar on top edge to edge, tiles below, small work areas), `labels`
  (only shown, shown among occupied, shown empty, suspended windows count, floating windows do
  not), `place` (labels centered, staying centered as the list changes, labels that do not
  fit), DPI scaling, and that `occupied` follows `show`, `send`, `remove`, and monitor
  unplugging.
- Live, following the `live-window-test` skill with `--exit-after`: a bar on each monitor; labels
  update on `Alt+Shift+N` and `Ctrl+Alt+Shift+N` and when a window closes; tiles start below the
  bar; pause hides it; quit removes it; `ktwm-cli list --rects` before and after shows every window
  restored.

## Decisions

1. A bar docked edge to edge across the top of each monitor's work area, reserved by ktwm's own
   layout, not a Windows AppBar.
2. It shows the shown workspace and those holding windows; empty ones are left out.
3. Display only: clicks do nothing and never take focus. Replaced on 2026-12-11 by
   `clickable-bar.md`: a left click on a label shows that workspace; the bar still never takes
   focus.
4. Inside the `ktwm` process, painted with GDI; no new dependencies.
5. Fixed dark colours; following Windows' light/dark mode and accent colour can come later.
