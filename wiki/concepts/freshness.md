---
summary: Stale is never zero - how a usage reading's age is judged and why unknown never counts as room
sources: [crates/qf-model/src/lib.rs, crates/qf-policy/src/lib.rs, crates/qf-engine/src/core.rs, crates/qf-engine/src/views.rs, crates/qf-model/src/config.rs]
updated: 2026-11-28
---

# Freshness: stale is never zero

A usage reading (`Observation`: an account, a time `ts`, its windows `5h`, `7d`, `7d:<model>`) is
only used while it is fresh. A reading past its limit is **unknown**: never shown as a figure, never
counted as room, never a target. This is an invariant of the whole project (root `CLAUDE.md`).

## Rules

- **Limits.** `Tuning::live_fresh_s` (300 s) for the live account, `idle_fresh_s` for idle ones; `Ctx::fresh_limit_s` picks.
- **Policy** reads usage only through `Ctx::fresh_binding` in [qf-policy](../../crates/qf-policy/src/lib.rs): too old, dated ahead or missing is an error, never a 0%.
- **Dated ahead.** A reading dated in the future (the clock went back) is unknown (`Observation::dated_ahead`).
- **Session reports carry only some windows.** `merge_session_observation` in [core.rs](../../crates/qf-engine/src/core.rs) carries the windows a report lacks from the previous reading only while the reading they were read in (`carried_since`, else `ts`) is within the live limit. Since 0.5.0 that age counts from when a window was read, not from the last report: before, a chain of reports kept a window alive forever ([review](../raw/reviews/2026-11-28-pre-0.5.0.md)).
- **Views** ([views.rs](../../crates/qf-engine/src/views.rs)) compute `fresh` the same way; the weekly score is shown only for a fresh reading. The CLI prints "usage unknown (last read … ago)".
- **When the endpoint fails**, readings go stale, proactive switching stops, and manual switching and confirmed-limit recovery keep working ([known limits](../../docs/known-limits.md#depends-on-undocumented-behavior)).

## How it goes wrong

The bugs of this kind recorded so far re-dated old data: a merge that took the new time (0.5.0
[review](../raw/reviews/2026-11-28-pre-0.5.0.md)), a reading from a clock that went back
(`CHANGELOG.md`, 0.5.0 Fixed). `qf-policy/CLAUDE.md` adds the rule that a fallback never reuses a
reading the main path would refuse.
Test with chains and repeats, not a single step ([lessons](../lessons/test-gaps.md)).

## See also

- [Switching](switching.md), [Recovery](recovery.md), [Weekly balancing](weekly-balancing.md)
- [Policy component](../components/policy.md), [Engine component](../components/engine.md)
