# Design: Public Release

**Status: accepted and built 2026-12-11; the first release is still to run.** The user-facing
part is in `README.md` (Install) and `docs/development.md` (Releasing); this page keeps the
reasoning.

## Goal

Someone without Rust downloads ktwm, runs it, and it tiles: one file, nothing to install. Updating
is the same download again; removing it is deleting a file.

Not in scope: an MSI or other installer, auto-update (AGENTS.md › Scope), winget and Scoop
(later, below), crates.io (`publish = false` stays), ARM64 builds (the toolchain pins only
`x86_64-pc-windows-msvc`).

## Decisions so far

1. **No installer** (2026-12-11). An installer would add a startup entry, registry keys and an
   uninstaller, which ktwm deliberately avoids ([tray.md](tray.md): ktwm never creates its own
   startup entry).
2. **`ktwm.exe` is the download** (2026-12-11): the no-console window manager, renamed from
   `ktwmw.exe` for this ([tray.md](tray.md)). `ktwm-cli.exe` is a second, optional download for
   troubleshooting (`ktwm-cli list`, `--dry-run`, output in a console).
3. **The repository goes public** (2026-12-11), under the MIT license it already carries, so
   releases are visible to anyone. A private source repository with a second, public one for
   releases was considered and rejected: it rules out free signing for open source (option B
   below), hides how the files were built, and needs a token to write across repositories.
4. **0.1.0 ships unsigned** (2026-12-11), and the README explains the SmartScreen warning;
   applying to SignPath comes once the repository is public (below).
5. **Version info in the exe from 0.1.0** (2026-12-11), below.

## What a release is

A GitHub release on the ktwm repository, tagged `vX.Y.Z`, with three files and no zip:

| File | For |
| --- | --- |
| `ktwm.exe` | everyone: download it and run it |
| `ktwm-cli.exe` | troubleshooting and bug reports |
| `SHA256SUMS.txt` | checking a download (`Get-FileHash`) |

- **Versions**: the tag matches `version` in `Cargo.toml`; the build fails if they differ.
  `ktwm-cli --version` prints it.
- **0.1.0 is a pre-release** while AGENTS.md says pre-MVP; the first release without that label
  comes after the roadmap's open checks pass.
- **Release notes** are written by hand on the draft (below): what changed for users, and any
  step to take (such as a renamed file).

## The exe must run on a clean Windows 11

Today's release build imports `VCRUNTIME140.dll`, the Visual C++ runtime. Windows does not ship
it; it is there only when another app installed the redistributable, so on a clean PC
`ktwm.exe` would not start, with a system error about a missing DLL, not a ktwm message.

**Fix:** link the C runtime statically for the MSVC target, in `.cargo/config.toml`:

