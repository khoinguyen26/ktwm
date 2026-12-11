# Contributing

ktwm is a small, one-person project with a deliberately narrow scope ([AGENTS.md](AGENTS.md) ›
Scope). Thank you for wanting to help; here is how it works.

- **Bugs**: open an issue with the bug form. Name windows by executable and class name (`ktwm-cli
  list` shows them), never by title.
- **Ideas**: open an issue with the idea form. Anything outside the scope in AGENTS.md needs a
  discussion before any code.
- **Security problems**: report them privately ([SECURITY.md](SECURITY.md)), not in an issue.
- **Pull requests** are open to collaborators only. If an issue ends with a change worth making,
  the maintainer makes it, or invites you to.

Changes follow [AGENTS.md](AGENTS.md) and [docs/development.md](docs/development.md):
`scripts/check.ps1` passes, docs change with behavior, and nothing that moves windows is tested
outside the `live-window-test` procedure.
