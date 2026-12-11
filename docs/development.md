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
build.rs           puts the icon and version info into each executable (src/res.rs)
assets/ktwm.ico    the app and tray icon
.cargo/config.toml links the C runtime in (no Visual C++ redistributable needed)
.github/workflows/ release.yml: builds a draft GitHub release from a version tag
src/
  main.rs          `ktwm.exe`: the window manager without a console
  bin/ktwm-cli.rs  `ktwm-cli.exe`: CLI parsing (run, list, config, recover)
  cli.rs, list.rs  run flags; the `ktwm-cli list` report
  alerts.rs        errors to act on, queued for a message box
  res.rs           the .res file (icon, version info), used by build.rs (tests only in the library)
  config.rs        finding, reading and saving the config file
  engine/          platform-free, unit-tested: model and workspaces, layout, classify, app rules
                   and editing them, the rules window's layout, commands, parking position and
                   recovery-file format
  win32/           all Win32 calls and unsafe: enumerate, facts, hooks, hotkeys, apply, park,
                   restore, recovery file, bars, tray icon, message boxes, rules window
```

## Releasing

Releases are built by `.github/workflows/release.yml`, never on a PC: a local build carries your
own paths ([release.md](design/release.md)).

1. On a branch, set `version` in `Cargo.toml` (and `Cargo.lock`, which `cargo build` updates),
   run `scripts/check.ps1`, and merge.
2. Tag the merge on `main` and push the tag:

   ```powershell
   git tag v0.1.0
   git push origin v0.1.0
   ```

3. The workflow checks that the tag matches `Cargo.toml`, runs `scripts/check.ps1`, builds, and
   creates a **draft** release with `ktwm.exe`, `ktwm-cli.exe` and `SHA256SUMS.txt` (a
   pre-release while the version starts with `0.`).
4. Open the draft on GitHub, download `ktwm.exe` and check it runs, write the notes (what changed
   for users, any step they must take), and publish.

If the workflow fails or the draft is wrong, delete the draft and the tag (`git push origin
:refs/tags/v0.1.0`, `git tag -d v0.1.0`), fix it on a branch, and tag again.

## Repository Settings

The repository is public, so its GitHub settings are part of its security. They live on GitHub,
not in the code; this list is what they must be. Check it after any change in **Settings**.

- **General**: Pull requests from *Collaborators only* (outside contributors open issues,
  [CONTRIBUTING.md](../CONTRIBUTING.md)); Projects off; Wiki off; *Automatically delete head
  branches* on.
- **Ruleset `main`** (Rules › Rulesets, target the default branch, enforcement Active, no bypass
  list): restrict deletions, block force pushes, require a pull request (0 approvals: one
  maintainer cannot approve their own), require linear history off (merges stay merge commits).
  This is what makes `main` protected on GitHub; the local hook only stops commits on this PC.
- **Ruleset `release tags`** (target tags `v*`, bypass: Repository admin): restrict creations,
  updates and deletions, so only the maintainer can trigger `release.yml`.
- **Actions › General**: allow only actions by GitHub (`release.yml` uses only `actions/checkout`,
  pinned by commit); workflow permissions *Read repository contents*, and *Allow GitHub Actions to
  create and approve pull requests* off; fork pull request workflows *Require approval for all
  external contributors*.
- **Advanced Security**: private vulnerability reporting on ([SECURITY.md](../SECURITY.md));
  Dependabot alerts and security updates on; secret scanning and push protection on.
- **Account**: two-factor authentication on the maintainer's GitHub account; personal access
  tokens fine-grained, scoped to this repository, with an expiry.

`.github/CODEOWNERS` names the maintainer for every path; it matters once there are
collaborators. If the repository is ever flooded anyway, **Moderation options › Interaction
limits** locks issues and comments to collaborators for up to six months.

## Documentation Checks

Update `README.md` and `docs/` in the same change when hotkeys, CLI flags, eligibility rules,
config keys, or recovery behavior change.
