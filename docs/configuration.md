# Configuration

ktwm reads one config file, for **app rules**: which app opens on which workspace, and which apps
never tile. Everything else (hotkeys, the gap, the master ratio, the bar) is fixed
([Known limitations](limitations.md)). ktwm works without the file.

The easiest way to set rules is the [rules window](#the-rules-window) (`Alt+Shift+S`, or
**App rules…** in the tray menu), which writes the file for you. You can also edit the file in
any text editor; both ways can be mixed.

## The file

- **Where:** `%APPDATA%\ktwm\config.toml`. `ktwm-cli config path` prints the full path. The rules
  window creates the folder and the file the first time you add a rule; to write it by hand,
  create them yourself. ktwm writes the file only from the rules window.
- **Another file:** `ktwm --config <path>` runs with another file, and `ktwm-cli list --config <path>`
  shows which of its rules apply.
- **When it is read:** at startup, on `Alt+Shift+R`, and when the rules window closes.
- **Format:** [TOML](https://toml.io). Lines starting with `#` are comments.

```toml
version = 1

# Teams opens on workspace 8, Outlook on 9.
[[rules]]
exe = "ms-teams.exe"
workspace = 8

[[rules]]
exe = "olk.exe"            # the new Outlook
workspace = 9

[[rules]]
exe = "OUTLOOK.EXE"        # classic Outlook
class = "rctrl_renwnd32"   # its main window only
workspace = 9
windows = "all"

# Spotify never tiles.
[[rules]]
exe = "Spotify.exe"
float = true
```

To check a file without moving any window, run `ktwm-cli config check` (or
`ktwm-cli config check <path>`). It prints the rules it understood, or what is wrong and on which line:

```text
C:\Users\you\AppData\Roaming\ktwm\config.toml: 4 app rules
  1  ms-teams.exe: workspace 8, first window
  2  olk.exe: workspace 9, first window
  3  OUTLOOK.EXE class rctrl_renwnd32: workspace 9, every window
  4  Spotify.exe: float
```

## The rules window

`Alt+Shift+S`, or **App rules…** in the tray menu, opens a window over a dimmed screen:

- A square for each workspace, 1 to 5 in the first row and 6 to 9 in the second, and below them,
  under **Other**, a wide row for the **Remote** workspace and one for apps that **Never tile**.
  The wide rows, and the window, grow as you add apps to them. Each lists the apps whose rule sends them
  there, by icon and name (`ms-teams`, without `.exe`).
- **`+`** on a square lists the apps running now (by icon and executable name; an app that has a
  rule shows where it goes, such as `→ 8`). Click one to send it there: **every window of the
  app**, the ones open now and the ones it opens later (the rule gets `windows = "all"`).
  **Browse for an app…** picks an app that is not running.
- **`×`** on an app removes its rule.
- **Close** it with `Esc`, its `×`, `Alt+Shift+S`, or a click on the dimmed screen. While it is
  open, ktwm keeps tiling behind it, but only `Alt+Shift+S`, `Alt+Shift+P` and `Alt+Shift+Q` work.

What it writes:

- **Every change is saved at once.** The window reads the file again before each change, so an
  edit you make in a text editor meanwhile is kept. It changes only `[[rules]]` tables: your
  comments, blank lines and the order of the rest stay as they were. A new rule goes at the end;
  removing a rule also removes the comment lines directly above it (not a comment set apart by a
  blank line).
- **An app has one rule without `class`.** Adding an app that already has one moves that rule
  (its comments stay) instead of adding a second one, which would never apply. Rules with a
  `class` stay above it and keep winning for their windows.
- **A rule with `class`, or for the first window only** (written by hand), shows it on its app
  (`OUTLOOK · rctrl_renwnd32`, `ms-teams (first)`); you can remove it in the window, but set
  those keys in the file. Moving such an app to another square sends all its windows.
- **Store apps** are not listed: they all run as `ApplicationFrameHost.exe`, so a rule would catch
  every one ([Compatibility](compatibility.md#known-app-behaviors)).
- **If the file has an error**, the window shows it and changes nothing until you fix the file and
  open the window again.

When the window closes, ktwm reads the rules again and applies what you changed **to the windows
already open**: an app whose rule you added or changed moves to its workspace on its own
monitor, as if moved with `Ctrl+Alt+Shift+N`: all its windows (only the topmost one for a rule
with `windows = "first"`); minimized and maximized windows stay where they are. Apps you did not touch
stay where they are, even if you moved them by hand. A float rule applies as on `Alt+Shift+R`.
Then the window you were using gets focus back.

## Keys

| Key | Required | Values |
|---|---|---|
| `version` | yes | `1` |
| `[[rules]]` | no | one table per rule, checked in file order |
| `exe` | yes | the executable's file name, as `ktwm-cli list` shows it in the `EXE` column, such as `"ms-teams.exe"`. Upper and lower case are the same. No folders. |
| `class` | no | the window class, as `ktwm-cli list` shows it in the `CLASS` column; case matters. End it with `*` to match every class that starts with the rest (`"WindowsForms10.Window.*"`). Without `class`, the rule matches every window of the app. |
| `workspace` | one of these two | `1` to `9`, or `"RDP"` for the [remote workspace](controls.md#remote-workspace) |
| `float` | one of these two | `true` |
| `windows` | no, and only with `workspace` | `"first"` (the default) or `"all"` |

Windows are matched by executable and class only, never by title, so the file never holds window
titles.

## How rules apply

- **Which rule:** rules are checked from the top; the first one that matches a window is the only
  one that applies to it. Put narrow rules (with a `class`) above broad ones for the same app.
- **What rules never touch:** windows that ktwm ignores (hidden, tool windows, the taskbar...) and
  dialogs owned by another window are handled as usual, whatever the rules say
  ([Compatibility](compatibility.md)). So a rule for Teams moves the Teams window, never a dialog
  it opens.
- **Remote Desktop and Hyper-V:** your rules come before ktwm's built-in handling of `mstsc.exe`
  and `vmconnect.exe`. A rule that matches one of their session windows replaces it.
- **Which rule applies:** `ktwm-cli list` adds a `RULE` column with the rule's number when a rule
  applies to a listed window.

### `workspace`: open an app on a workspace

A workspace rule sends the app's **first window** to that workspace, on the monitor where the
window opens:

- If that workspace is shown there, the window tiles as usual.
- If not, the window is parked on it straight away, and the monitor keeps showing what it showed.
  The [bar](controls.md#workspace-bar) shows the workspace as holding windows. If the new window
  takes focus as it opens, ktwm gives focus back to the window you were using. Activating the
  window later (its taskbar button, `Alt+Tab`) shows its workspace, as for any parked window.
- With `workspace = "RDP"`, the window floats on the remote workspace. Unlike a Remote Desktop
  session, it does not switch the monitor to the remote workspace.

"First" means ktwm lists no other window that the same rule matched: tiled, parked, minimized or
maximized. The app's later windows (a Teams meeting, an Outlook message) open where you are, like
any new window. When all of the app's windows have closed, its next window is routed again. With
`windows = "all"`, every window the rule matches is routed.

Rules place a window only the first time ktwm lists it:

- At startup and on `Alt+Shift+R`, windows ktwm does not list yet follow the rules: the first
  matching window of each app (the first one Windows lists, usually the one used last) goes to
  its workspace, quietly. If that parks the window you were using, ktwm focuses a window of the
  workspace that is shown instead, so typing never goes to a window you cannot see.
- A window you move afterwards, with `Ctrl+Alt+Shift+N` or to another monitor, stays where you put
  it.
- A window that you minimize or maximize and then restore returns to its place, not to its rule's
  workspace.
- A window that opens maximized or full screen follows its rule once you restore it.

### `float`: never tile an app

A float rule keeps the app's windows out of the layout, like `Alt+Shift+Space`, but every time
they open. `ktwm-cli list` shows them as `float (rule)`. Floating windows belong to no workspace, so
they stay on screen whichever workspace is shown. `Alt+Shift+Space` does nothing on them; to tile
the app again, remove the rule and press `Alt+Shift+R`.

When you add a float rule and press `Alt+Shift+R`, the app's tiled windows stay where they are,
floating, and any on a hidden workspace come back on screen where they were. Pause and quit
still put them back where they were before ktwm started.

## Errors

A key ktwm does not know, a missing `version` or `exe`, a rule with both `workspace` and `float`
(or neither), a workspace other than `1`–`9` or `"RDP"`, `float = false`, `windows` without
`workspace`, a folder in `exe`, and invalid TOML are errors. ktwm names the file and the line:

```text
ktwm: C:\Users\you\AppData\Roaming\ktwm\config.toml: line 12: unknown field `workpace`, expected one of `exe`, `class`, `workspace`, `float`, `windows`
```

- **At startup:** ktwm prints the error and runs without app rules, so a typo never stops
  tiling.
- **On `Alt+Shift+R`:** ktwm prints the error and keeps the rules it had.
- **No file:** ktwm runs without app rules. A file given with `--config` must exist: if not, ktwm
  exits without moving any window.

## Finding an app's executable and class

1. Open the app.
2. Run `ktwm-cli list`, and find its window by the `EXE` column.
3. Use that executable in `exe`. If the app has several kinds of windows and you want only one,
   add its `CLASS` as `class`.

Store (UWP) apps all show `ApplicationFrameHost.exe` and the class `ApplicationFrameWindow`
([Compatibility](compatibility.md#known-app-behaviors)), so a rule cannot tell them apart.
