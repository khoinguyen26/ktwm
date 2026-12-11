# Design: Move and Focus Across Monitors

**Status: accepted, implemented and live-tested (2026-12-11)** (see [Live test](#live-test)). The user-facing behaviour is in `docs/controls.md`
(Hotkeys, Monitors); this page keeps the reasoning. Where they differ, that doc and the code win.

## Goal

With more than one monitor, send the focused window to the other monitor, and move focus to the
other monitor, from the keyboard. Today the only way is the mouse: drag the window, or click a
window on the other screen.

Not in scope: floating windows and remote sessions (drag them), rules that name a monitor (see
[Rules that name a monitor](#rules-that-name-a-monitor)), moving a window to a numbered workspace
of the other monitor in one key, and swapping the contents of two monitors.

## Decisions

1. **Keys**: `Alt+Shift+,` and `Alt+Shift+.` focus the monitor to the left and to the right;
   `Ctrl+Alt+Shift+,` and `Ctrl+Alt+Shift+.` move the focused window there. Adding `Ctrl` moves
   the window, as with the workspace keys (`Alt+Shift+N` / `Ctrl+Alt+Shift+N`).
2. **Left and right are by screen position**: monitors are ordered by the left edge of their work
   area, then the top edge (for monitors stacked one above the other), and the order wraps. With
   two monitors both keys reach the other one. Detached monitors (waiting to come back after
   sleep) are skipped.
3. **A moved window joins the end of the layout on the other monitor's shown workspace**, as when
   it is dragged there. The monitor it left closes the gap. Focus stays on the moved window: it is
   still on screen, so following it is natural (unlike `Ctrl+Alt+Shift+N`, which parks it).
4. **Only tiled windows move.** A floating window (floated with `Alt+Shift+Space`, a dialog, an
   admin window) and a window of the remote workspace are left alone; drag them. Nothing moves
   either when the other monitor shows the remote workspace: the window would join it and float,
   left behind on the monitor it came from.
5. **Focusing a monitor focuses the window that had focus there last**, if it is still on the
   shown workspace, else its first window. That is what `Alt+Shift+N` does for a workspace. The
   window focused on the monitor being left is remembered the same way, so going back returns to
   it.
6. **An empty monitor gets the desktop, and the mouse pointer moves to its middle.** The workspace
   keys act on the monitor of the focused tiled window, or, when the desktop has focus, on the
   monitor under the pointer. Focusing the desktop alone would leave the pointer on the old
   monitor, and `Alt+Shift+N` would then act on the wrong one. Moving the pointer only in this case
   keeps the existing rule and leaves the pointer alone otherwise.
   A window that is maximized on the shown workspace counts as a window there: it gets focus, not
   the desktop behind it.

## Alternatives considered

- **`Alt+Shift+Left` / `Alt+Shift+Right`.** Easier to remember, but `RegisterHotKey` takes a key
  from every app: VS Code and Visual Studio use `Alt+Shift+Left/Right` to shrink and expand a
  selection, and Word to promote and demote headings. Rejected. `,` and `.` (`VK_OEM_COMMA` and
  `VK_OEM_PERIOD`, the same keys on any layout) are rarely bound with `Alt+Shift`, and they sit
  under `<` and `>` on US keyboards, which reads as left and right.
- **Monitor numbers** (`ktwm-cli list` order: primary first). Rejected: "the next monitor" by number
  can be the one on the left, and the primary changes when docking.
- **ktwm remembers the focused monitor itself**, so the pointer never moves. Rejected for now: it
  changes how every workspace key finds its monitor, and a click on the other monitor would have to
  update it too. Moving the pointer to an empty monitor is the smaller change.
- **Always moving the pointer with focus** (komorebi's "mouse follows focus"). Rejected: the
  pointer jumping on every focus change is surprising, and nothing needs it while a window has
  focus.
- **Moving floating windows** to the same relative place on the other monitor. Left out for now:
  it needs a rect for a window ktwm does not lay out, scaled across monitors of different sizes.
  Drag them.

## Rules that name a monitor

`docs/design/rules.md` (decision 3) deferred rules that pick a monitor until this work. They stay
deferred: monitor numbers change when a monitor is unplugged or the primary changes, so a rule
would need a stable name for a monitor (its device name, or its position), which is a discussion
of its own.

## Implementation

- `src/engine/command.rs`: `Key::Comma`, `Key::Period`, `Direction` (`Left`, `Right`), and the
  commands `FocusMonitor(Direction)` and `SendToMonitor(Direction)`.
- `src/engine/model/beside.rs`: `Model::beside` (the monitor next to one, decision 2) and
  `Model::send_beside` (decisions 3 and 4, on top of `Model::move_to`, the drag path), with tests.
- `src/win32/runtime/monitors.rs`: the two commands. Focus goes through `focus_workspace`, as for
  the workspace keys; the pointer moves with `SetCursorPos`.
- `src/win32/hotkeys.rs`: the two keys' virtual-key codes.

## Risks to check live

- **Different scaling**: moving a window to a monitor with another DPI sends the app
  `WM_DPICHANGED`, and many apps resize themselves to the size Windows suggests. The settle passes
  apply the tile again, as after a drag; check that the window ends exactly in its tile.
- **Focus lock**: focusing a window on the other monitor goes through `SetForegroundWindow`, which
  Windows allows from a hotkey handler; check that the window really gets focus, and that the
  desktop does on an empty monitor.
- The keys on the user's keyboard layout, and that no running app already owns them.

## Live test

Run 2026-12-11, `ktwm-cli.exe --exit-after 60` with an empty config, on two monitors side by side:
monitor 1 (primary, left) 1920x1080 at 100%, monitor 2 (right) 1920x1200 at 125%. Three Notepad
windows plus four maximized apps (VS Code, Brave, Teams, Outlook) tiled on monitor 1; monitor 2
empty. A script pressed the keys and read `ktwm-cli list --rects`, the foreground window and the
pointer after each one.

| Step | Result |
| --- | --- |
| `Ctrl+Alt+Shift+.` on a Notepad (100% to 125%) | Moved to monitor 2 and filled its tiles exactly (`1928,38 1904x1114`: below the 30 px bar at 125%, 8 px gaps) after `WM_DPICHANGED`; kept focus; monitor 1 closed the gap |
| `Alt+Shift+,` | Focus went to monitor 1's first window |
| `Alt+Shift+.` | Focus went back to the moved Notepad (remembered when leaving monitor 2) |
| `Ctrl+Alt+Shift+.` again (125% to 100%) | Wrapped to monitor 1, joined the end of its layout; monitor 2 empty |
| `Alt+Shift+.` to the empty monitor | The desktop got focus and the pointer moved onto monitor 2 |
| `Alt+Shift+3`, then `Alt+Shift+1` | Switched monitor 2's workspace (the pointer's monitor), not monitor 1's |
| `Alt+Shift+Q` | All 7 windows restored: `ktwm-cli list --rects` before and after identical; no recovery file left |

The test script was not DPI aware, so it read the pointer in scaled coordinates: `2688,480` is
the middle of monitor 2 (`2880,600`) scaled down by 125% from the monitor's corner.

Not covered: monitors stacked one above the other, three monitors, and a target monitor showing
the remote workspace (unit tests cover all three).
