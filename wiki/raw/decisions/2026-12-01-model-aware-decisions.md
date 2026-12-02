---
summary: Proactive decisions judge per-model weekly windows with the running sessions' models, not all of them (decided 2026-12-01, before 0.6.0)
sources: [crates/qf-model/src/lib.rs, crates/qf-policy/src/lib.rs, crates/qf-engine/src/core.rs, crates/qf-engine/src/inspect.rs]
updated: 2026-12-01
---

# Model-aware decisions (decided 2026-12-01)

**Before.** The engine's periodic decision (`decide` in core.rs) called the policy with no model.
Without a model, every per-model weekly window (`7d:<model>`) applied. A Sonnet week at 95% made
an account "95% full" for sessions that run Opus: the live account was left, or a good target
refused. The closing-week change (same day) made it matter more: a per-model week about to reset
could hold an account for a model nobody used. Recovery already passed the failed session's model,
and the switch itself already checked the plan against every running session's model
(`running_models` in transition.rs).

**Decision** (owner, for 0.6.0):
- `qf_model::Models`: the models a decision is for, known ones and whether one is unknown. `Models::one` to confirm a recovery's limit (the failed session's model); `Engine::recovery_models` for a recovery's target (see the second round below); `Engine::env_models` for a proactive decision, the explanation, `quayflow status` and `/v1/accept`: every model the sessions running in the environment used (`session_model` keeps all of a session's models: main thread, subagents, teammates; from `/v1/step` and `/v1/recover`). A session that reported before the registry lists it counts for the default environment until the next prune, as `env_of_session` does.
- The switch's own plan check uses the same `env_models` (it replaced `running_models`).
- Unknown when any running session has not reported a model, or when none runs: every per-model window applies, as before (the cautious side; `session_model` is in memory, so after an engine restart this holds until each session's next request). The known models still count for the plan check then.
- A per-model window applies when it matches any of the models (`Models::applies`). The plan must serve each model (`Ctx::permitted`, `PlanIncompatible`), so the policy no longer proposes a target the switch would refuse.
- The explanation uses the same models as `decide` (it used the asking session's model for the candidates and none for the home state).

**Checked by:** `invariants.rs` generates model sets (unknown, one model, two models, known next to unknown) over 30,000
situations (20,000 before: the two-model sets lowered how often weekly balancing is reached, and the
coverage guard counts absolute numbers), with an independent rule that a destination's plan serves
every running model. Example tests `another_models_weekly_window_does_not_move_the_running_sessions`,
`a_target_must_serve_every_running_model`, and the engine test
`another_models_week_does_not_move_sessions_that_run_another_model` (driven by `tick()` and a
`/v1/step` report).

**First review round** (same day): a session's subagents can run another model, so `session_model`
keeps every model a session used; one unknown session no longer hid the known models from the plan
check; a recovery's target is judged for every model in the environment, not only the failed one;
`quayflow status` shows the binding window for the same models; `quayflow last` compares a late
failure's `failedAt` with the decision, and the Mod keeps only failures at a usage limit.

**Second review round** (same day): a session kept every model it ever used, so an account
set aside for Opus stayed refused after `/model sonnet`; now each thread (main, subagent,
teammate) keeps its latest model, and a subagent's or teammate's counts for 30 minutes after its
last request (`THREAD_MODEL_KEEP_MS`). A recovery's target uses `Engine::recovery_models`: the
failed model and the known ones, never the unknown flag (an idle sibling made an account with room
for the failed request look exhausted); the pre-decision poll uses the same models. Pins take
their reset from the same models. `shareWindowS` is what is left of the window since the switch
was written. `quayflow last` names the limit of the failure that failed last before the decision.
Engine tests cover a restart (models unknown again until the next request) and `/model` changes.

**Check of the second round's fixes** (engine reviewer, same day): a session whose main thread has
not reported is unknown even when a subagent has (an engine restarted during a long subagent
run). `shareWindowS` comes from `share_left` (unit-tested: elapsed time, under 1 s, a clock stepped
back, a switch not found gives 0) and finds the switch in `last_switch` too. The Mod keeps a
failure with no usage readings for the engine (`mayBeLimit`), since the engine confirms from its own
reading then.
