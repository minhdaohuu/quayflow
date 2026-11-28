---
summary: The quayflow CLI, install.sh and install.ps1, quayflow update, startup entries and the PowerShell hook
sources: [installer/CLAUDE.md, crates/quayflow/src/main.rs, crates/quayflow/src/local.rs, crates/quayflow/src/print.rs, installer/install.sh, installer/test-install.sh]
updated: 2026-11-28
---

# CLI and installers

## CLI (`crates/quayflow`)

- [main.rs](../../crates/quayflow/src/main.rs): commands and `HELP`; `ask_yes` reads stdin.
- [print.rs](../../crates/quayflow/src/print.rs), [term.rs](../../crates/quayflow/src/term.rs): `quayflow status` (every window with its reset, weekly score, ★ suggested, sign-in times). Piped output uses ASCII marks.
- [local.rs](../../crates/quayflow/src/local.rs): startup entries (systemd unit, LaunchAgent, Windows), uninstall, `quayflow update` (downloads, then verifies hash and attestation before running the installer).
- Users find accounts by exact id first, then label.

## Installers (`installer/`)

Rules: [installer/CLAUDE.md](../../installer/CLAUDE.md). The essentials: verify hash and attestation
before anything runs or moves into place, with a negative test; `install.sh` runs under dash, bash
and macOS `/bin/sh`; piped into sh, stdin is the script, so questions read `/dev/tty` and children
never read stdin; test for a terminal with `(exec </dev/tty)` in a subshell.

Since 0.5.0, `install.sh --uninstall` without a terminal stops and asks for `--yes` (`quayflow uninstall` itself asks on stdin with `ask_yes`) ([review](../raw/reviews/2026-11-28-pre-0.5.0.md)).
A fake `quayflow` in `test-install.sh` must behave like the real one where the installer depends on it ([lessons](../lessons/test-gaps.md)).

## Open (low, [0.5.0 review](../raw/reviews/2026-11-28-pre-0.5.0-low-findings.md#cli-and-installers))

`$` not escaped in the systemd unit; `quayflow update` does not check the latest tag's form; piped
output rewrites symbols in labels.

## See also

- [CI and release](ci-and-release.md), [User guide: Install](../../docs/user-guide.md#install)
