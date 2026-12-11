# Design: Config File and App Rules

**Status: accepted, implemented and live-tested** (2026-12-10; see
[Live test](#live-test-2026-12-10)). The user-facing behaviour is documented in
`docs/configuration.md`, `docs/controls.md` and `docs/compatibility.md`; this page keeps the
reasoning. Where they differ, those docs and the code win.

## Goal

Let the user say, in a config file, which app opens on which workspace (Teams on 8, Outlook on 9)
and which apps never tile. Today the only way is to move each window by hand with
`Ctrl+Alt+Shift+N` or float it with `Alt+Shift+Space` every time it opens.

Not in scope:

- choosing the monitor in a rule (still deferred: it needs a stable name for a monitor;
  [monitors.md](monitors.md#rules-that-name-a-monitor));
- matching on window titles (see [Privacy](#safety-and-privacy));
- a settings window, or any UI beyond the workspace bar (later accepted as the
  [rules window](rules-window.md), 2026-12-11);
- watching the file for changes (it is read at startup and on `Alt+Shift+R`);
- other settings in the file (hotkeys, gap, master ratio, bar). The file format leaves room for
  them, but each needs its own discussion.

## What other tiling managers do

| | Spaceman (macOS) | komorebi | GlazeWM | Proposed for ktwm |
|---|---|---|---|---|
| Where | `config.toml`, a Settings window, a CLI | `komorebi.json` | `config.yaml` | `config.toml`, a `ktwm-cli config check` command |
| Match on | app (bundle ID), title | exe, class, title, path | process, class, title | exe, class |
| Send to a workspace | `route`, first window only by default | workspace rules | `move --workspace` | `workspace`, first window only by default |
| Float | `float` | float rules | `set-floating` | `float = true` |

## Decisions so far

From the discussion on 2026-12-10:

1. A proper config file, in TOML, parsed with the `toml` and `serde` crates (the user approved the
   two dependencies).
2. A `workspace` rule sends only an app's first window by default; `windows = "all"` sends every
   one.
3. A rule never names a monitor: the window goes to the workspace of the monitor it opens on.
4. A window routed to a hidden workspace is parked there quietly; the monitor keeps showing what
   it showed. The bar shows that workspace as occupied.
5. Rules can also float an app (`float = true`).

## The config file

- **Where:** `%APPDATA%\ktwm\config.toml`. `%APPDATA%` (roaming) holds what the user writes;
  `%LOCALAPPDATA%` keeps the recovery file, which ktwm writes. ktwm never writes the config file.
- **Another file:** `ktwm --config <path>` runs with another file. Live tests use it, so they never
  depend on the user's own rules.
- **No file** is fine: ktwm runs with no rules, as today. A file given with `--config` must
  exist, or ktwm exits before moving any window: a mistyped path in a live test must not quietly
  run without the rules under test.
- **When it is read:** at startup and on `Alt+Shift+R`.

### Format

```toml
version = 1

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

[[rules]]
exe = "Spotify.exe"
float = true
```

| Key | Required | Values |
|---|---|---|
| `version` | yes | `1`. A later format can change meaning without guessing. |
| `rules` | no | an array of `[[rules]]` tables, checked in file order |
| `rules.exe` | yes | the executable's file name, as `ktwm-cli list` prints it, compared ignoring case. A file name only, no folders. |
| `rules.class` | no | the window class, as `ktwm-cli list` prints it, compared exactly. A trailing `*` matches the start of the class (`WindowsForms10.Window.*`). Without it, every window of the executable matches. |
| `rules.workspace` | one of these two | `1` to `9`, or `"RDP"` for the remote workspace |
| `rules.float` | one of these two | `true` |
| `rules.windows` | no, and only with `workspace` | `"first"` (the default) or `"all"` |

### Errors

- These are errors: unknown keys (a typo such as `workpace` must not be silently ignored), a
  missing `version` (so an empty file too) or `exe`, a rule with both or neither of `workspace` and `float`, `windows`
  without `workspace`, `float = false`, a workspace outside `1`–`9` and `"RDP"`, an `exe` with
  `\` or `/` in it, and invalid TOML.
- Each error names the file and the line, from the parser's position:
  ``config.toml: line 12: unknown field `workpace`, expected one of `exe`, `class`, ...``.
- **At startup:** ktwm prints the error and runs with no rules. Refusing to start would leave
  windows untiled because of a typo, and ktwm is used every day.
- **On `Alt+Shift+R`:** ktwm prints the error and keeps the rules it had.
- `ktwm-cli config check [path]` reads and checks the file without moving any window, and prints the
  rules it understood. `ktwm-cli config path` prints where ktwm looks.

## Which windows a rule matches

- A rule matches on the executable name and, if given, the class. It never looks at the title.
- Rules are checked in file order; the first matching rule wins, and the rest are not checked for
  that window.
- Rules only see windows that pass the ignore rules: hidden, cloaked, shell, tool, no-activate,
  ktwm's own, untitled and minimized windows are never touched, whatever the rules say.
- Rules come after the `owned` rule, so an app's dialogs keep floating as `owned`: a Teams
  `workspace` rule moves the Teams window, never a dialog it owns.
- The user's rules come before the built-in Remote Desktop and Hyper-V list
  ([`REMOTE_APPS`](../../src/engine/classify.rs)). A user rule for `mstsc.exe` replaces the
  built-in behaviour for the windows it matches.
- UWP / Store apps all run in `ApplicationFrameHost.exe` with the class `ApplicationFrameWindow`,
  so a rule cannot tell them apart (`docs/compatibility.md` › Known App Behaviors). Teams and the
  new Outlook are not UWP apps: their own executables own their windows.
- `ktwm-cli list` gets a `RULE` column with the number of the rule that matches each window (1 is
  the first `[[rules]]` table), or `-`. It reads the config file to do so, and says so when the file
  has errors.

Measured with `ktwm-cli list --all` on the user's machine (2026-12-10):

| App | Executable | Class | Notes |
|---|---|---|---|
| Teams | `ms-teams.exe` | `TeamsWebView` | One tiled window and one hidden window of the same class; the hidden one is ignored, so it never counts as "the first window" |
| Outlook (new) | `olk.exe` | `Outlook Host` | The main window; a hidden window of the same class stays when it closes |

## Float rules

- A window matched by a `float = true` rule floats as `float (rule)` in `ktwm-cli list`.
- It behaves like a window floated with `Alt+Shift+Space`: ktwm leaves it where the app puts it,
  it belongs to no workspace, and it is never parked (`docs/design/workspaces.md`), so it stays on
  screen whichever workspace is shown.
- Unlike `Alt+Shift+Space`, it is decided again every time ktwm looks at the window, so it
  survives the app closing and opening again. `Alt+Shift+Space` does nothing to it: to tile it,
  remove the rule.
- Order in `classify`: the ignore rules, `owned`, **the user's rules**, `remote`, `maximized`,
  `fullscreen`, `not-resizable`, then tile.
- Adding a float rule and pressing `Alt+Shift+R` floats a window that was tiled; removing it tiles
  the window again. A window that the new rule floats leaves its workspace (`Seen::floated`), and
  one that was parked comes back on screen where it was parked from, keeping its recorded
  placement for pause and quit. The first live run found it left parked off-screen.

## Workspace rules

A `workspace` rule does not change how a window is classified: it still tiles, floats, or is
ignored for the same reasons as today. It only changes **which workspace a window joins the first
time ktwm lists it**.

### When a window is routed

| Event | Result |
|---|---|
| A matching window opens, and ktwm lists no other window matched by the same rule | Joins workspace N of the monitor it opens on. If N is shown there, it tiles as usual. If not, it is parked straight away and the monitor keeps showing what it showed; the bar shows N as occupied. |
| A matching window opens, and ktwm already lists another window matched by the same rule | Joins the shown workspace, as today: a Teams meeting window or an Outlook message opens where you are. With `windows = "all"` it is routed like the first. |
| Startup and `Alt+Shift+R` | Windows ktwm does not list yet are routed the same way, in scan order (the top window in z-order first), quietly. Windows it already lists stay where they are. |
| `workspace = "RDP"` | Joins the remote workspace and floats there. Unlike the built-in remote apps, the monitor does not switch to it (decision 4). |
| A routed window is maximized or full screen when it opens | Routing waits until ktwm lists it: when it is restored, it joins workspace N then, if it is still the first. |
| The user moves a routed window with `Ctrl+Alt+Shift+N` | It stays where the user put it until it closes; `Alt+Shift+R` does not send it back. |
| A routed window is minimized and restored | Comes back to its place on its workspace, as today; it is not routed again. |
| The rule changes and the user presses `Alt+Shift+R` | Only windows ktwm lists for the first time from then on follow the new rule. |

"Lists" means tiled, suspended (minimized or maximized while listed), or parked; ignored windows
never count. When the first window closes, the next window of that app that opens is routed
again.

### Focus

A window that opens usually takes the foreground. Today, focus moving to a window on a hidden
workspace shows that workspace (`Model::follow_focus`), which would undo decision 4: Teams opening
at login would flip the monitor to workspace 8.

So a window that ktwm parks because a rule routed it is not followed by focus. ktwm puts focus
back on the window that had it, if it is still on screen, or else on the shown workspace (as it
does when focus falls to a parked window today). Later, focusing it on purpose (`Alt+Tab`, the
taskbar) shows its workspace as usual.

The live test found two more cases, both handled now:

- Explorer activates a new window before ktwm lists it, so the focus event has come and gone when
  the rule parks the window. ktwm then checks the foreground window itself and gives focus back to
  the window that had it before (`prior_foreground`).
- At startup (or after the config changes), a rule can park the window that has focus. After
  every scan, a focused window that is parked makes ktwm focus the shown workspace.

## Safety and privacy

- **Titles:** rules never match on titles. A title rule would write titles (document names, e-mail
  subjects) into a file, and ktwm keeps titles in memory only (`AGENTS.md` › Privacy). The
  executable and class are enough to pick an app's main window in the cases above.
- **ktwm only reads the config file.** (Until the [rules window](rules-window.md), which edits
  its rules in place.) It holds what the user wrote: executable and class names
  and workspace numbers.
- **Moves:** rules do not add any new kind of move. A routed window is tiled or parked exactly as
  if the user had moved it with `Ctrl+Alt+Shift+N`; parking writes the recovery file first, as
  today. A float rule makes ktwm move a window *less*.
- **Restore:** placements are recorded when ktwm first lists a window, before it is routed, so
  pause, quit and `ktwm-cli recover` give routed windows back where they were.
- **Logs** name the rule by number and the window by HWND and executable, as other log lines do:
  `ktwm: 0x0004057a (ms-teams.exe) joined workspace 8 (rule 1)`.
- No network access. No new `windows` features.

## Dependencies

`AGENTS.md` allows only the `windows` crate without asking; the user approved these two:

```toml
serde = { version = "1", features = ["derive"] }
toml = { version = "1", default-features = false, features = ["parse", "serde"] }
```

`cargo tree` in a scratch crate (2026-12-10) shows 15 crates in all: `serde`, `serde_core`,
`serde_derive` (with `proc-macro2`, `quote`, `syn`, `unicode-ident`) and `toml`, `toml_parser`,
`toml_datetime`, `serde_spanned`, `winnow`, plus `toml_writer` with the default features.
`toml_writer` is not needed, since ktwm never writes the file; the exact feature names are checked
against the pinned version when the dependency is added. Both crates are platform-free, so the
engine may use them.

## Alternatives

- **A line-based text file** (`exe class action`), parsed by hand. No dependencies, but a format of
  our own to document and keep stable, and no room for other settings later. Rejected: the user
  prefers a proper config file.
- **JSON** (`serde_json`). One dependency fewer than TOML, but no comments, which a rules file
  needs.
- **Routing every window of an app by default.** Simpler to explain, but sends Teams meeting
  windows and Outlook messages away from where the user is looking. Kept as `windows = "all"`.
- **Showing the workspace a routed window opens on** (what the remote workspace does). The window
  does not seem to vanish, but apps that start at login would flip the monitors to their
  workspaces one after another. Rejected (decision 4).
- **A `tile` action** (force a window that would float to tile). Rejected: it would let a rule
  override a safety rule. Unsure means float, never force.

## Code changes

**Dependencies:** `serde` and `toml` in `Cargo.toml`, as above.

**Engine** (`src/engine/`, unit-tested):

- `rules.rs` (new): `Rules` (an ordered list of `Rule`), `Rule { exe, class, action }`,
  `Action::Float` or `Action::Workspace { workspace, all }`; `Rules::parse(&str)` returns the rules or
  a `ConfigError` with a line number (from `toml::Spanned`); `Rules::find` gives the first matching
  rule and its `RuleId`, `Rules::route` the `Route` of a workspace rule. The serde structs stay
  private to this module.
- `classify.rs`: `classify` takes the rules; new `FloatReason::Rule` after `owned`; a matching
  user rule skips the built-in remote check. `ClassMatch` stays for `REMOTE_APPS` (static
  strings); user rules have their own `ClassPattern`.
- `model.rs`: `Seen` gains the `Route` of the window's workspace rule. The model remembers which
  rule each window matched (`routes`), so "is this the first window for this rule?" needs no
  facts. `sync` re-tags every known window before routing new ones, since rule numbers change
  when the file changes.
- `model/route.rs` (new): `add_routed`, which lists a new window on its rule's workspace when it is
  the first (or with `all`), and otherwise falls back to `add`.

**Win32 and wiring:**

- `src/config.rs` (new): the path (`%APPDATA%\ktwm\config.toml`) and reading the file. It needs
  no Win32 call, so it sits beside `cli.rs` rather than in `win32/`.
- `win32/app.rs`: reads the rules at startup, before anything moves.
- `win32/runtime.rs` and `win32/runtime/rules.rs`: hold the rules and read them again on
  `Alt+Shift+R` (not on other
  rescans, such as display changes, which would repeat errors); pass them to `classify` and the
  model; log routing; do not follow focus to a window it just routed to a hidden workspace for
  5 s, and give focus back.
- `cli.rs`, `bin/ktwm-cli.rs`: `--config <path>` (for running and for `ktwm-cli list`), `ktwm-cli config check
  [path]` and `ktwm-cli config path`.
- `list.rs`: the `RULE` column, shown when a rule applies to a listed window.

**Docs:** `AGENTS.md` (scope: a config file and per-app rules are in; `REMOTE_APPS` is no longer the
only exception; the two dependencies), `docs/configuration.md` (new: the file, every key, errors,
examples for Teams and Outlook), `docs/compatibility.md` (`float (rule)`, the order of the rules),
`docs/controls.md` (`Alt+Shift+R` reloads the config; the new commands), `docs/limitations.md` ("No
config file" becomes: only rules are configurable), `docs/security-and-privacy.md` (ktwm reads the
config file), `docs/design/workspaces.md`, README.

## Testing

- Engine unit tests:
  - parsing: a valid file; each error in [Errors](#errors), with its line number; no file; an
    empty file;
  - matching: executable ignoring case; class exact and with `*`; first rule wins; a user rule
    before `REMOTE_APPS`; an owned dialog of a matched app stays `owned`; a matched tool window
    stays ignored;
  - classification: `float (rule)` in both contexts; a maximized window with a float rule;
  - routing: every row of [When a window is routed](#when-a-window-is-routed), including
    `"first"` against `"all"`, a hidden against a shown target workspace, `"RDP"`, and a window
    that was already listed;
  - the `RULE` column and the `ktwm-cli config check` output.
- Live, following the `live-window-test` skill, with `--config` pointing at a scratch file and
  `--exit-after`:
  1. Notepad as the stand-in app (`notepad.exe` → workspace 3): open one while workspace 1 is
     shown and check that it parks on 3, workspace 1 stays shown, focus stays where it was, and
     the bar shows 3. Open a second Notepad and check that it tiles on 1.
  2. A float rule for Notepad: check that it floats, stays on screen when switching workspaces, and
     returns to tiling after removing the rule and pressing `Alt+Shift+R`.
  3. Teams and Outlook with the real rules: quit and start Teams while ktwm runs; start ktwm with
     both already open.
  4. Quit, and compare `ktwm-cli list --rects` before and after.

## Live test (2026-12-10)

Four bounded runs (`--exit-after`, `--config` on a scratch file), on the user's desktop with two
monitors, Teams, the new Outlook, an RDP session and a VM window open:

1. `notepad.exe` → workspace 3, then `float = true` and `Alt+Shift+R`. The modern Notepad reopened
   four windows from its last session at once: the first was parked on 3, the other three tiled on
   1 (first window only); a second launch tiled on 1. After the reload all five were
   `float (rule)`, but the parked one **stayed off-screen**: fixed (`Seen::floated`,
   `return_floated`).
2. `explorer.exe` / `CabinetWClass` → workspace 3, `windows = "all"`. The open Explorer window was
   parked at startup, and a new one on opening; but the new one **kept focus** while parked: fixed
   (see [Focus](#focus)). The float reload brought both back on screen as `float (rule)`.
3. The same again: focus went back to a window on workspace 1, and ktwm logged it.
4. Explorer focused before ktwm started: startup parked it, and ktwm **focused workspace 1**.

Every run restored every managed window exactly (`ktwm-cli list --rects` before and after; the only
differences were windows opened during the run and Notepad's own popups) and left no recovery
file.

## Risks to check live

- Whether a window that opens on a hidden workspace flashes on screen before it is parked. Event
  handling waits for the debounce, so it may show for a moment. (Not measured in the live test;
  the windows were seen parked 4 s later.)
- Teams and Outlook themselves: tested with Notepad and Explorer as stand-ins.
- Whether Teams or Outlook show their main window as a new window, or reuse a hidden one (the
  hidden `TeamsWebView` above). A reused window that becomes visible is "opened" for ktwm, which is
  what we want, but is worth confirming.
- Whether the new Outlook's message windows share its main window's class, `Outlook Host` (then
  `windows = "first"` is what separates them).
- Whether giving focus back after routing works when the app opened from a startup task, which
  Windows may not let take the foreground anyway.
