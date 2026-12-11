---
name: win32-windowing
description: Win32 reference for ktwm's window-management layer (src/win32/) - enumerating and classifying top-level windows, DWM invisible borders and cloaking, SetWinEventHook events, RegisterHotKey, SetWindowPos/SetWindowPlacement, monitors and work areas, per-monitor DPI, UIPI/elevated windows, foreground-focus rules, restore-on-exit, and which `windows` crate features hold each API. Use before writing or reviewing any code in src/win32/ or main.rs, when a window is tiled/floated/ignored wrongly, when windows jitter, re-tile in a loop, land with gaps or overlaps, refuse to move or focus, or when choosing `windows` crate features.
---

# Win32 for a tiling window manager

ktwm's rules (AGENTS.md) come first; this skill is the API knowledge behind them. The `windows` crate
changes signatures between versions (for example `Option<HWND>` parameters, `BOOL` vs `Result`
returns): check the pinned version with `cargo doc --open` or docs.rs before writing a call.

## `windows` crate features

| Feature | APIs |
| --- | --- |
| `Win32_Foundation` | `HWND`, `RECT`, `POINT`, `GetLastError`, `CloseHandle` |
| `Win32_UI_WindowsAndMessaging` | `EnumWindows`, `GetWindowLongPtrW`, `GetWindow`, `GetClassNameW`, `GetWindowTextLengthW`, `IsWindowVisible`, `IsIconic`, `IsZoomed`, `SetWindowPos`, `Get/SetWindowPlacement`, `SetForegroundWindow`, `GetForegroundWindow`, `GetWindowThreadProcessId`, message loop, `CreateWindowExW`, `SetTimer`, `PostThreadMessageW` |
| `Win32_UI_Accessibility` | `SetWinEventHook`, `UnhookWinEvent`, `HWINEVENTHOOK` |
| `Win32_UI_Input_KeyboardAndMouse` | `RegisterHotKey`, `UnregisterHotKey`, `HOT_KEY_MODIFIERS`, `VK_*`, `SendInput` |
| `Win32_Graphics_Dwm` | `DwmGetWindowAttribute`, `DWMWA_EXTENDED_FRAME_BOUNDS`, `DWMWA_CLOAKED` |
| `Win32_Graphics_Gdi` | `MonitorFromWindow`, `EnumDisplayMonitors`, `GetMonitorInfoW`, `MONITORINFO` |
| `Win32_UI_HiDpi` | `SetProcessDpiAwarenessContext`, `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` |
| `Win32_System_Threading` | `OpenProcess`, `QueryFullProcessImageNameW`, `GetCurrentProcessId`, `GetCurrentThreadId`, `OpenProcessToken` |
| `Win32_Security` | `GetTokenInformation`, `TokenElevation`, `TOKEN_ELEVATION` |
| `Win32_System_Console` | `SetConsoleCtrlHandler` |
| `Win32_System_LibraryLoader` | `GetModuleHandleW` |
| `Win32_UI_Shell` | `Shell_NotifyIconW`, `NOTIFYICONDATAW`, `NIM_*`, `NIF_*`, `NIN_SELECT` |

Add a feature only when code needs it.

## Startup order

1. `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`, first, before any
   window exists (or an application manifest). Without it, coordinates on scaled monitors are
   virtualized and tiles come out wrong.
2. Create a **hidden top-level window** (not `HWND_MESSAGE`): message-only windows do not receive
   broadcasts such as `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE` (`SPI_SETWORKAREA`, so the taskbar
   moved), and `WM_QUERYENDSESSION`/`WM_ENDSESSION`. Give it `WS_EX_TOOLWINDOW` and never show it.
3. Register hotkeys; abort if the quit hotkey fails.
4. Install WinEvent hooks.
5. Enumerate existing windows, record their placements, tile.
6. Run `GetMessageW` / `TranslateMessage` / `DispatchMessageW`.

## Classifying a window

Gather facts (in `src/win32/`), decide (in `src/engine/`). Facts and their sources:

