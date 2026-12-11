# Development

Read [AGENTS.md](../AGENTS.md) before changing code; it defines the architecture and safety
invariants.

## Prerequisites

- Rust, the version pinned in `rust-toolchain.toml` (rustup installs it automatically), with the
  MSVC toolchain (`x86_64-pc-windows-msvc`).
- Visual Studio Build Tools (C++ workload) for the MSVC linker.

## Verify

```powershell
.\scripts\check.ps1          # fmt, file size, clippy (-D warnings), tests
```

Focused runs:

```powershell
cargo test --lib engine::layout
cargo test --lib engine::classify
```

## Safe Probes (Read-Only)

These never move a window:

```powershell
cargo run -- list            # every top-level window and how ktwm would classify it
cargo run -- list --rects    # plus visible frame rects
cargo run -- --dry-run       # full event loop, prints rects instead of applying them
```

`cargo run` runs `ktwm-cli.exe`, the package's `default-run`. `ktwm.exe` (`cargo run --bin ktwm`)
has no console, so it prints nothing: develop and test with `ktwm-cli.exe`, and use `ktwm.exe --exit-after <secs>` only to check the windowless parts (message
boxes, which it shows instead of printing errors).

## Live Runs

A live run rearranges every eligible window on your desktop, including the terminal you run it
from. Follow the `live-window-test` skill (`.claude/skills/live-window-test/SKILL.md`):

1. Quit komorebi, GlazeWM, and PowerToys FancyZones.
2. Save your work, or use only disposable windows (a few Notepad windows).
3. Run with a timeout so ktwm restores even if hotkeys fail:

   ```powershell
   cargo run -- list --rects > before.txt
   cargo run -- --exit-after 20
   cargo run -- list --rects > after.txt   # should match before.txt
   ```

## Project Layout

```text
build.rs           puts assets/ktwm.ico into both executables as their icon
assets/ktwm.ico    the app and tray icon
src/
  main.rs          `ktwm.exe`: the window manager without a console
  bin/ktwm-cli.rs  `ktwm-cli.exe`: CLI parsing (run, list, config, recover)
  cli.rs, list.rs  run flags; the `ktwm-cli list` report
  alerts.rs        errors to act on, queued for a message box
  icon_res.rs      .ico to .res conversion, used by build.rs (tests only in the library)
  config.rs        finding, reading and saving the config file
  engine/          platform-free, unit-tested: model and workspaces, layout, classify, app rules
                   and editing them, the rules window's layout, commands, parking position and
                   recovery-file format
  win32/           all Win32 calls and unsafe: enumerate, facts, hooks, hotkeys, apply, park,
                   restore, recovery file, bars, tray icon, message boxes, rules window
```

## Documentation Checks

Update `README.md` and `docs/` in the same change when hotkeys, CLI flags, eligibility rules,
config keys, or recovery behavior change.
