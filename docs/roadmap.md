# Roadmap

Where ktwm stands, what comes next, and the decisions that shape it. Keep it current: update it in
the same change as the work it describes. Scope limits live in [AGENTS.md](../AGENTS.md) › Scope;
each feature's reasoning lives in its design note in [design/](design/).

Last updated: 2026-12-11.

## Done

| Feature | Design note |
| --- | --- |
| Tiling: dwindle for 1–3 windows, a two-row grid from 4, dwindle at every count on `Alt+Shift+T`; maximized windows adopted at a scan; room for apps' minimum sizes | (in [controls.md](controls.md) › Layout) |
| Nine workspaces per monitor, hidden by parking windows off-screen, with a recovery file and `ktwm-cli recover` | [workspaces.md](design/workspaces.md) |
| A workspace bar on each monitor; left-click a number to show that workspace | [bar.md](design/bar.md), [clickable-bar.md](design/clickable-bar.md) |
| Monitors across sleep and replugging: a 10 s grace period for a monitor that drops out; windows given back when an unplugged monitor returns | [workspaces.md](design/workspaces.md), [limitations.md](limitations.md) |
| A remote workspace (`Alt+Shift+0`) where Remote Desktop and Hyper-V sessions float | [remote-workspace.md](design/remote-workspace.md) |
| App rules in `%APPDATA%\ktwm\config.toml`: route an app to a workspace, or float it | [rules.md](design/rules.md) |
| Running without a console: `ktwm.exe`, a tray icon (pause/resume, quit), message boxes for errors to act on | [tray.md](design/tray.md) |
| The rules window (`Alt+Shift+S`, tray **App rules…**): workspaces as squares, `+` adds an app, `×` removes its rule, the screen dimmed behind it; edits the config file in place and applies changed rules to open windows on close | [rules-window.md](design/rules-window.md) |
| Releases: a version tag builds a draft GitHub release with `ktwm.exe`, `ktwm-cli.exe` and `SHA256SUMS.txt`; the C runtime is linked in, and each exe carries version info | [release.md](design/release.md) |
| Move and focus across monitors: `Alt+Shift+,` / `.` focus the monitor to the left / right, `Ctrl` added moves the focused window there | [monitors.md](design/monitors.md) |

## Hardening (2026-12-09 to 2026-12-11)

The core was live-tested against events nobody had tried with workspaces and the bar:

| Scenario | Result |
| --- | --- |
| `Win+D` / show desktop | Fixed (parked windows lost their workspace; layout order after minimize/restore; restore growing windows across DPI) |
| Explorer restart | Fixed (focus handed to a parked window switched workspaces) |
| Display-scale change while running | Passed, no change |
| Sleep and resume | Fixed, except one known case: a window *shown* on a secondary monitor can land tiled on the primary after wake (accepted; [limitations.md](limitations.md)) |
| Unplug and replug a monitor | Fixed: windows go back to it when it returns |
| Crash safety (kill ktwm with windows parked, then `ktwm-cli recover` or a restart) | Passed |
| Remote Desktop into the machine running ktwm | Not run: needs a second machine |
| Elevated Task Manager opened next to tiled windows (2026-12-11) | Fixed: admin windows now float as `elevated` before any move (ktwm reads the process token). When a move is still refused (a process ktwm cannot query), the re-tile re-sends the moves still queued, so the other windows no longer keep the size they had while it was briefly in the layout |

## Open checks

Live checks still owed by finished features:

- The rules window ([rules-window.md](design/rules-window.md) › Live test): Browse for an app…,
  a file with an error, two monitors at different scales, quit with it open, and a look at the
  shorter layout (workspaces in rows of five and four, wide Remote and Never tile rows that grow
  with their apps, resizing the window). Adding, moving, removing and applying rules on close
  passed on 2026-12-11.
- The clickable bar ([clickable-bar.md](design/clickable-bar.md) › Live test): clicking the
  second monitor's bar while focus is on the first. Clicks, focus after a click, slide-off,
  clicking the shown workspace, and the hover and press states passed on 2026-12-11.
- Sign in with the Startup shortcut to `ktwm.exe` ([tray.md](design/tray.md)).
- App rules with the apps that motivated them, Teams (`ms-teams.exe`) and the new Outlook
  (`olk.exe`); the live runs used Notepad and Explorer in their place ([rules.md](design/rules.md)).
- Remote sessions parked from a secondary monitor ([remote-workspace.md](design/remote-workspace.md)).
- The Remote Desktop hardening run above.
- The first release ([release.md](design/release.md) › Testing): the workflow on a real tag, and
  `ktwm.exe` from the draft on a clean Windows 11 (Windows Sandbox). Make the repository public
  before publishing; apply to SignPath for signing after that.
- The icon has no 20 or 40 px image, so the tray icon at 125% is scaled down from 24 px; adding
  them is a file swap in `assets/ktwm.ico`.

## Next

Each feature starts with a design note in [design/](design/) that the user accepts before code.

In no fixed order, each needing a discussion first because AGENTS.md lists it out of scope or it
changes an invariant:

- **Monocle**: one window fills the monitor (a third layout).
- **Remembered workspaces**: which window was on which workspace, kept across restarts. Writing
  that to disk changes the rule that the recovery file is the only state ktwm writes.

## Decisions that shape future work

- **Remote sessions capture hotkeys by design.** A focused Remote Desktop or Hyper-V session with
  its keyboard set to the remote machine swallows ktwm's hotkeys; the user clicks elsewhere to get
  them back. No workarounds (such as a low-level keyboard hook) for this. Showing the remote
  workspace focuses a session.
- **`REMOTE_APPS` stays at `mstsc.exe` and `vmconnect.exe`**, extended only after a discussion.
- **Monitors are reached by screen position** (`,` left, `.` right, wrapping), not by number.
  Rules that name a monitor stay deferred until a monitor has a stable name
  ([monitors.md](design/monitors.md#rules-that-name-a-monitor)).
- **Rules**: match executable and class, never titles; a `workspace` rule routes only an app's
  first window unless `windows = "all"`; a window routed to a hidden workspace is parked quietly.
- **Two programs: `ktwm.exe` for users, `ktwm-cli.exe` for troubleshooting.** `ktwm.exe` runs
  without a console and is what users download, run and start with Windows; `ktwm-cli.exe` holds
  the CLI and runs that print. Renamed on 2026-12-11 from `ktwmw.exe` and `ktwm.exe`
  ([tray.md](design/tray.md)). A release ships them as plain downloads: no installer or MSI.
- **No log without a console.** `ktwm.exe` writes nothing; errors to act on go to a message box;
  for diagnostics, run `ktwm-cli.exe` in a terminal.
- **ktwm never creates its own startup entry**: the Startup-folder shortcut is documented, and the
  user makes it.
- **ktwm writes the config file only from the rules window**, in place, keeping comments, and
  only its `[[rules]]` tables.
- **Dependencies**: `windows`, `serde`, `toml`, `toml_edit`. The icon is compiled by `build.rs`
  without `rc.exe` or a new crate. Ask before adding any other.

## How work happens

- A design note first for anything user-visible, then a feature branch. `main` is protected (a
  ruleset on GitHub, and a hook on the maintainer's PC): the user merges, through a pull request
  on GitHub. Pull requests are open to collaborators only; the settings are listed in
  [development.md](development.md#repository-settings).
- `scripts/check.ps1` before calling a change done.
- Live runs follow the `live-window-test` skill: the user agrees first, disposable windows,
  `--exit-after`, and a before/after `ktwm-cli list --rects` comparison. Results go into the design
  note's "Live test" section.
