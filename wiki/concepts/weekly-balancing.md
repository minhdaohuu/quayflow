---
summary: Weekly balancing (0.5.0) - the weekly score, the 1.5x and 5%/day trigger, and its corners
sources: [crates/qf-policy/src/lib.rs, crates/qf-engine/src/transition.rs, wiki/raw/reviews/2026-11-30-idle-wait.md, crates/qf-policy/src/invariants.rs, crates/qf-engine/src/core.rs, tests/e2e/sim-usage.ps1, wiki/raw/decisions/2026-11-25-weekly-balancing.md, wiki/raw/decisions/2026-11-28-balance-idle-wait.md]
updated: 2026-12-01
---

# Weekly balancing

Each account's 7-day allowance resets at its own time, and what is unused by then is lost. Since
0.5.0 Quayflow spreads work so that the allowance about to be lost is used first. The decisions are
recorded in [raw/decisions](../raw/decisions/2026-11-25-weekly-balancing.md), and the idle wait in
[its own record](../raw/decisions/2026-11-28-balance-idle-wait.md).

## How it works

- **Score** (`weekly_score` in [qf-policy](../../crates/qf-policy/src/lib.rs)): room left in the general 7d window divided by the time to its reset, with a 5-hour floor. Shown as %/day (`weeklyPerDay` in the API and `quayflow status`).
- **Trigger** (`balance`): below the trigger, move to the first candidate in ranking order whose score is clearly higher than the live account's (`clearly_higher`: 1.5 times and 5%/day more); a tie-ranked candidate that is not clearly ahead is skipped. The same gap is needed to move back.
- **Pick** (`rank_by_score`): highest score; scores within 5%/day are a tie, ordered by `rank_candidates` (lowest lead level first: the fullest window other than a closing week with at least 3% left; a sliver of a closing week ranks by the fullest window; rank decides within 10 points). Unscored accounts rank last and never trigger a move. Threshold switches and recovery pick the same way.
- **Gates** (`headroom`): every window of the target is at or below threshold minus margin, strictly below the trigger, and below the hard limit; a closing week (resets within 24 h) may reach 97%. A move to a closing-week target does not wait for idle ([decision 2026-12-01](../raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md)). The mode decides as for every proactive switch. Balancing is off when any governing group has a home (Preferred) account.
- **Idle wait (Automatic only):** an automatic balancing switch waits until the environment has been idle `balance_idle_s` (300 s): no session seen in a state other than `idle` at a refresh (`busy`, or `shell` while a command runs: the real run on 2026-11-30 showed that state) and no `/v1/step`, tracked in `EnvState::active_at` and passed as `Ctx::idle_ms`. A step from a session no environment lists counts in every environment, and a refresh resets an `active_at` left in the future by a clock set back. The prompt cache has expired by then, so the switch costs nothing extra. Checked after the cooldown; a restart waits the full time (in memory only). In Suggest the suggestion appears at once: accepting it chooses the moment, and a waiting suggestion would be withdrawn at the next prompt. Threshold switches, return home and recovery never wait. In a 14-day simulation balancing doubled total switches but the wait kept the switches made while a session was working near the threshold-only count.

## Corners found in review

- Margin 0 with a target exactly at the threshold made a loop with the threshold switch; fixed in 0.5.0 by `target_max` ([review](../raw/reviews/2026-11-28-pre-0.5.0.md)). `invariants.rs` now generates readings on the thresholds and checks that a move from below the trigger lands below it.
- An account held by another lane can be picked and then refused (held).
- Open, low ([record](../raw/reviews/2026-11-28-pre-0.5.0-low-findings.md#policy)): balancing does not compare the target's 5h room with the live account's; a manual switch whose pin ends at a near reset can be undone by balancing.
- A prompt sent during a usage poll can let one balance switch through after 5 idle minutes; held, low ([review](../raw/reviews/2026-11-30-idle-wait.md)).

## See also

- [Switching](switching.md), [Groups and modes](groups-and-modes.md), [Freshness](freshness.md), [Policy component](../components/policy.md)
