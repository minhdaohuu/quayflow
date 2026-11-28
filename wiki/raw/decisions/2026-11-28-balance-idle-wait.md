---
summary: A weekly-balance switch waits until the environment has been idle 5 minutes (decided 2026-11-28, before 0.5.0)
sources: [crates/qf-policy/src/lib.rs, crates/qf-engine/src/core.rs, crates/qf-engine/src/transition.rs]
updated: 2026-11-28
---

# Weekly balance waits for idle sessions (decided 2026-11-28)

Replaces decision 5 of [2026-11-25](2026-11-25-weekly-balancing.md) ("no idle wait") for the
balancing trigger only. Shipped in 0.5.0.

**Question.** Does weekly balancing switch more often, and does each extra switch have value?

**Evidence.** A 14-day simulation with the real `proactive()` (work hours 08-12, 13-18, 19-22;
2 and 3 accounts; light and heavy use) counted every switch and the "warm" ones, made while a
session had sent a request in the last 5 minutes. Claude's prompt cache is per account, so only a
warm switch costs anything: the next request processes the whole conversation again.

- Balancing roughly doubled total switches, but added only 1 to 7 warm switches over 14 days.
- Example, heavy use on 2 accounts: threshold only 10 switches (3 warm), 114 % of weekly allowance lost, 6.0 h blocked at a limit; balancing 22 (10 warm), 106 % lost, 2.2 h blocked; balancing that waits for idle 16 (6 warm), 110 % lost, 4.2 h blocked.
- Waiting for idle brought warm switches back to the threshold-only count in 3 of 4 cases; it kept most of the gain in allowance used.

**Decision.** A switch for weekly balance waits until no session in the environment has been seen
busy and none has sent a request for `balanceIdleS` (300 s by default, 0-3600). By then the
prompt cache has expired, so the switch costs nothing the pause had not already cost. Threshold
switches, return home and recovery do not wait (they existed before 0.5.0 and are due).

**How.** `EnvState::active_at` is set when the engine starts, when a refresh sees a `busy`
session, and at every `/v1/step`; `qf_policy::Ctx::idle_ms` carries the time since. `balance()`
checks it after the cooldown. In memory only: a restart waits the full time, the cautious side.
Suggest mode waits too, so a suggestion appears once sessions are idle.
