---
summary: What a switch is - environments and lanes, the transition steps, cooldown, pin, threshold and margin
sources: [crates/qf-engine/src/transition.rs, crates/qf-engine/src/reconcile.rs, crates/qf-policy/src/lib.rs, crates/qf-adapter/src/login.rs, docs/user-guide.md]
updated: 2026-12-01
---

# Switching

A switch writes another approved account's saved login into a Claude **environment** (a config
folder: `~/.claude` by default, or a **lane**). Every session of that environment uses the new
account from its next request, without a restart. The detail for users is in the
[user guide](../../docs/user-guide.md#what-a-switch-does).

## Rules

- **A switch moves a whole environment.** The destination must be allowed by the group of every running session in it; the strictest mode among them applies (`effective_mode`).
- **Proactive switch** (`proactive()` in [qf-policy](../../crates/qf-policy/src/lib.rs)): unknown live usage decides nothing (`Proactive::Unknown`); then, in order, pin, return home, weekly balance below the trigger, threshold switch at or above it. The trigger is the lowest threshold among the governing groups (`effective_threshold`), capped at `hard_limit_pct` (99). A threshold switch goes only to an account whose windows are all below the live account's lead level (`lead_level`; the candidate's closing week may be fuller, up to 97%); return home and weekly balance only to one strictly below the trigger (both prevent switching back and forth with margin 0).
- **Cooldown** (`cooldown_s`, 300 s) after any written switch except the canary (manual, recovery, accept, automatic). It holds back proactive moves only; recovery does not wait for it. A weekly-balance move also waits until the environment has been idle 5 min, except a move to an account in its closing week ([Weekly balancing](weekly-balancing.md)). Restored from the journal after a restart ([reconcile.rs](../../crates/qf-engine/src/reconcile.rs)).
- **Pin.** A manual switch pins the account until its binding window's reset or `pin_minutes`, whichever is earlier (`pin_until`); earlier still once it reaches `pin_release_pct` (98%) or is no longer live (`pin_holds`), or with `/quay unpin`.
- **Steps.** `start_switch` checks and records the request, `run_transition` writes the login (with an idle wait in Automatic), and each session's first request after it confirms adoption ([transition.rs](../../crates/qf-engine/src/transition.rs)).
- **One account, one environment.** `start_switch` refuses a destination that another environment holds. Policy does not check this before choosing ([held item](../raw/reviews/2026-11-28-pre-0.5.0.md#held-for-a-decision)).
- **Writing the login** happens under Claude's own locks, in Claude's order ([adapter](../components/adapter.md)). A crash mid-switch is resolved at the next start from the journal (`reconcile`).
- **Adoption.** Each session's first request after the switch confirms it; a Claude version whose first real switch is not adopted loses in-place switching ([Claude Code facts](../facts/claude-code.md)).

- **Models.** A per-model weekly window counts only for the models the decision is for: the running sessions' models (each thread's latest; a subagent's or teammate's for 30 minutes after its last request) for a proactive decision; the failed request's model and the known ones for a recovery's target; the failed request's alone for confirming a recovery's limit; all of them while a model is unknown ([decision 2026-12-01](../raw/decisions/2026-12-01-model-aware-decisions.md)).
- **Closing week.** The fullest weekly window that applies to the model, when it resets within 24 h (a closing week), is used up: the live account is measured by its lead level (`lead_level`, leaving the closing week out until the hard limit), a target may have that week up to 97%, and return home waits for it while the live account stays for it (`closing_hold`; the explanation's home state `deferred_closing`) ([decision 2026-12-01](../raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md)).

## See also

- [Groups and modes](groups-and-modes.md), [Weekly balancing](weekly-balancing.md), [Recovery](recovery.md), [Freshness](freshness.md)
- [Engine component](../components/engine.md)
