# Wiki log

Append-only, newest last. Each entry: `## [YYYY-MM-DD] <ingest|query|lint> | <subject>`, then what was read and which pages changed.

## [2026-11-28] ingest | wiki created from the existing docs and folder CLAUDE.md files
Read the root and folder `CLAUDE.md` files, `docs/plan.md`, `docs/known-limits.md`, the `docs-sync` skill and the code maps.
Created the schema, the index, 6 concept pages, 7 component pages, `facts/claude-code.md` and `lessons/test-gaps.md`.
Published docs stay at their paths: released binaries and `release.yml` link to them.

## [2026-11-28] ingest | weekly balancing decisions
Copied the decisions of `docs/plan.md` item 1 to `raw/decisions/2026-11-25-weekly-balancing.md`. Pages: weekly-balancing, policy.

## [2026-11-28] ingest | review before 0.5.0
Recorded `raw/reviews/2026-11-28-pre-0.5.0.md` (four fixes, held items). Pages: freshness, switching, groups-and-modes,
weekly-balancing, engine, policy, adapter, cli-and-installers, mod, ci-and-release, test-gaps.

## [2026-11-28] lint | all pages, fact-checked against the code
An independent read found 2 wrong and 15 imprecise claims; all corrected against the code: cooldown after any written
switch, pin release at 98%, unknown live usage first in `proactive()`, tie order, home rules, mixed identities, recovery
mode and soonest rule, `load_config` clamps, the CI jobs. `facts/claude-code.md` no longer copies known-limits.
The low findings the pages cite now have a record (`raw/reviews/2026-11-28-pre-0.5.0-low-findings.md`).
Real-login results stay in `docs/acceptance.md` (no copy in `raw/`). Found and fixed in `docs/user-guide.md`:
"Every group starts in Suggest" (the Default group of a new configuration starts in Automatic, approved).

## [2026-11-28] ingest | weekly balance waits for idle sessions
Recorded `raw/decisions/2026-11-28-balance-idle-wait.md` (simulation evidence, the 5-minute idle wait; replaces "no idle
wait" for the balancing trigger). Pages: weekly-balancing, switching.

## [2026-11-30] ingest | real-login run on Windows before v0.5.0
Read the run recorded in `docs/acceptance.md` (Windows, 2026-11-30: local build `94c4dc7`, Claude Code 2.1.332,
`real-switching.ps1` 13/13, `real-lanes.ps1` 8/8). Pages: facts/claude-code (new version, no fact changed).
The same run showed a session running a command as `shell`, not `busy`: the idle wait now counts any state but
`idle` as in use (`SessionInfo::is_active`). Page: weekly-balancing.
Then X4 7/7, and the first real weekly-balance switch (one switch, after the cooldown and the idle wait, no switch
back), recorded in the same acceptance section. Pages: facts/claude-code.

## [2026-11-30] ingest | recovery's pick by weekly score, simulated
`sim-usage.ps1` step 7 now gives two accounts room, so recovery's pick by weekly score is checked end to end (50
checks). Its first version passed with the old pick: weekly balancing moved the live login to the expected account
later. Pages: lessons/test-gaps (new row).

## [2026-11-30] ingest | review of the balancing idle wait
Recorded `raw/reviews/2026-11-30-idle-wait.md`: five fixes (the transition's idle wait counts `shell`, a clock set
back, unlisted requests count everywhere, Suggest does not wait, an invariant on the idle time), one race held.
Corrects "Suggest mode waits too" in the idle-wait decision. Pages: weekly-balancing.

## [2026-11-30] lint | all pages, before v0.5.0
`check-docs.py` clean; every `sources` file exists and every function a page names is in the code; every page has a
See also. The held items in `raw/reviews/2026-11-28-pre-0.5.0.md` are still open. No change needed (run after the
idle-wait review; its pages were checked the same way).

## [2026-11-30] ingest | release v0.5.0
The release is recorded in `CHANGELOG.md` ([0.5.0] - 2026-11-30): weekly balancing with its idle wait, the group
screen, every window and the sign-in renewal time in `quayflow status`, and the review fixes. The pages already
describe 0.5.0; none changed.

