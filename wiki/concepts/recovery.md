---
summary: Recovering a request that hit a usage limit - one switch, at most one retry, never replayed
sources: [crates/qf-engine/src/recovery.rs, crates/qf-policy/src/lib.rs, mod/quayflow/hooks/step.ts, docs/user-guide.md]
updated: 2026-12-01
---

# Recovery from a usage limit

When a request fails on a usage limit, the Mod's request hook (`onStep` in
[step.ts](../../mod/quayflow/hooks/step.ts)) asks the engine to recover
([recovery.rs](../../crates/qf-engine/src/recovery.rs)): switch the environment, then retry the request once.

## Rules (root `CLAUDE.md` invariants)

- **Only on a confirmed usage limit** (`confirm_limit`). A cancellation is the person's and is never recovered.
- **One switch and at most one retry** per failed request. Concurrent failures share one switch. Nothing is replayed: only a request that returned nothing (no text, no tool call, no stop reason) counts as failed and is retried.
- **Mode.** Recovery switches only in Automatic, interactive or headless; Suggest records a suggestion (`/quay accept`), Manual does nothing.
- **Target** (`recovery_target`): picked as weekly balancing picks, among accounts with room to gain in every window (`headroom`; a week about to close may be up to 97%); otherwise the lowest lead level below the limit (`rank_candidates`). When every approved account is at its limit: switch, without a retry, to the one available soonest if it opens before the live account; otherwise nothing switches and Claude's own wait applies.
- **Headless runs** (`claude -p`, SDK): the Mod prints, asks and toasts nothing; when the engine declines, `onStep` returns Claude's result untouched. `quayflow last` tells a job what happened.

## How it goes wrong

Two callers at once (two sessions failing together) and a retry that is not Claude's own result.
Engine tests use two callers (`simultaneous_failures_share_one_switch_and_both_retry`); Mod tests
check exactly one retry ([Mod component](../components/mod.md)).

- **Right after a switch** Claude Code re-initializes for the new account and the Mod may not reach the engine for up to about 30 s. After a recovery in this session, a failed request's hook keeps trying to reach the engine until 5 s before that recovery's share window ends (the engine sends `shareWindowS`; 25 s after the switch by default). If it still cannot, it retries once on the account already switched to, with no switch (`shareLocally` in `step.ts`), only when: the engine took neither the failure nor the recovery request; the request started before the recovery was asked; the window has not ended; the session's own readings show a window at 100%; and the failure is not `auth` or `model_not_found`. A local retry that fails too is posted later as well, and `quayflow last` does not take a late `retried_locally` or `aborted` report for a failed retry, nor a late `link_off` whose `failedAt` is before the decision. Only failures that may be a usage limit (a window at 100%, or no readings; not `auth` or `model_not_found`) are kept for later. Failures the hook could not report are posted later with `skipped`; every failed step is logged as `step.failed` ([decision 2026-12-01](../raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md)).

## See also

- [Switching](switching.md), [Freshness](freshness.md), [Groups and modes](groups-and-modes.md)
