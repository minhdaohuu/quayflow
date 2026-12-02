# Wiki index

The project's knowledge base, kept by Claude (schema: [CLAUDE.md](CLAUDE.md), recent work:
[log.md](log.md)). Read this first; every page is listed here with its one-line summary.
For users, the published docs are the [README](../README.md) and [docs/](../docs/user-guide.md).

## Concepts

- [Freshness](concepts/freshness.md): Stale is never zero - how a usage reading's age is judged and why unknown never counts as room
- [Switching](concepts/switching.md): What a switch is - environments and lanes, the transition steps, cooldown, pin, threshold and margin
- [Recovery](concepts/recovery.md): Recovering a request that hit a usage limit - one switch, at most one retry, never replayed
- [Groups and modes](concepts/groups-and-modes.md): Groups are data approvals - members, Suggest/Manual/Automatic, approvals, mixed identities, home and ranks
- [Weekly balancing](concepts/weekly-balancing.md): Weekly balancing (0.5.0) - the weekly score, the 1.5x and 5%/day trigger, and its corners
- [Logins and refresh](concepts/logins-and-refresh.md): Saved logins, the vault, who refreshes which token, set-aside accounts, and keeping secrets out

## Components

- [Engine](components/engine.md): qf-engine - state, the observe loop, switches, recovery, journal and the loopback API
- [Policy](components/policy.md): qf-policy - pure decisions (eligibility, proactive switch, recovery target) checked by generated invariants
- [Adapter](components/adapter.md): qf-adapter - Claude's login files and macOS Keychain item, Claude's locks, lanes and processes
- [Core crates](components/core.md): qf-model, qf-vault and qf-provider - shared types and config, the vault, and the usage and profile API
- [CLI and installers](components/cli-and-installers.md): The quayflow CLI, install.sh and install.ps1, quayflow update, startup entries and the PowerShell hook
- [Mod](components/mod.md): The Mod - Claude Code plugin with the request hook, engine link, status line and the /quay pane
- [CI and release](components/ci-and-release.md): CI jobs, test suites, local setup on each platform, and the release workflow with its known gaps

## Facts

- [Claude Code](facts/claude-code.md): Undocumented Claude Code behavior Quayflow depends on - where the code relies on each fact, how it is confirmed, by version

## Lessons

- [Test gaps](lessons/test-gaps.md): Bug classes that tests and reviews missed, why they were missed, and the test that now catches each

## Sources (raw, never edited)

- [2026-11-25 Weekly balancing decisions](raw/decisions/2026-11-25-weekly-balancing.md): The eight decisions behind weekly balancing, as agreed on 2026-11-25
- [2026-11-28 Weekly balance waits for idle sessions](raw/decisions/2026-11-28-balance-idle-wait.md): A weekly-balance switch waits until the environment has been idle 5 minutes (decided 2026-11-28, before 0.5.0)
- [2026-12-01 Closing weeks, per-window room, and the post-switch retry](raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md): A week about to close is used up, windows are judged one by one, and a failure right after a switch is retried without the engine (decided 2026-12-01, before 0.6.0)
- [2026-12-01 Model-aware decisions](raw/decisions/2026-12-01-model-aware-decisions.md): Proactive decisions judge per-model weekly windows with the running sessions' models, not all of them (decided 2026-12-01, before 0.6.0)
- [2026-12-02 Review before 0.6.0](raw/reviews/2026-12-02-pre-0.6.0.md): Full review before 0.6.0 (six reviewers over 38ccf21..884ad31 and every area); ten fixes, the rest held
- [2026-11-30 Review: the balancing idle wait](raw/reviews/2026-11-30-idle-wait.md): Review of the balancing idle wait (0a7fd05..e73cf66) before v0.5.0; five fixes, one race held
- [2026-11-28 Review before 0.5.0](raw/reviews/2026-11-28-pre-0.5.0.md): Full review of v0.4.0..aca0c9a before 0.5.0; four bugs fixed, three items held
- [2026-11-28 Review before 0.5.0: low findings](raw/reviews/2026-11-28-pre-0.5.0-low-findings.md): The low-severity findings of the 2026-11-28 review that the wiki pages cite, not fixed in 0.5.0