| Fact | Call |
| --- | --- |
| visible | `IsWindowVisible(hwnd)` |
| cloaked | `DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut u32)` != 0 (other virtual desktop, suspended UWP, hidden UWP frame) |
| ex-styles | `GetWindowLongPtrW(hwnd, GWL_EXSTYLE)`: `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`, `WS_EX_APPWINDOW` |
| styles | `GetWindowLongPtrW(hwnd, GWL_STYLE)`: `WS_THICKFRAME` (resizable), `WS_CAPTION`, `WS_POPUP`, `WS_CHILD` |
| owner | `GetWindow(hwnd, GW_OWNER)` non-null means dialog/palette, so float |
| class | `GetClassNameW`: shell classes `Progman`, `WorkerW`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`; UWP frame `ApplicationFrameWindow` |
| has title | `GetWindowTextLengthW(hwnd) > 0`. Do not keep or log the text |
| min/max | `IsIconic`, `IsZoomed` |
| process | `GetWindowThreadProcessId` then `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` and `QueryFullProcessImageNameW`, keeping just the file name |
| own process | pid == `GetCurrentProcessId()` |
| full-screen | frame rect equals the monitor rect (not the work area) and no `WS_CAPTION` |

`EnumWindows` only yields top-level windows; for event HWNDs, check `GetAncestor(hwnd, GA_ROOT) ==
hwnd`. `WS_EX_APPWINDOW` forces a window onto the taskbar, so it is a hint towards tiling an owned
window, which is useful for the odd app.

## Invisible borders

`GetWindowRect` includes an invisible resize border (about 7 px left/right/bottom on Windows 10/11,
DPI-dependent). The visible frame is `DWMWA_EXTENDED_FRAME_BOUNDS`. To make the **visible** frame
equal a target rect `t`:

```text
w = GetWindowRect, f = extended frame bounds   (both physical pixels when PMv2-aware)
left   = t.left   - (f.left   - w.left)
top    = t.top    - (f.top    - w.top)
right  = t.right  + (w.right  - f.right)
bottom = t.bottom + (w.bottom - f.bottom)
```

Compute the offsets per window, each time: they differ by app and DPI, and are zero for some
borderless apps.

## Moving windows

```text
SetWindowPos(hwnd, None, x, y, w, h,
             SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS)
