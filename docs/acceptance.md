# Acceptance status

The [release conditions](requirements.md#release-conditions-for-10) require recorded results against a **release build**. This page keeps four kinds of evidence apart. They are not interchangeable.

## Kinds of evidence

- **Logic:** Rust unit and scenario tests on a fake Claude environment (`cargo test`; scenarios in `crates/qf-engine/tests/engine.rs`), and the Mod tests (`claude plugin test mod/quayflow`). They prove decisions and file handling. They cannot prove client adoption, isolation or refresh behavior.
- **Smoke:** `tests/e2e/smoke-fake-env.ps1`, which runs the real `quayflow.exe` process against a fake environment (22 checks), and `tests/e2e/cli-fake-env.ps1`, which covers CLI argument validation and error paths the same way (79 checks). On Linux and macOS, `tests/e2e/smoke-unix.sh` installs, starts, updates and removes the real program in a fake environment (18 checks, including an update that refuses an installer whose attestation does not verify), and `installer/test-install.sh` tests `install.sh` (57 checks; CI runs it under dash and bash on Linux, and under the system `sh` on macOS).
- **Simulation:** `tests/e2e/sim-usage.ps1` scripts usage over time from a loopback fake of the usage, profile and token API (`tests/sim/fake_api.py`) and checks observation, suggestion, Automatic switching, return home, stale data, backoff, rejected tokens, hard-limit recovery and its pick by weekly score (against the account with the least usage), concurrent failures, the all-exhausted case, idle-account token refresh, and weekly balancing below the threshold with the windows, resets and weekly scores in `quayflow status`, the sign-in line (renewed, refused), and a refused sign-in kept across an engine restart (50 checks; on Windows in CI; an earlier version with 39 checks, before recovery's pick by weekly score, was run on macOS with `-Exe target/debug/quayflow` and `QUAYFLOW_KEYCHAIN=off` on 2026-11-25). It proves Quayflow's logic against these fakes, not that the real service behaves the same.
- **Real:** owner-run scripts against real logins (`tests/e2e/real-switching.ps1`, `tests/e2e/real-lanes.ps1`, `tests/e2e/real-headless.ps1`, and on macOS `tests/e2e/real-macos-keychain.py`) and manual steps. Only this kind of evidence can pass a scenario. Each result below names its date, script, case and build.

Logic, Smoke and Simulation run in CI on every change: the Rust and Mod tests on Windows, Linux and macOS, the PowerShell suites on Windows, the shell suites on Linux and macOS. The macOS job first passed on GitHub on 2026-11-08 (run 42491053892, Apple silicon).

## Real runs

### Windows, 2026-11-03

`real-switching.ps1` (cases H, S, R1, R2) 13/13 and `real-lanes.ps1` 8/8, with two real accounts (one organization, one personal) on Claude Code 2.1.316, on a **local build of commit `0e657ca`** (GNU toolchain), not a published release.

An earlier real run the same day found a defect, fixed in `0e657ca`: a request that was already in flight when a switch was written finished on the previous account (as designed) and was taken as proof that Claude does not adopt a switched login, which turned in-place switching off. Requests are now classified by when they started.

### Windows, 2026-11-07: a real usage limit

Three real accounts, one of them at 100% of its 7-day window:

- Interactive (build not recorded): Suggest mode suggested a switch at the limit and accepting it switched; Automatic mode recovered with one switch and one retry.
- Headless, on a **local build of the v0.1.3 code**: `tests/e2e/real-headless.ps1` cases X1 to X5, 42/42 checks. X1: Automatic recovery, one switch, one retry, one clean JSON result. X2: three parallel runs share one switch and every run answers. X3: Suggest mode, no switch, no question, no hang; Claude's own result stands. X4: engine stopped; `claude -p` behaves as without Quayflow. X5: a run fails at the limit, `quayflow last` names a time to run again, and a fresh `claude -p` succeeds on another account. In every case stdout was exactly Claude's JSON and no Quayflow line appeared on stdout or stderr.
- Update, on a **local build of the v0.1.4 code**: `quayflow update --source` handed the install to `install.ps1 -Update`: engine stopped and restarted, consents and PATH unchanged, the Mod installed from a local folder left as it was. Against the published v0.1.3 it refused with "no update mode" and changed nothing.

### Windows, 2026-11-10: the engine started by requests

Windows 11, Claude Code 2.1.319, a **local build of the engine-availability work released in v0.4.0** (without its Default-group change) (`quayflow.exe` SHA-256 `5278d9a1…`, not a published release), three real accounts, Automatic mode. Installed with `install.ps1 -Source target\local-dist -SkipAttestation`: the old engine was stopped and the new one started. No account was at a real usage limit, so each run used a simulated one (`QUAYFLOW_SIM_LIMIT=1`, `simulate-limit.json`); a simulated limit is confirmed without reading usage.

- **Engine ended, then a limit:** the engine process was killed and `claude -p` started. Its request started the engine again, switched the environment (one switch) and retried once; stdout was Claude's answer, exit code 0, 8 s in all.
- **Engine stopped, mark removed, first request:** `quayflow stop`, then `engine.stopped` deleted. The run started the engine on demand and recovered with one switch and one retry; stdout was Claude's answer, exit code 0, 6 s in all.
- **Stopped on purpose:** after `quayflow stop`, `claude -p` did not start the engine and the mark stayed; stdout was Claude's answer, exit code 0.
- **Interactive:** a new interactive session with the engine stopped started it, switched at the simulated limit and retried the same request once.
- **Not testable by hand:** a request cancelled while the engine is being started (an Esc that early makes Claude Code take the prompt back before the request runs; afterwards the engine started and recovered in under 4 s). Covered by code review only.

Not covered by this run: a real usage limit; the on-demand usage check during a recovery (the saved readings were still fresh); an engine that ends in the middle of a long session.

### Windows, 2026-11-30: before v0.5.0

Windows 11, Claude Code 2.1.332 (a second session on 2.1.330 ran in the same environment), a **local build of commit `94c4dc7`** (the v0.5.0 code before the idle-wait fixes `21c9889` and `52d0112`: weekly balancing with its idle wait, the group editor, the review fixes; `quayflow.exe` SHA-256 `2261716b…`, GNU toolchain), not a published release. Installed with `install.ps1 -Source dist -Update`: the engine was stopped and the new one started, consents and PATH kept. Three real accounts registered (organization and personal); the scripts used two of them.

- `real-switching.ps1`: 13/13. H: a headless job switched mid-run, 2 requests before on the first account and 3 after on the second, one process, exit 0, one JSON result. S: the same during parallel subagents, 3 requests before and 3 after. R1: a simulated limit in Automatic, exactly one recovery decision with one switch and one retry, one JSON result, the other account live. R2: Suggest, no switch in headless, live account unchanged.
- `real-lanes.ps1`: 8/8. Lane links (junctions for folders, hard links for `settings.json` and `CLAUDE.md`) created and checked, the second account switched into the lane, linked skills visible in a real Claude session there, the default login unchanged, links intact after the session, shared skills surviving deletion.
- `real-headless.ps1 -Case X4`: 7/7. With the engine stopped, `claude -p` behaves as without Quayflow and does not restart the engine; with it running, stdout is exactly one JSON result and no Quayflow text appears (4.4 s on, 3.4 s off, one sample each).
- `real-headless.ps1 -Exhausted <account> -Case X1,X3,X5` on a local build of `21c9889` (before the idle-wait review fixes, which do not touch recovery), with a **real usage limit** (one account at 100% of its five-hour window): X1 passed 7/7. The session's own rate limits confirmed the limit (100% five_hour), the engine switched once and retried once, the run exited 0 with exactly one JSON result and no Quayflow text, and `quayflow last` reported `recovered` from the exhausted account. Only one other account had room, so the weekly-score pick had a single candidate. The account's five-hour window reset seconds later, before X3 started: X3 and X5 then ran without a limit (Claude answered, exit 0) and their limit checks failed for that reason only. They are not counted.
- Afterwards the original account was live, no lane was left, and no pin. R2's recovery suggestion stayed on screen for its 15 minutes, as designed.
- Weekly balancing, unscripted, in Automatic: the live account had 8%/day of weekly room against 21%/day on another. While the cooldown ran the decision named it; once the cooldown ended and a session was still working, it read "weekly balance would move to … once this environment has been idle 5 min". The switch came about 8.5 minutes after the cooldown ended, once the sessions had been idle: one switch, its journal reason `weekly balance: …` with accounts by id, and no switch back.
- Found in this run: a session running a command shows as `shell`, not `busy`. The idle wait counted only `busy`; it now counts any state but `idle` (fixed before v0.5.0).

Not covered by this run: X2, X3 and X5 with a real usage limit (`real-headless.ps1`; recovery's pick by weekly score is new in v0.5.0; it is checked in `sim-usage.ps1` against the real engine and a fake usage API, where the check fails when recovery picks by least usage); Open New Session; a fresh install from a published release.

After the release, `quayflow update` from the local build to the published v0.5.0 (2026-11-30): it checked the installer's hash and attestation, the installer checked every program's hash and attestation and `SOURCE_COMMIT` (`d83d912`), stopped and restarted the engine, kept consents and PATH, and left the Mod, installed from a local folder, as it was. `quayflow version` then printed 0.5.0.

After the v0.6.0 release, `quayflow update` to the published v0.6.0 (2026-12-02): it checked the hash and attestation of `quayflow.exe`, `quayflow-bg.exe` and `SOURCE_COMMIT` (`da8bc98`), stopped and restarted the engine, and left the Mod, installed from a local folder at the same commit, as it was. `quayflow status` then showed engine 0.6.0 with the published build's SHA-256.

### Linux, 2026-11-08

Ubuntu 24.04 x86_64, Claude Code 2.1.319, a **local build of commit `cc80dba`** (released in v0.1.5), two real accounts (one personal, one organization). The PowerShell scripts ran with PowerShell 7.

- `real-switching.ps1`: 13/13. H: a mid-job switch, requests before it on the first account and after it on the second, same process, one JSON result. S: the same during two parallel subagents. R1: simulated limit in Automatic, one switch, one retry, one JSON result. R2: Suggest, no switch in headless.
- `real-lanes.ps1`: 8/8. Lane links (symbolic links on Linux) created and checked, a real headless job inside the lane on the second account, the default login unchanged, the shared setup intact after deleting the lane.
- `real-headless.ps1 -Case X4`: 7/7. With the engine stopped, `claude -p` behaves as without Quayflow; with it running, stdout is exactly one JSON result and no Quayflow text appears.
- After every switch, `~/.claude/.credentials.json` and `~/.claude.json` stayed `0600`; vault files `0600` in a `0700` folder.
- Manual, in an interactive session on the desktop, on later local builds of the same branch: adding both accounts through the sign-in window; a switch from the `/quay` pane and back; a suggestion (threshold lowered to 5%) shown pinned, accepted with `/quay accept`, and verified on the next request.

**Linux is not fully tested.** Not run on Linux: X1, X2, X3 and X5, which need an account at a real usage limit; Open New Session; an install and update from a published release; any distribution other than Ubuntu 24.04.

### macOS, 2026-11-08

macOS 27.2 on Apple silicon, Claude Code 2.1.319, a **local build of the macOS work** (released in v0.1.6), two real organization accounts, installed with `install.sh --source`. The PowerShell scripts ran with PowerShell 7.

- `tests/e2e/real-macos-keychain.py --auto`: 19/19, before Quayflow was built, in a throwaway environment (the default login untouched). The planned Keychain switch: two running interactive sessions and a headless run used the new account from their next request (the first 0.5 s after the switch); the item read back as written with its other entries kept; Claude's locks held 0.11 s; no Keychain dialog; the sessions stayed on the new account after the `.credentials.json` copy was removed.
- `real-switching.ps1`: 13/13. H: a headless job switched mid-run, 2 requests before on the first account and 3 after on the second, one process, one JSON result. S: the same during two parallel subagents (4 and 4). R1: a simulated limit in Automatic, one recovery decision with one switch and one retry (the retry started 11 ms after the Keychain write and ran on the new account), one JSON result. R2: Suggest, no switch in headless, live account unchanged. Each switch held Claude's locks 176 to 206 ms; the engine removed the `.credentials.json` copy 35 to 36 s after the last switch.
- `real-lanes.ps1`: 8/8. Lane links (symbolic links) created and checked, the second account switched into the lane, linked skills visible in a real Claude session there, the default login unchanged, links intact after the session, shared skills surviving deletion; no Keychain item left behind.
- Manual: registering the live login and adding the second account through `/quay add` (sign in first; Claude's sign-in opened in a new Terminal window); the engine started at sign-in by the LaunchAgent (about 20 s after the login; macOS showed its one-time "App Background Activity" notice).

**macOS is not fully tested.** Not run on macOS: `real-headless.ps1` (X1 to X5; all but X4 need a real usage limit), Open New Session, an install and update from a published release, and Intel Macs.

### Still open

- Every result above ran on a local build. The scenarios must be repeated on a release build before 1.0.
- Claude's own in-process usage-limit wait adopting a login switched during the wait (AC-23).

## Scenarios

| ID | Scenario | Logic / Smoke evidence | Real evidence | How to run |
|---|---|---|---|---|
| AC-01 | Ordinary interactive launch | Smoke: engine start, single instance, no window | Not run | Install, run `claude`, check status line |
| AC-02 | Ordinary headless launch | — | Passed (local build, 2026-11-03): cases H, S, R1 each exited 0 with one JSON result. Passed (local build of v0.1.3 code, 2026-11-07): `real-headless.ps1` X1 to X5, including X4 with the engine stopped (behaves as without Quayflow). Linux (local build `cc80dba`, 2026-11-08): cases H, S, R1 and X4. macOS (local build, 2026-11-08): cases H, S and R1 each exited 0 with one JSON result. Windows, Claude Code 2.1.332 (local build `94c4dc7`, 2026-11-30): cases H, S and R1 each exited 0 with one JSON result; X4 7/7; X1 7/7 with a real limit (local build `21c9889`). | `real-switching.ps1 -Case H` (one JSON result); `real-headless.ps1 -Case X4` |
| AC-03 | Register existing login | Logic `register_requires_consent_and_group`; Smoke | Partly: the live login registered from `/quay` on macOS (local build, 2026-11-08) | `/quay register` or `quayflow register` |
| AC-04 | Add or cancel another login | — (needs sign-in window) | Partly: an add completed through the sign-in window on Linux and macOS (local builds, 2026-11-08); cancel not run | `quayflow add`, cancel once, complete once |
| AC-05 | Reauthenticate, duplicate, remove, dead refresh | Logic: duplicate, `model_not_found`/auth fallback | Not run | `quayflow reauth`, `remove`; dead token needs a revoked login |
| AC-06 | Unassigned project uses Default | Logic `project_resolution_longest_match` | Not run | Start Claude in an unassigned folder; `/quay status` |
| AC-07 | Explicit project / hostile repository | Logic (assignments only from the engine's config) | Not run | Assign a folder; add `.claude/` content in the repo; check the group |
| AC-08 | Suggest in headless | Logic `recovery_refuses_unconfirmed_limits_and_suggest_mode_only_records` | Passed (local build, 2026-11-03): case R2, no switch, live account unchanged; again on Claude Code 2.1.332 (local build `94c4dc7`, 2026-11-30). Passed with a real limit (local build of v0.1.3 code, 2026-11-07): `real-headless.ps1` X3, no switch, no question, no hang, Claude's own result stands; X5, `quayflow last` names a time to run again | `real-switching.ps1 -Case R2`; `real-headless.ps1 -Case X3,X5` |
| AC-09 | Threshold and stale usage | Policy tests `stale_is_never_zero`, `threshold_switches_to_lowest_fresh_with_margin` | Partly: a suggestion at a threshold lowered to 5% shown, accepted and verified on Linux (local build, 2026-11-08); stale usage not watched | Watch `quayflow status` over a session |
| AC-10 | Account ranking | Policy `ranks_break_close_choices_only`, `a_sliver_of_a_closing_week_ranks_by_its_fullest_window`, `recovery_prefers_a_closing_week_with_five_hour_room`, exclusions explained in status | Not run | `quayflow status` eligibility column |
| AC-11 | Group conflict | Logic `group_conflict_names_the_blocking_session` | Not run | Two sessions in different groups; `/quay use` |
| AC-12 | Lanes | Logic `create_check_delete_keeps_shared_setup`, `lanes_switch_independently` | Passed (local build, 2026-11-03): `real-lanes.ps1` 8/8. Links created and checked, second account switched into the lane, a real Claude session in the lane saw a linked skill, lane login was the target account, default login unchanged, links intact after the session, shared skills survived deletion. Linux (local build `cc80dba`, 2026-11-08): 8/8, with symbolic links. macOS (local build, 2026-11-08): 8/8, with symbolic links; no Keychain item left after deleting the lane. Windows, Claude Code 2.1.332 (local build `94c4dc7`, 2026-11-30): 8/8. | `quayflow lanes create work`; run Claude with plugins in the lane |
| AC-13 | Mid-job switch | Logic `manual_switch_pins_and_tracks_adoption`, `request_in_flight_at_the_switch_is_not_adoption_evidence` | Passed (local build, 2026-11-03): case H, 2 requests before the swap on the first account, 3 after on the second. Linux (local build `cc80dba`, 2026-11-08): case H. macOS (local build, 2026-11-08): case H, 2 requests before the switch, 3 after. Windows, Claude Code 2.1.332 (local build `94c4dc7`, 2026-11-30): case H, 2 before, 3 after. | `real-switching.ps1 -Case H` |
| AC-14 | Concurrent requests and subagents | Logic: concurrent recovery shares one switch; Mod tests 'a failure while the engine is out of reach right after a switch' (one local retry, no switch) | Passed (local build, 2026-11-03): case S, two parallel subagents, 4 requests before and 4 after the swap on the expected accounts. Passed with a real limit (local build of v0.1.3 code, 2026-11-07): `real-headless.ps1` X2, three parallel runs share one switch and every run answers. Linux (local build `cc80dba`, 2026-11-08): case S. macOS (local build, 2026-11-08): case S, 4 requests before the switch, 4 after. Windows, Claude Code 2.1.332 (local build `94c4dc7`, 2026-11-30): case S, 3 before, 3 after. | `real-switching.ps1 -Case S`; `real-headless.ps1 -Case X2` |
| AC-15 | Local tools and user input | — | Passed (local build, 2026-11-03): case H, sequential tools continued across the swap in the same process | Case H (tools continue; no replay) |
| AC-16 | Lock held before write | Logic `held_lock_leaves_login_unchanged`; Smoke | Not run | Covered by Smoke on the real binary; repeat with real login optional |
| AC-17 | Post-write uncertainty | Logic: uncertain path reconciled from file state | Not run | Kill the engine during a switch (manual) |
| AC-18 | Account adoption | Logic adoption tracking | Passed (local build, 2026-11-03): cases H and S, per-request identity matched the switch. Linux (local build `cc80dba`, 2026-11-08): cases H and S. macOS (local build, 2026-11-08): cases H and S, the switched Keychain login adopted at the next request. Windows, Claude Code 2.1.332 (local build `94c4dc7`, 2026-11-30): cases H and S. | Cases H and S (per-request identity) |
| AC-19 | Synthetic pre-request verification | Not built: out-of-group switches are refused | n/a | — |
| AC-20 | Refresh race | Logic `native_refresh_is_captured_into_the_vault` | Not run | Long session across a token refresh; vault stays valid |
| AC-21 | Hard-limit recovery | Logic `recovery_automatic_switches_once_and_retries_once`; Simulation | Simulated limit passed (local build, 2026-11-03): case R1, one recovery decision with a switch and one retry. Real limit passed (2026-11-07): interactive (build not recorded) Automatic recovery with one switch and one retry, and interactive Suggest with accept; headless `real-headless.ps1` X1, one switch, one retry, one clean JSON result, `quayflow last` reports `recovered` (local build of v0.1.3 code). Linux: simulated limit only (case R1, local build `cc80dba`, 2026-11-08). macOS (local build, 2026-11-08): simulated limit only (case R1); the retry started 11 ms after the Keychain write and ran on the new account. Windows, Claude Code 2.1.332 (local build `94c4dc7`, 2026-11-30): simulated limit (case R1), one recovery decision, one switch, one retry; and a real limit (local build `21c9889`, before the last review fixes): `real-headless.ps1` X1, one switch, one retry, one clean JSON result, `quayflow last` reports `recovered`. | `real-switching.ps1 -Case R1` (simulated); `real-headless.ps1 -Exhausted <label> -Case X1` (real limit) |
| AC-22 | Unknown side effect | Logic: one retry of the failed request only | Not run | Review journal after R1 |
| AC-23 | All accounts exhausted | Logic `all_exhausted_switches_to_soonest_without_retry`; Simulation (switch to the soonest, no retry) | Not run (**release condition**: Claude's wait adopts a switch) | Needs all accounts at a limit |
| AC-24 | Deadline, cancellation, exited process | Logic: aborted requests never retried (Mod tests) | Not run | Ctrl+C during a held job |
| AC-25 | Headless output | — | Passed (local build, 2026-11-03): cases H, S, R1, one JSON result each. Passed with a real limit (local build of v0.1.3 code, 2026-11-07): `real-headless.ps1` X1 to X5, stdout exactly Claude's JSON and no Quayflow line on stdout or stderr. Linux (local build `cc80dba`, 2026-11-08): cases H, S, R1, X4. macOS (local build, 2026-11-08): cases H, S, R1. Windows, Claude Code 2.1.332 (2026-11-30): cases H, S, R1 and X4, one JSON result each (local build `94c4dc7`); X1 with a real limit, no Quayflow line (local build `21c9889`). | Cases H, S, R1 check one JSON result; `real-headless.ps1` |
| AC-26 | Open or replace with full history | Logic history copy tests | Not run | `/quay replace <lane>` in PowerShell 7 and 5.1 |
| AC-27 | Failed handoff | Logic `refuses_diverged_destination` | Not run | Diverge a lane copy; retry handoff |
| AC-28 | Engine stop, crash, restart | Logic `crash_reconciliation_never_replays`; Smoke stop respected | Partly: with the engine stopped, `claude -p` behaves as without Quayflow (local build of v0.1.3 code, 2026-11-07, `real-headless.ps1` X4; Linux (local build `cc80dba`, 2026-11-08); Windows again (local build `94c4dc7`, 2026-11-30)). Crash mid-switch and restart not run (release condition) | Kill the engine mid-switch; restart; read journal |
| AC-29 | Vault inaccessible | Logic `protect_failure_writes_nothing` | Not run | Copy the vault to another Windows user and try to load |
| AC-30 | Diagnostics and cleanup | Logic `journal_and_report_hold_no_secrets`; Smoke | Not run | `quayflow report`; `quayflow uninstall --delete-data` |
| AC-31 | Unknown version | Logic: static check per version | Not run | Install a new Claude version; check `quayflow canary` |
| AC-32 | Denied capability | No bypass code exists | n/a | — |
| AC-33 | Update or mixed runtimes | Logic: oldest running version governs; Smoke (`smoke-unix.sh` update) | Partly: `quayflow update` from a local v0.1.4 build (2026-11-07); mixed Claude versions not run | Run two Claude versions; update |
| AC-34 | Long-duration and fault testing | — | Not run | 24 h run with `quayflow status` sampling |
| AC-35 | Mixed-identity group | Logic and Smoke: disclosure once | Not run | Register org + personal in Default |
| AC-36 | Manual pin | Policy `pin_holds_until_release_level`; Smoke | Not run | `/quay use`, observe no suggestions |
| AC-37 | Version check | Logic `adoption_mismatch_disables_in_place_for_the_version` | Not run | `quayflow canary --live` |
| AC-38 | Sign-in environment retirement | Logic `fresh_environment_and_retire` | Not run | `quayflow add`; later switch to that account |
| AC-39 | Unknown live login | Logic `unknown_login_pauses_and_manual_switch_backs_it_up`; Smoke | Not run | `/login` to an unregistered account |
| AC-40 | Managed login enforcement | Logic `evaluates_sources`, `managed_login_and_health_exclude` | Not run (needs a managed machine) | Machine with `forceLoginOrgUUID` |
| AC-41 | Return home | Policy `return_home_when_preferred_has_room`, `return_home_waits_for_a_closing_week`, `a_closing_week_left_at_the_threshold_goes_home` | Not run | Set Preferred; wait for its reset |
| AC-42 | Mod/engine version mismatch | Logic `handshake_rejects_incompatible_protocol`; Smoke | Not run | Old Mod with new engine |
| AC-43 | Plan compatibility | Logic `model_not_found_after_switch_switches_back`, `plan_incompatibility_excludes` | Not run | Pro account + Opus-only model |

## Release conditions

| Condition | Status |
|---|---|
| All scenarios pass against a release build | Open |
| Real usage-limit failure observed end to end; Claude's own retry does not compete | Passed on Windows (2026-11-07): interactive Automatic recovery and Suggest with accept, and `real-headless.ps1` X1 to X5 (42/42, local build of v0.1.3 code), each with one switch and at most one retry; again on Windows on 2026-11-30 (X1 7/7, a real five-hour limit, local build `21c9889`). Not run on Linux or macOS |
| Claude's own usage-limit wait adopts a login switched during the wait | Open |
| Claude reads and writes correctly through lane links | Passed on local builds: Windows (2026-11-03), Linux and macOS (2026-11-08), Windows again (2026-11-30, local build `94c4dc7`), `real-lanes.ps1` 8/8 each; repeat on a release build |
| Crash reconciliation, version gating, dead-refresh-token handling built and passing | Built; logic passes (dead refresh token of an idle account also in Simulation); real runs open |
| Release artifacts hashed, attested, reproducible; installer and updater refuse a mismatch | Hashes and the reproducible double build in every release since v0.1.0 (Linux programs since v0.1.5, macOS programs since v0.1.6; latest v0.6.0); the installer and `quayflow update` (which runs the installer) refuse a hash mismatch. Attested from v0.1.5: on 2026-11-08 `gh attestation verify` passed for `quayflow.exe`, `quayflow-linux-x86_64` and `install.sh` of v0.1.5, with the release workflow as signer, the tag as source ref and `SOURCE_COMMIT` as source digest. For v0.1.6 the release workflow's verify job passed `gh attestation verify` for every asset, including both macOS programs (run 42494292540). For v0.5.0 (2026-11-30) the downloaded assets matched `SHA256SUMS`, `SOURCE_COMMIT` named the tagged commit, and `gh attestation verify` passed for all eight programs and installers; the same for v0.6.0 (2026-12-02, `SOURCE_COMMIT` `da8bc98`). v0.1.0 to v0.1.4 were built while the repository was private and are not attested |
| Disclaimer published | Done (README, installer, onboarding) |
| Managed-login override documented with its risk | Done (`docs/security.md`); override not implemented in this build |
