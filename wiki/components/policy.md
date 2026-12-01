---
summary: qf-policy - pure decisions (eligibility, proactive switch, recovery target) checked by generated invariants
sources: [crates/qf-policy/CLAUDE.md, crates/qf-policy/src/lib.rs, crates/qf-policy/src/invariants.rs, crates/qf-policy/src/tests.rs]
updated: 2026-12-01
---

# Policy (`crates/qf-policy`)

Pure functions, no I/O: given a `Ctx` (accounts, groups, readings, live account, tuning, pin, last
switch), decide. Rules: [qf-policy/CLAUDE.md](../../crates/qf-policy/CLAUDE.md). The rules in prose:
[tech spec](../../docs/tech-spec.md).

## Main functions ([lib.rs](../../crates/qf-policy/src/lib.rs))

- `proactive`: pin, return home, `balance` below the trigger, threshold switch ([Switching](../concepts/switching.md), [Weekly balancing](../concepts/weekly-balancing.md)).
- `candidates`, `permitted`, `explain_all`: who is eligible and why not (`Exclusion`).
- `weekly_score`, `rank_by_score`, `clearly_higher`.
- `confirm_limit`, `recovery_target`, `available_at`: [Recovery](../concepts/recovery.md).
- `effective_mode`, `effective_threshold`, `effective_margin`, `effective_home`: the strictest rule among governing groups.

## How it is tested

[invariants.rs](../../crates/qf-policy/src/invariants.rs) generates 30,000 situations (with model sets: unknown, one model, two) and checks
the project rules in `check()`. A failure prints its seed (`QF_INVARIANT_SEED=<n>`). The generator's
value lists matter: the margin-0 loop in 0.5.0 was invisible until readings equal to thresholds were
added ([lessons](../lessons/test-gaps.md)). A new decision gets a rule in `check()`, not only an example test.

## Known gap

`Ctx` has no notion of other environments, so policy can pick an account another lane holds (held in the [0.5.0 review](../raw/reviews/2026-11-28-pre-0.5.0.md)).

- Windows are judged one by one (`headroom`, `lead_level`, `closing_week`); `invariants.rs` checks lead levels in the trigger rules, no ping-pong and no return home from a closing week ([decision 2026-12-01](../raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md)).

## See also

- [Engine](engine.md), [Core crates](core.md), [Freshness](../concepts/freshness.md)