```

- `SWP_ASYNCWINDOWPOS` posts the change to the window's own thread, so a hung app cannot block ktwm.
  It also means the move has not happened when the call returns; do not read the rect back right
  away.
- A maximized window ignores or mangles a plain move. To tile a window adopted while maximized
  (a scan, `Context::Scan`): record its `WINDOWPLACEMENT` first, then
  `ShowWindowAsync(hwnd, SW_RESTORE)` followed by `SetWindowPos(..., SWP_ASYNCWINDOWPOS)`. Both are
  posted to the window's own thread and run in that order, so a hung app cannot block ktwm. A
  window maximized during a session (`Context::Event`) is left maximized.
- Moving to a monitor with a different DPI sends the app `WM_DPICHANGED`, and many apps resize
  themselves to the suggested rect. Apply the rect, then apply it again after the app settles (on
  the next debounce tick, or on the location event that is not ours).
- Failure with `ERROR_ACCESS_DENIED` (5) usually means UIPI: an elevated target while ktwm is not.
  Mark the window unmanageable (float) and log it once. To detect it ahead of time, check the
  target process's token with `GetTokenInformation(TokenElevation)`.
- Record the rect you applied. When a location event for that window reports the same rect (within
  1 to 2 px), it is our own write: ignore it.

## Restore

- Save with `GetWindowPlacement` (`WINDOWPLACEMENT` holds the normal rect and the show state,
  including maximized) when a window is first managed. Restore with `SetWindowPlacement`.
- Never restore with `showCmd = SW_SHOWNORMAL`. Windows replaces a process's first
  `SW_SHOWNORMAL` (or `SW_SHOWDEFAULT`) with the show state in its `STARTUPINFO`, and that applies
  to ktwm's calls on *other* apps' windows: a ktwm started hidden (Task Scheduler,
  `Start-Process -WindowStyle Hidden`) hid the first window it restored, one started from a
  "Minimized" shortcut minimizes it. Use `SavedPlacement::restore_show`: `SW_SHOWNOACTIVATE`,
  `SW_SHOWMINNOACTIVE`, or `SW_SHOWMAXIMIZED` (not replaced). It also keeps restore from activating
  every window in turn.
- A window that changed DPI while managed (moved through a monitor of another scale) rescales
  itself on `WM_DPICHANGED` during `SetWindowPlacement`; apply the placement a second time when
  `GetDpiForWindow` changed (`place::set_placement`).
- `WINDOWPLACEMENT.rcNormalPosition` is in **workspace coordinates** (relative to the work area,
  not the screen) when the taskbar is on the top or left. Restoring with `SetWindowPlacement` round-
  trips correctly; do not mix it with `SetWindowPos` coordinates.
- Exit paths that must restore: quit hotkey, `WM_ENDSESSION` (on the hidden window), Ctrl+C or
  console close (`SetConsoleCtrlHandler`; it runs on **another thread**, so post to the main thread
  with `PostThreadMessageW(main_thread_id, WM_APP_QUIT, ...)` and wait; `CTRL_CLOSE_EVENT` allows
  about 5 s), and `std::panic::set_hook` on the main thread.

## Parking (workspaces)

- Windows of hidden workspaces are moved with `SetWindowPos(..., SWP_NOSIZE | async flags)` so their
  top-left is at the virtual screen's right edge and top (`engine::parking_spot`). Fully off-screen
  is allowed on Windows (unlike macOS); keep the size so unparking does not trigger a resize.
- Write the recovery file **before** the move; remove the window from it after it is placed on
  screen again. Windows of the remote workspace float: `park(.., floating: true)` records their
  placement again and remembers their `GetWindowRect` each time they leave the screen, and
  `return_parked` moves them back to that rect instead of a tile. The file holds `WINDOWPLACEMENT` values from before ktwm first touched the window.
- `MonitorFromWindow` on a parked window returns the nearest (rightmost) monitor: never use it to
  reassign a parked window. Its location events are ktwm's own writes; ignore them.
- `SW_HIDE` breaks some apps (komorebi calls it end of life because of Electron apps), and
  `SW_MINIMIZE` animates and fights quick switching. The undocumented cloak interface
  (`IApplicationView`) is off limits without a design discussion.

## WinEvents

```text
SetWinEventHook(min, max, None, Some(callback), 0, 0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
callback: unsafe extern "system" fn(HWINEVENTHOOK, event: u32, hwnd: HWND,
                                    id_object: i32, id_child: i32, thread: u32, time: u32)
```

Out-of-context callbacks are delivered through the installing thread's message loop; that thread
must keep pumping. Filter first: `hwnd` non-null, `id_object == OBJID_WINDOW` (0), `id_child ==
CHILDID_SELF` (0), top-level.

| Event | Value | Use |
| --- | --- | --- |
| `EVENT_SYSTEM_FOREGROUND` | `0x0003` | a parked window activated (`Alt+Tab`, taskbar): show its workspace. Read `GetForegroundWindow` when processing, not the event's HWND, which can predate a switch |
| `EVENT_SYSTEM_MOVESIZESTART` / `END` | `0x000A` / `0x000B` | user drag; re-tile on end |
| `EVENT_SYSTEM_MINIMIZESTART` / `END` | `0x0016` / `0x0017` | leave / rejoin layout |
| `EVENT_OBJECT_DESTROY` | `0x8001` | remove |
| `EVENT_OBJECT_SHOW` / `HIDE` | `0x8002` / `0x8003` | add / remove (apps often show before they are ready; classify on show, re-check on the debounce) |
| `EVENT_OBJECT_LOCATIONCHANGE` | `0x800B` | maximize/restore detection. Very noisy (also caret and cursor objects), so filter hard |
| `EVENT_OBJECT_CLOAKED` / `UNCLOAKED` | `0x8017` / `0x8018` | UWP show/hide, virtual-desktop switches |

Two hooks are enough: `0x0003..=0x0017` and `0x8001..=0x8018`. Keep callbacks tiny: push to a
`thread_local!` queue (short borrow) and arm a `SetTimer` debounce of about 30 to 50 ms; process
the queue in `WM_TIMER`. Some Win32 calls pump sent messages and can re-enter the callback, so never
hold a `RefCell` borrow across a Win32 call.

## Hotkeys

- `RegisterHotKey(None, id, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, vk)`. With no HWND, `WM_HOTKEY`
  arrives in the thread queue with `msg.hwnd` null, so handle it in the loop before dispatch.
- Failure is `ERROR_HOTKEY_ALREADY_REGISTERED` (1409): report which combination failed.
- Windows reserves most `Win+` combinations (`Win+L` cannot be taken at all); overriding them needs
  `WH_KEYBOARD_LL`, which ktwm avoids.
- Letter keys use their uppercase ASCII value as the VK (`'J' as u32`), and so do main-row digits
  (`'1'` is `0x31`); Enter is `VK_RETURN`, Space is `VK_SPACE`.
- `Ctrl+Alt` is `AltGr` on many European layouts; ktwm only uses it together with `Shift` and a
  digit (`Ctrl+Alt+Shift+1`…`9`).

## Focus

After parking the focused window (switching away, or moving it to another workspace), focus
something visible, falling back to `GetShellWindow()` (the desktop): otherwise typing goes to an
invisible window.

`SetForegroundWindow` is subject to the foreground lock. Handling `WM_HOTKEY` counts as recent
input, so focusing from a hotkey handler usually works. If it is refused, the window's taskbar
button flashes instead. Known workaround: `SendInput` a harmless key (such as an Alt key-up) just
before the call. Avoid `AttachThreadInput`: it ties ktwm to another app's input queue and can hang
with it.

## Monitors

- `EnumDisplayMonitors` + `GetMonitorInfoW`: `rcWork` is the area to tile (excludes the taskbar),
  `rcMonitor` the full screen.
- `MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)` decides which monitor a window belongs to.
- Re-read monitors on `WM_DISPLAYCHANGE` and on `WM_SETTINGCHANGE` with `wParam ==
  SPI_SETWORKAREA`.

## Tray icon and modal loops

- `Shell_NotifyIconW(NIM_ADD)` on the hidden window with a `uID`, not a GUID (Windows ties a GUID
  to the executable's path). Then `NIM_SETVERSION` with `NOTIFYICON_VERSION_4`: the callback
  message carries the event in `LOWORD(lParam)` (`WM_CONTEXTMENU`, `NIN_SELECT` for a left click,
  `NIN_KEYSELECT` = `NIN_SELECT | 1`, not in the crate) and the anchor point in `wParam`. With
  version 4 the tooltip shows only if every call passes `NIF_SHOWTIP`.
- Explorer broadcasts `RegisterWindowMessageW("TaskbarCreated")` when the taskbar is created:
  after an Explorer restart, at sign-in if ktwm started first, and on taskbar scale changes (the
  icon may still exist, so fall back to `NIM_MODIFY`). Allow it, and the callback message, with
  `ChangeWindowMessageFilterEx` so an elevated ktwm still gets them.
- The menu: `SetForegroundWindow(own window)` first, or it does not close on a click elsewhere;
  `TrackPopupMenuEx(TPM_RETURNCMD | TPM_NONOTIFY)`; then post `WM_NULL` to the window.
- `TrackPopupMenuEx` and `MessageBoxW` run modal loops that dispatch ktwm's messages (hotkeys,
  timers, WinEvents). Open them only from the window procedure with no `RefCell` borrowed; ktwm
  posts the menu's choice as a `WM_HOTKEY` so it takes the hotkey's path.
- Icon size: `GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(window))` (16 px at 100%, 20 at
  125%), loaded with `LoadImageW(module, MAKEINTRESOURCE(1), IMAGE_ICON, ..)`, which picks the
  closest image from the icon group. `DestroyIcon` it when replaced or removed.
- A `windows_subsystem = "windows"` binary has no stdio: Rust's `eprintln!` then writes nowhere
  without failing, so anything the user must see needs a message box.

## Debugging checklist

- Wrong classification: `ktwm-cli list` shows facts and reason; write the failing case as an engine test
  first.
- Re-tile loop / jitter: a location event from our own write is not being ignored, or an app
  enforces a minimum size; compare the applied and reported rects.
- Gaps or overlaps of about 7 px: the frame-bounds offset is missing or computed before the window
  was shown.
- Coordinates off by the scale factor: DPI awareness was not set first, or a rect came from an API
  that is not per-monitor aware.
- Window will not move: elevated (UIPI), maximized, or the app is hung; check the
  `SetWindowPos` error.
