---
summary: qf-engine - state, the observe loop, switches, recovery, journal and the loopback API
sources: [crates/qf-engine/CLAUDE.md, crates/qf-engine/src/core.rs, crates/qf-engine/src/transition.rs, crates/qf-engine/src/http.rs, crates/qf-engine/tests/engine.rs]
updated: 2026-11-30
---

# Engine (`crates/qf-engine`)

The background process (`quayflow serve`, started by `quayflow start`; on Windows `quayflow-bg.exe` launches it without a window) that owns state and acts. Rules for working in it:
[qf-engine/CLAUDE.md](../../crates/qf-engine/CLAUDE.md).

## Map

| File | Owns |
|---|---|
| [core.rs](../../crates/qf-engine/src/core.rs) | `Inner` state, `tick()` (observe, refresh idle copies, `decide()` per environment), usage merges, `save_if_dirty` |
| [transition.rs](../../crates/qf-engine/src/transition.rs) | `start_switch`, `run_transition`, adoption |
| [recovery.rs](../../crates/qf-engine/src/recovery.rs) | `record_failure`, `recover` ([Recovery](../concepts/recovery.md)) |
| [reconcile.rs](../../crates/qf-engine/src/reconcile.rs), [journal.rs](../../crates/qf-engine/src/journal.rs) | The journal, and what a restart restores from it (open switches, cooldown) |
| [http.rs](../../crates/qf-engine/src/http.rs), [views.rs](../../crates/qf-engine/src/views.rs) | API v1 (loopback, per-run token, protocol 1 and the previous), state views |
| [accounts.rs](../../crates/qf-engine/src/accounts.rs) | Register, sign-in, groups and members |

## Risks

- Anything kept only in `Inner` is lost at a restart: save it or show with `restart()` that it is found again.
- A second caller arrives between check and act: re-check under the lock.
- Lock order `observe_lock`, `cred_lock`, engine lock; no blocking I/O under the engine lock (a vault load under it is open).
- Open from the [0.5.0 review](../raw/reviews/2026-11-28-pre-0.5.0-low-findings.md#engine): a renewal time can be lost when `save_if_dirty` fails or at shutdown; a suggestion can outlive a change to Manual.

## See also

- [Switching](../concepts/switching.md), [Freshness](../concepts/freshness.md), [Logins and refresh](../concepts/logins-and-refresh.md), [Policy](policy.md)
