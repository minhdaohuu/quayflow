# qf-policy: rules

- Pure decisions, no I/O. Every decision function is covered by `invariants.rs`, which generates 30,000 situations and checks the rules of CLAUDE.md (stale is never zero, destination allowed by every governing group, strictest mode, soonest only from an exhausted window with a known reset).
- A new decision or branch: add its rule to `check()` there, not only example tests. A failure prints its seed; `QF_INVARIANT_SEED=<n> cargo test -p qf-policy invariants` replays it.
- A fallback never reuses a reading that the main path would refuse.
- Every target gate is below `hard_limit_pct`, whatever the group's threshold and margin allow (config accepts threshold 100, margin 0). The generator covers threshold 100 and a lowered hard limit; keep configuration corners in it, not only defaults.
- Readings dated ahead of the clock are unknown (`Observation::dated_ahead`), and the generator makes some. A threshold switch never targets an account at or above the live account's lead level (`lead_level`: a closing week counts only at the hard limit), a move from below the trigger lands below it, no decision moves straight back (ping-pong), a live account staying for its closing week is not taken home, and the trigger is never above the hard limit: all are rules in `check()`.
