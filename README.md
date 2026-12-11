# ktwm

A small tiling window manager for Windows 11, written in Rust.

ktwm arranges the normal app windows on each monitor: up to three in a **dwindle** layout (each new
window takes half of the last tile: two side by side, a third under the second), four or more in a
**grid** of two rows (2+2, 2+3, 3+3, ...); `Alt+Shift+T` switches to dwindle at every count. Each
monitor has nine workspaces, shown on a bar across its top (click a number to switch), and a remote workspace where Remote Desktop and Hyper-V sessions float, never resized. You drive it
with `Alt+Shift` hotkeys. When you pause or quit, every window goes back where it was.

> **Status: pre-MVP.** The docs describe the planned first version.

## Controls

| Keys | Action |
| --- | --- |
| `Alt+Shift+J` / `Alt+Shift+K` | Focus next / previous window |
| `Alt+Shift+Enter` | Swap the focused window with the master (the first tile) |
| `Alt+Shift+H` / `Alt+Shift+L` | Shrink / grow the master area |
| `Alt+Shift+T` | Switch between the default layout and dwindle at every count |
| `Alt+Shift+Space` | Float / tile the focused window |
| `Alt+Shift+R` | Re-read the config file and re-tile now |
| `Alt+Shift+S` | Open / close the [rules window](docs/configuration.md#the-rules-window): choose which app opens on which workspace |
| `Alt+Shift+P` | Pause (restore windows) / resume |
| `Alt+Shift+Q` | Quit (restore windows) |
| `Alt+Shift+1`…`9` | Show workspace 1–9 on the focused monitor |
| `Ctrl+Alt+Shift+1`…`9` | Move the focused window to workspace 1–9 |
| `Alt+Shift+0` / `Ctrl+Alt+Shift+0` | Show the remote workspace / move the focused window there |
| `Alt+Shift+,` / `Alt+Shift+.` | Focus the monitor to the left / right |
| `Ctrl+Alt+Shift+,` / `Ctrl+Alt+Shift+.` | Move the focused window to the monitor to the left / right |

See [docs/controls.md](docs/controls.md) for workspaces and the CLI. After a crash, starting ktwm
again (or `ktwm-cli recover`) brings back windows parked on hidden workspaces.

To open an app on a workspace every time (Teams on 8, Outlook on 9) or keep it from tiling, add a
rule to `%APPDATA%\ktwm\config.toml`; see [docs/configuration.md](docs/configuration.md).

## Build and run

```powershell
cargo build --release
.\target\release\ktwm.exe        # ktwm itself: no console, a tray icon pauses or quits it
.\target\release\ktwm-cli.exe    # the command line: `list`, `recover`, and runs that print what they do
```

`ktwm.exe` is all you need day to day; `ktwm-cli.exe` is for troubleshooting. Before running ktwm,
quit any other window manager (komorebi, GlazeWM, PowerToys FancyZones). To start ktwm with
Windows, put a shortcut to `ktwm.exe` in your Startup folder; see
[Running ktwm](docs/controls.md#running-ktwm).

## Docs

- [Controls](docs/controls.md): hotkeys and CLI
- [Configuration](docs/configuration.md): app rules, in the rules window or the config file
- [Compatibility](docs/compatibility.md): which windows are tiled, floated, or ignored
- [Recovery](docs/recovery.md): getting windows back after a crash
- [Known limitations](docs/limitations.md)
- [Security and privacy](docs/security-and-privacy.md)
- [Development](docs/development.md)
- [Roadmap](docs/roadmap.md): what is done and what comes next

Contributors and agents: read [AGENTS.md](AGENTS.md) first.

## License

[MIT](LICENSE)