```toml
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

The exes then import only DLLs that ship with Windows (`user32`, `gdi32`, `dwmapi`, `shell32`,
the `api-ms-win-*` sets, ...), and grow by around 100 KB each. It applies to debug builds and
tests too, so they keep matching what users run. To check: list the exe's imports and find no
`VCRUNTIME140.dll`.

## Built by GitHub Actions, not on a PC

A local release build carries the builder's paths, including the user's folder, in panic
location strings (`C:\Users\<name>\.cargo\registry\...`). A build on a GitHub runner carries
only the runner's paths, and anyone can see from the workflow run how each file was made.

`.github/workflows/release.yml`, run when a `v*` tag is pushed:

1. `windows-latest`; `rustup` installs the toolchain `rust-toolchain.toml` pins.
2. Fail unless the tag equals `v` + `Cargo.toml`'s version.
3. `scripts/check.ps1` (fmt, file size, clippy, tests).
4. `cargo build --release --locked`.
5. Check both exes import no `VCRUNTIME140.dll` (above).
6. Write `SHA256SUMS.txt`.
7. `gh release create <tag> --draft --prerelease` with the three files (`gh` is on the runner and
   uses the job's `GITHUB_TOKEN`, with `contents: write` only).

The release stays a **draft**: the user reads it, writes the notes and publishes it. Only
`actions/checkout` is used, pinned to a commit hash; no other third-party actions.

A second workflow could run `scripts/check.ps1` on every pull request; useful, but separate from
releasing.

## SmartScreen and signing

A downloaded exe without a signature gets "Windows protected your PC" from SmartScreen the first
time it runs (**More info** › **Run anyway**). Unsigned exes that move other apps' windows can
also be flagged by antivirus heuristics.

| Option | Cost | What it takes |
| --- | --- | --- |
| A. Unsigned; the README explains the warning | none | nothing |
| B. SignPath Foundation | free for open source | a public repo, an approved application, their GitHub action in the workflow (a third-party action) |
| C. Azure Artifact Signing (formerly Trusted Signing) | about USD 10 a month | identity validation; check that individual developers in the user's country are eligible |

**A for 0.1.0, then apply to SignPath (B) once the repository is public.** B is free
and fits an MIT project; C is the fallback if the application is refused. Signing changes only
the workflow, not ktwm, and is worth having before a listing in winget, where signed files go
through more smoothly.

## Install, update, remove (for the README)

- **Install**: download `ktwm.exe`, put it in a folder of its own, such as
  `%LOCALAPPDATA%\Programs\ktwm\`, and run it. To start it with Windows, make the Startup
  shortcut ([controls.md](../controls.md#start-with-windows)) after the file is in its final
  place: moving it later breaks the shortcut.
- **Update**: quit ktwm (`Alt+Shift+Q` or the tray's Quit), replace the file, run it again.
- **Remove**: quit ktwm, delete the shortcut and the exe, then `%APPDATA%\ktwm` (the config file,
  if you made one) and `%LOCALAPPDATA%\ktwm` (the recovery file, only there while windows are
  parked). Nothing else is left: no registry keys, no service.

## Version info

Without a version resource, Task Manager names the process by its file name and the file's
Properties › Details tab is empty. `build.rs` now writes one `.res` file per executable
(`src/res.rs`, renamed from `icon_res.rs`), holding the icon as before and an `RT_VERSION`
resource, and links each into its own executable (`cargo:rustc-link-arg-bin`). No `rc.exe`, no
new dependency.

| Field | `ktwm.exe` | `ktwm-cli.exe` |
| --- | --- | --- |
| File description (Task Manager's name) | `ktwm` | `ktwm command line` |
| Product name | `ktwm` | `ktwm` |
| File and product version | `Cargo.toml`'s version, as text and as numbers | same |
| Original file name | `ktwm.exe` | `ktwm-cli.exe` |
| Copyright | the `Copyright` line of `LICENSE` | same |

A pre-release suffix (`0.2.0-beta.1`) stays in the text and is dropped from the numbers. The
release workflow checks that each exe carries the tag's version.

## Later

- **Scoop**: a manifest in a bucket of our own, pointing at the release files and their hashes.
- **winget**: a manifest pull request to `microsoft/winget-pkgs` for each version; after signing.

## Changes

- `.cargo/config.toml` (static CRT), `.github/workflows/release.yml`, `build.rs` and `src/res.rs`
  (version info).
- `README.md`: an Install section (above).
- `docs/development.md`: Releasing (bump the version, tag, read and publish the draft).
- `docs/compatibility.md`: no Visual C++ runtime needed; x64 only.
- `docs/roadmap.md`: the release under Done; its live check (below) under Open checks until it
  passes.

## Before the repository goes public

Checked 2026-12-11: every commit's author and committer address is the GitHub no-reply address,
and no tracked file or past change holds a personal path or e-mail address (the docs use
`C:\Users\you`). `LICENSE` names the copyright holder, as MIT requires.

## Testing

- Unit tests (`src/res.rs`): the version resource read back node by node (lengths, alignment,
  fixed info, every string, the translation); suffixes; refused versions.
- Local, 2026-12-11: a release build's Properties show the fields above for both exes, Windows
  reads the numeric version as 0.1.0, both still carry the icon, neither imports
  `VCRUNTIME140.dll` (each about 98 KB larger), and the workflow's version and packaging steps
  run as written.
- The first real tag is the workflow's test: a draft is visible only to the maintainer, so if
  it is wrong, delete the draft and the tag, fix, and tag again. Check that the draft has three
  files and that `SHA256SUMS.txt` matches what was downloaded.
- A clean Windows 11 (a new Windows Sandbox has no Visual C++ runtime): download `ktwm.exe` from
  the draft, see the SmartScreen warning, run it, see it tile and quit with `Alt+Shift+Q`.
