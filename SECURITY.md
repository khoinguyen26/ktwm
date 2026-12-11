# Security Policy

## Reporting a vulnerability

Report it privately: on GitHub, open the repository's **Security** tab and choose **Report a
vulnerability**. Please don't open a public issue or pull request for it.

Include the ktwm version (`ktwm-cli --version`), your Windows build, and the steps to reproduce.
Leave window titles out of anything you send: identify windows by executable and class name, as
`ktwm-cli list` does.

This is a one-person project: expect an answer within two weeks. A confirmed issue is fixed in a
new release, and the report is credited in its notes unless you'd rather not be.

## What counts

ktwm moves other apps' windows, reads and writes `%APPDATA%\ktwm\config.toml`, and writes
`%LOCALAPPDATA%\ktwm\parked.tsv` ([docs/security-and-privacy.md](docs/security-and-privacy.md)).
In scope, for example:

- a crafted config or recovery file that makes ktwm crash, hang, or write outside those files;
- ktwm revealing window titles anywhere (logs, `ktwm-cli list`, `--dry-run`, files);
- a release file that does not match `SHA256SUMS.txt` or was not built by the release workflow.

Out of scope: what an elevated ktwm can do when you choose to run it as administrator, and
SmartScreen warnings on the unsigned 0.x releases.

## Verifying a download

Releases are built only by `.github/workflows/release.yml` from a version tag. Check a download
against the `SHA256SUMS.txt` in the same release:

```powershell
Get-FileHash .\ktwm.exe -Algorithm SHA256
```
