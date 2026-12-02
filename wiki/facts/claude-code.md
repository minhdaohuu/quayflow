---
summary: Undocumented Claude Code behavior Quayflow depends on - where the code relies on each fact, how it is confirmed, by version
sources: [docs/known-limits.md, docs/tech-spec.md, crates/qf-adapter/src/canary.rs, crates/qf-adapter/src/lock.rs]
updated: 2026-12-01
---

# Claude Code facts

The list of undocumented behavior Quayflow depends on, and what happens when it changes, is kept
for users in [known limits](../../docs/known-limits.md#depends-on-undocumented-behavior); the
details are in the [tech spec](../../docs/tech-spec.md). This page adds where the code relies on
each fact and how it is confirmed, so a change in Claude Code can be traced to the code it breaks.

| Fact (see known limits) | Code that relies on it | How it is confirmed |
|---|---|---|
| The login is read again at the next model request | the switch itself ([Switching](../concepts/switching.md)) | Adoption of the first real switch on each Claude version; a version whose switch is not adopted loses in-place switching |
| Claude's credential locks and their order | [lock.rs](../../crates/qf-adapter/src/lock.rs), [login.rs](../../crates/qf-adapter/src/login.rs) | [canary.rs](../../crates/qf-adapter/src/canary.rs) scans each new Claude version for the lock and login name markers |
| macOS: the Keychain item, its 30-second cache, the `.credentials.json` check | [keychain.rs](../../crates/qf-adapter/src/keychain.rs), `Store` in login.rs | `real-switching.ps1` and `real-macos-keychain.py` on a Mac ([acceptance](../../docs/acceptance.md)) |
| The usage and profile endpoints and their shapes | [qf-provider](../../crates/qf-provider/src/lib.rs) | Every poll; a refusal or a new shape leaves readings stale ([Freshness](../concepts/freshness.md)) |
| The token service and Claude Code's public client | `refresh_idle` ([Logins and refresh](../concepts/logins-and-refresh.md)) | Each idle refresh; a refused refresh token sets the account aside |
| The session registry (`<env>/sessions/<pid>.json`) | `sessions.rs` in qf-adapter | `/quay` session list; fake-environment suites |
| After a switch, Claude Code re-initializes account-scoped state; the Mod may not reach the engine for up to about 30 s | `reconnect` and `shareLocally` in [step.ts](../../mod/quayflow/hooks/step.ts) ([Recovery](../concepts/recovery.md)) | Seen in the owner's logs on Windows, 2.1.332, 2026-12-01 ([decision](../raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md)); not observed on Linux or macOS yet |

## Versions observed

| Claude Code | Platform | Record |
|---|---|---|
| 2.1.316 | Windows | [acceptance](../../docs/acceptance.md), tech spec §3 |
| 2.1.319 | Linux, macOS | [acceptance](../../docs/acceptance.md), tech spec §1b |
| 2.1.332 (and 2.1.330 in the same environment) | Windows | [acceptance](../../docs/acceptance.md#windows-2026-11-30-before-v050): `real-switching.ps1` 13/13, `real-lanes.ps1` 8/8, `real-headless.ps1` X4 7/7 (local build `94c4dc7`), and X1 7/7 with a real usage limit (local build `21c9889`). New: a session running a command has the registry status `shell` (not `busy`); after a switch Claude Code re-initializes and the Mod could not reach the engine for about 36 s (2026-12-01) |

Ingest each newly observed version here (row above, and any fact that changed).

## See also

- [Adapter](../components/adapter.md), [Switching](../concepts/switching.md)
