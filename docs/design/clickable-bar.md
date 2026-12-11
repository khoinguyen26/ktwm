# Design: Clickable Bar

**Status: accepted 2026-12-11 and implemented; hover and press states added the same day.** The user-facing behaviour is in
`docs/controls.md` (Workspace bar); this page keeps the reasoning. It extends the workspace bar
(`bar.md`), whose decision 3 ("display only") it replaces.

## Goal

Switch workspaces with the mouse: a left click on a number on the bar shows that workspace on
that bar's monitor, the same as `Alt+Shift+N` there.

Not in scope: a way to reach an empty workspace by mouse, the scroll wheel, right or middle clicks, dragging windows onto a label (mouse-drag reordering stays out of scope), and
anything else on the bar.

## Behaviour

1. **The clicked bar's monitor switches**, not the focused one. With two monitors, clicking the
   left monitor's bar acts on the left monitor wherever focus is.
2. **Only labels on the bar can be clicked**: the shown workspace and those holding windows.
   Empty workspaces are not drawn, so the keys stay the way to reach one. Showing all nine to make
   them clickable was rejected in `bar.md` as wider and mostly empty.
3. **A click is press and release on the same label**, like a button: a press that slides off the
   label, or off the bar, does nothing. Clicking the shown workspace does nothing.
4. **`RDP` is clickable**, and does what `Alt+Shift+0` does: it focuses a session, which may then
   capture the keyboard (`remote-workspace.md`).
5. **Left button only.** Other buttons and the wheel do nothing.
6. **Focus** goes where `Alt+Shift+N` sends it: the window last focused on that workspace, else its
   first window, else the desktop. Clicking the bar itself still never takes focus
   (`WS_EX_NOACTIVATE`, `MA_NOACTIVATE`).
7. **Not while the rules window is open** (the dim covers the bars anyway) **or paused** (the
   bars are hidden).

## Hover and press

Added after the first live test, so the numbers read as buttons and slide-to-cancel is visible.
Grey, like the rest of the bar: an accent colour was rejected because the shown workspace's block
was blue once and became grey after the bar's first live test (`bar.md`); following the Windows
accent colour would move the shown block and the hover together, in a change of its own.

| Label | Block | Text |
| --- | --- | --- |
| Plain | none | grey `#A0A0A0` |
| Pointer over it | `#333333` | white |
| Button down on it, pointer still over it | `#3C3C3C` | white |
| The shown workspace, whatever the mouse does | `#484848` | white |

- The block has the shown workspace's shape: inset 3 px (scaled) in its cell, rounded corners.
- While the button is down, only the pressed label lights up, and only while the pointer stays on
  it: sliding off turns it plain, which says releasing will not click. Other labels do not light
  up until the button comes up.
- The pointer stays the arrow, as on the taskbar.
- `look(label, hovered, pressed) -> Look` in `src/engine/bar.rs` decides; unit-tested.

## How it works

- **Engine** (`src/engine/bar.rs`): `hit(cells, x, y) -> Option<Workspace>` finds the label under
  a point relative to the bar. A cell covers its left and top edges but not its right and bottom
  ones, so neighbouring cells never share a pixel. Unit-tested.
- **Bar window** (`src/win32/bar.rs`): `WM_LBUTTONDOWN` on a label remembers the bar and the label
  and captures the mouse (`SetCapture`), so a release off the bar still arrives and cancels the
  click. `WM_LBUTTONUP` releases the capture, and when the label under the pointer is the one
  pressed, posts `WM_APP_BAR_CLICK` (`WM_APP + 6`) to ktwm's hidden window with the bar's `HWND`
  and the workspace number. `WM_CAPTURECHANGED` forgets the press. The labels are read from the
  bar's own thread-local content, never from the runtime.
- **Hover**: `WM_MOUSEMOVE` stores the bar and the pointer's point (not the label: when the labels
  change under a still pointer, the paint finds the one now under it) and repaints only when the
  label under it changes. `TrackMouseEvent(TME_LEAVE)` asks for `WM_MOUSELEAVE`, which clears it;
  releasing the button asks again, in case the capture ended the request. Mouse moves reach the bar
  without it ever being active. Pause forgets the hover.
- **Hidden window** (`src/win32/app.rs`): `WM_APP_BAR_CLICK` calls `Runtime::bar_clicked`, which
  turns the bar's `HWND` back into its monitor (`Bars::monitor_of`; a bar destroyed by a re-scan
  since is ignored) and shows the workspace through the same code as the key
  (`src/win32/runtime/workspaces.rs`). A busy runtime reposts the message, as hotkeys do.

The bar procedure only records and posts, like a WinEvent callback (AGENTS.md › Thread And FFI
Invariants): nothing re-tiles inside it, and no `RefCell` borrow is held across a Win32 call.

## Safety

- No new Win32 surface beyond mouse capture on ktwm's own window: no hooks, no new `windows`
  features (`Win32_UI_Input_KeyboardAndMouse` was already enabled), no new dependencies.
- Focus: Windows lets a process call `SetForegroundWindow` when it received the last input
  event. A click on ktwm's bar is input to ktwm's thread, so focusing the new workspace's window
  should be allowed as it is after a hotkey. If Windows refuses, ktwm prints `Windows did not
  allow changing focus`, as it does for the keys.

## Live test

Following the `live-window-test` skill, with `--exit-after`:

- Click an occupied workspace's number: it is shown, and the window last focused there gets
  focus (type into it).
- Click on the second monitor's bar while focus is on the first: the second monitor switches.
- Press on a number, slide off the label, release: nothing happens. Press beside the numbers:
  nothing happens.
- Click the shown workspace: nothing changes and focus stays put.
- Click `RDP` with a Remote Desktop window open: the remote workspace is shown.
- `ktwm-cli list --rects` before and after shows every window restored.
- Hover: moving along the numbers lights each one in turn, not the shown one; leaving the bar
  clears it; a press shows the brighter block, which goes plain when the pointer slides off.

Run on 2026-12-11 (two monitors, 180 s, the user's own apps plus three Notepads): clicks switched
workspaces and the window there took keyboard focus (Windows never refused it), sliding off a
label cancelled the click, clicking the shown workspace did nothing, and every window was
restored with no recovery file left. The hover and press states looked right in a second run the
same day. Still owed: clicking the second monitor's bar while focus is on the first.
