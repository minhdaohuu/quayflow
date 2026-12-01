---
summary: A week about to close is used up, windows are judged one by one, and a failure right after a switch is retried without the engine (decided 2026-12-01, before 0.6.0)
sources: [crates/qf-policy/src/lib.rs, crates/qf-policy/src/invariants.rs, mod/quayflow/hooks/step.ts, crates/qf-engine/src/transition.rs, crates/qf-engine/src/recovery.rs]
updated: 2026-12-01
---

# Closing weeks, per-window room, and the post-switch retry (decided 2026-12-01)

Two problems seen with the owner's real accounts on 2026-12-01 (Windows, Claude Code 2.1.332).

## 1. A main-thread failure right after a switch was not recovered

**Evidence.** At 18:02:09 a teammate (`director`) of session `32c470ff` hit the 5-hour limit and
was recovered (switch and retry). 0.7 s later the main thread's request, sent before the switch,
failed at the same limit. The engine logged no `failure.shape` and no `recovery.decision` for it.
Claude Code set "continue automatically at 10:10pm". The session only went on because a teammate
message arrived 3 s later. The next `hello` from the session came 36 s later (18:02:46.8). Every
earlier switch was followed by a new `hello` too. In the same window the built-in `web-fetch`
agent was "no longer available" and then available again. Claude Code re-initializes
account-scoped state after an account change, and for that time the Mod could not reach the
engine. The hook then returned Claude's result without a trace (`step.ts`, `!Q.link.on`).
Earlier recoveries worked because the failed request's hook finished its engine calls before
Claude Code used the new login.

**Decision.**
- After a recovery it received in the last 30 s, a failed request's hook keeps trying to reach the engine (handshake every 2 s, until 5 s before the share window the engine sent with that switch ends, 25 s after it by default, so the engine is still asked within the window).
- If it still cannot, it shares the recovery itself, as the engine does for concurrent failures. Conditions: the engine took neither the failure nor the recovery request (when it took the failure, a lost connection may hide a decision it made: nothing is retried); the session's own readings show a window at 100% (as the engine's `confirm_limit`; an overloaded API or a network error is not shared); the request started before the recovery was asked; the share window has not ended (a failure just before that recovery was asked, at the same limit, is shared too); it is not an `auth` or `model_not_found` failure. One retry, no switch.
- The recovery is kept in the `recovery` session-state atom, so it survives a reload of the module.
- Failures the hook could not report are kept in the `skipped` atom. They are posted to `/v1/failure` with `skipped` (`link_off`, `aborted`, `retried_locally`) once the link is back. A failure the engine already received (the link dropped during the recovery call) is not posted again. The queue is read and cleared in one state update and carries its session id.
- The engine logs every `/v1/step` with `ok: false` as `step.failed`.

In the 18:02 log the session still read the old account's 100% when the main thread failed: the
first step on the new account was reported 40 s later (`adoption` at 18:02:49.97), so the
readings condition does not lose the case that motivated the change.

## 2. A week about to close was skipped and lost

**Evidence.** The live account A was at 95% of its 5-hour window. Account B was at 0% of its
5-hour window and 87% of a week that reset in 5 hours. The policy said "no approved account has
75% or less" and stayed. Every path measured an account by its fullest window
(`binding_for`): the threshold switch, weekly balance, recovery's first pass and the
explanation. Recovery's fallback ranked by the same number, and at 18:02 it chose an account at
83% of its 5 hours over B. Widening only the target gate would have caused ping-pong:
the live account at 87% is over the 85% trigger.

**Decision** (owner: use the week up to 99-100%, nothing lost):
- **Closing week** (`closing_week`): the fullest applicable weekly window, when it resets within 24 h (`CLOSING_HOURS`).
- **`headroom`**: every applicable window must be at or below threshold - margin. A closing week may reach 97% instead (`CLOSING_MIN_ROOM` 3%: a switch costs the prompt cache, so a sliver is not worth one).
- **Lead level** (`lead_level`): the fullest applicable window, leaving out a closing week below the hard limit. The live account is left at the trigger by its lead level, so a closing week is used up to 99% (`hardLimitPct`), and a request that still hits the limit is recovered. Candidates are ranked by lead level.
- **Balancing:** a balancing move to a closing-week target does not wait for idle. Sessions that never pause would wait past the reset.
- **Return home** waits while the live account stays for its closing week (`closing_hold`). The explanation says so: home state `deferred_closing`, "Home ready, return deferred (week closing)".
- **Shown levels** (`shown_level`, `Candidate::shown`): an account whose only window is a closing week is shown by that week, never "0%".

**Checked by:**
- `invariants.rs`, over 20,000 generated situations. Lead levels are used in the trigger rules. New rules: no switch straight back (ping-pong); no return home from a closing week. The coverage guard counts closing-week switches.
- Example tests in `tests.rs` (`closing_world`: the accounts of 2026-12-01).
- The fake API (`tests/sim/fake_api.py`) now gives weekly windows a 5-day default reset, because a 1-hour weekly reset made every week closing.

**Not changed:** `decide` still passes no model to the policy. Every per-model window counts for
the environment's proactive decision. Recovery passes the session's model.
