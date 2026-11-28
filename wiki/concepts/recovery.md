---
summary: Recovering a request that hit a usage limit - one switch, at most one retry, never replayed
sources: [crates/qf-engine/src/recovery.rs, crates/qf-policy/src/lib.rs, mod/quayflow/hooks/step.ts, docs/user-guide.md]
updated: 2026-11-28
---

# Recovery from a usage limit

When a request fails on a usage limit, the Mod's request hook (`onStep` in
[step.ts](../../mod/quayflow/hooks/step.ts)) asks the engine to recover
([recovery.rs](../../crates/qf-engine/src/recovery.rs)): switch the environment, then retry the request once.

## Rules (root `CLAUDE.md` invariants)

- **Only on a confirmed usage limit** (`confirm_limit`). A cancellation is the person's and is never recovered.
- **One switch and at most one retry** per failed request. Concurrent failures share one switch. Nothing is replayed: only a request that returned nothing (no text, no tool call, no stop reason) counts as failed and is retried.
- **Mode.** Recovery switches only in Automatic, interactive or headless; Suggest records a suggestion (`/quay accept`), Manual does nothing.
- **Target** (`recovery_target`): picked as weekly balancing picks, among accounts with room to gain; otherwise the most room below the limit. When every approved account is at its limit: switch, without a retry, to the one available soonest if it opens before the live account; otherwise nothing switches and Claude's own wait applies.
- **Headless runs** (`claude -p`, SDK): the Mod prints, asks and toasts nothing; when the engine declines, `onStep` returns Claude's result untouched. `quayflow last` tells a job what happened.

## How it goes wrong

Two callers at once (two sessions failing together) and a retry that is not Claude's own result.
Engine tests use two callers (`simultaneous_failures_share_one_switch_and_both_retry`); Mod tests
check exactly one retry ([Mod component](../components/mod.md)).

## See also

- [Switching](switching.md), [Freshness](freshness.md), [Groups and modes](groups-and-modes.md)