## [2026-11-30] ingest | a real usage limit on Windows (v0.5.0 code)
`real-headless.ps1` X1 passed with a real limit (recovered, one switch, one retry, clean output) on Claude Code
2.1.332, build `21c9889`; the five-hour window reset before X3 and X5, which are not counted. Recorded in `docs/acceptance.md`.
No page changed: the facts and the recovery page already describe this.

## [2026-11-30] lint | docs review after v0.5.0
Four reviewers read every published doc and the wiki against the code; each finding was checked before editing.
Fixed in the docs: the tie-break (lowest binding window, not five-hour room), the 60 s quiet-moment wait of every
automatic switch, `balanceIdleS` editing, uninstall `--yes` and lanes, API refusal codes, the sign-in line, check
counts and the 2026-11-30 results in `docs/acceptance.md`, shipped items in `docs/plan.md`. A Mod bug was found
(the accept review's ignored Wait for idle toggle) and fixed. Pages: components/engine (the process is `quayflow serve`), components/mod, facts/claude-code.

## [2026-11-30] ingest | release v0.5.1
`CHANGELOG.md` [0.5.1]: the accept review's ignored Wait for idle toggle (already in components/mod) and the docs
review after v0.5.0. Lint: the pages changed in the docs review were checked against the code; no other page changed.

## [2026-12-01] ingest | closing weeks and the post-switch retry
Decision record [2026-12-01](raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md), from the owner's logs:
a main-thread usage-limit failure right after a teammate's recovery was not recovered (the Mod could not reach the
engine while Claude Code re-initialized for the new account), and an account with 13% of a week closing in 5 h was
skipped as "87%". Pages: concepts/switching, concepts/weekly-balancing, concepts/recovery, components/policy, components/mod.
/code-review of the change, fixed before commit: a sliver (over 97%) of a closing week ranks by the fullest window;
return home when the live account is left anyway; the Mod stops reconnecting 25 s after the recovery (inside the
engine's 30 s share window), shares a failure that arrived during the recovery call, and posts skipped failures once.
Second /code-review: the local share now needs the session's readings at 100% and an engine never reached; the share
window comes from the engine (`shareWindowS`); skipped failures survive /clear and a failed post; the explanation's home
state uses `headroom` and `deferred_closing`; logged agent ids are filtered (`log_tag`). Pages: concepts/recovery.
Third /code-review: a near-simultaneous failure is shared; a failure the engine took is never retried locally; the
remembered recovery is per session; the explanation's home state uses the model the engine decides with (none).
Docs sync after the change: README, Mod README, user guide, tech spec, acceptance, folder CLAUDE.md files; wiki
concepts/switching, concepts/weekly-balancing, concepts/recovery, facts/claude-code (re-initialization after a
switch, 2.1.332), lessons/test-gaps (a host that is never briefly away). `quayflow last` counts a late `link_off`.

## [2026-12-01] ingest | model-aware decisions
Decision record [2026-12-01](raw/decisions/2026-12-01-model-aware-decisions.md): `decide` judged every per-model
weekly window; it now uses the running sessions' models (`Models`, `Engine::env_models`, each thread's latest;
`Engine::recovery_models` for a recovery's target). Two review rounds on the same day. Pages: concepts/switching,
components/policy (30,000 generated situations with model sets).

## [2026-12-02] ingest | review before 0.6.0
Review [2026-12-02](raw/reviews/2026-12-02-pre-0.6.0.md): six reviewers; ten fixes (recovery with an idle sibling's
model, no shared retry after a switch to the soonest account, recovery gate below the trigger, accept after the
live account changed, `quayflow last` and not-a-limit failures, `--help` on commands, closing-week ties), the rest
held. `invariants.rs` no longer calls the functions it checks. Pages: lessons/test-gaps.

## [2026-12-02] ingest | release 0.6.0
CHANGELOG [0.6.0]: closing weeks, windows judged one by one, model-aware decisions, the post-switch local retry,
and the fixes of the [review before 0.6.0](raw/reviews/2026-12-02-pre-0.6.0.md). Lint: `check-docs.py` clean (index,
links, versions). Not yet tested with a real weekly limit or a real post-switch failure (docs/known-limits.md).
