---
summary: The eight decisions behind weekly balancing, as agreed on 2026-11-25
sources: [docs/plan.md]
updated: 2026-11-28
---

# Weekly balancing: decisions (agreed 2026-11-25)

Copied from `docs/plan.md` item 1 as agreed, with the review corrections it carried. Shipped in 0.5.0.

**Problem.** A proactive switch had one trigger: the live account's binding window reaching the
group threshold (85%). Typical use stays under 85% of 5h, so one account carried all the work while
the others' weekly allowance expired unused at their own 7d resets; return home drained the home
account's week first.

1. **Weekly score.** `score = (100 - pct7d) / max(hours_to_7d_reset, 5)`: the weekly room that would be lost soonest scores highest. The 5-hour floor caps the score of an account close to its reset at its room over 5 hours; it can still be the best target, since that room is lost at the reset. Only the general 7d window is scored; per-model weekly windows still act through the binding-window gate.
2. **5h is a gate, not a score.** An account is a target only if its binding window (fullest of 5h, 7d and per-model weekly) is at or below threshold minus margin.
3. **Pick.** Every proactive switch, in every group, picks the eligible account with the highest weekly score; scores within 5%/day are a tie, which goes to the account with more five-hour room, then rank. Recovery after a real limit picks the same way among accounts with room to gain, otherwise the most room below the limit, then soonest available.
4. **Balancing trigger.** Below the threshold, switch when the best eligible candidate's score is at least 1.5 times the live account's and at least 5%/day higher. The same gap is needed to switch back, which prevents switching back and forth.
5. **Timing and cooldown.** Same as any proactive switch: no idle wait, the 5-minute proactive cooldown (`Tuning::cooldown_s`), restored from the journal after an engine restart.
6. **Home wins.** With a Preferred account in the governing groups, return home and the threshold trigger work as before and the balancing trigger does not apply. The threshold switch's pick still uses the score.
7. **Unscored accounts.** A fresh reading with no 7d window or no 7d reset time gets no score. Such an account stays eligible but ranks after every scored account. It never triggers a balancing switch, and an unscored live account never balances away. Stale or missing readings are never targets.
8. **Lanes: out of scope.** An account live in another environment is treated as before.

No on/off setting: the group's mode decides (Automatic switches, Suggest suggests, Manual ignores).
Existing Automatic groups now also switch on weekly balance; modes are not changed (CHANGELOG, Changed).
