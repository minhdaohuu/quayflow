---
summary: Bug classes that tests and reviews missed, why they were missed, and the test that now catches each
sources: [CLAUDE.md, wiki/raw/reviews/2026-11-28-pre-0.5.0.md, wiki/raw/reviews/2026-12-02-pre-0.6.0.md, tests/e2e/sim-usage.ps1, crates/qf-policy/src/invariants.rs, crates/qf-engine/tests/engine.rs, installer/test-install.sh]
updated: 2026-12-02
---

# Lessons: what tests missed

The working rules in the root `CLAUDE.md` come from these. Add a lesson when a confirmed bug got
past the tests, with the kind of test that now catches it (the `review` skill, "Ingest into the wiki").

| Bug class | Example | Why it was missed | What catches it now |
|---|---|---|---|
| **A step tested once, not in a chain** | A chain of session reports kept an old usage window current (0.5.0) | The merge test merged once | Chained merges in `a_chain_of_session_readings_never_keeps_an_old_window_alive` |
| **A corner the generator never produces** | Margin 0 with a target exactly at the threshold looped (0.5.0) | No generated reading equalled a threshold; `check()` looked at one decision, not the next | Readings at thresholds in `invariants.rs`, and a rule that a move from below the trigger lands below it |
| **A host that is never briefly away** | A main-thread failure right after a teammate's recovery was not recovered: Claude Code re-initializes after a switch and the engine was out of reach (0.6.0) | The Mod's fake engine answered at once after every switch; the fake usage API gave weekly windows a 1-hour reset, so every week looked about to close | Mod tests 'a failure while the engine is out of reach right after a switch'; the fake API's 5-day weekly default |
| **A rule that calls the code it checks** | Two injected policy bugs (a past reset taken as a closing week; a closing week at 100% left out of the lead) passed all 30,000 generated situations (0.6.0 review) | `invariants.rs` computed its expected levels with `lead_level` and `headroom` | `lead`, `has_headroom` and `closing` in `invariants.rs` computed from the windows as documented; each injected bug now fails |
| **One caller where two arrive** | After a switch to the soonest account (no retry), a concurrent failure was retried on that exhausted account (0.6.0 review) | The test asked once | A second caller in `all_exhausted_switches_to_soonest_without_retry` |
| **A record that does not say what it is** | `quayflow last` reported an overloaded API as a usage limit (0.6.0 review) | The journal recorded every decision alike; the tests built only limit decisions | `notLimit` in `recovery.decision`; a `last` test with a not-a-limit decision |
| **A fake that always succeeds** | `install.sh` uninstall without a terminal (0.5.0) | The fake `quayflow` exited 0 for any `uninstall` | The fake asks on stdin like the real one |
| **A preview with its own rules** | The group editor's What if predicted switches the engine never makes (0.5.0) | The preview re-implemented policy partly | Tests for the cases where it differs; say "preview" and follow the engine |
| **Half an operation** | The disclosure approval saved additions and dropped removals (0.5.0) | The test drafted only additions | A test with additions and removals in one draft |
| **An error read as "not there"** | Earlier Keychain and file-system paths | Only success was tested | The rule that every outcome of `security`, `gh`, locks and files has a test (`qf-adapter/CLAUDE.md`), with faults in `fake-security.py`; some branches still lack one ([adapter](../components/adapter.md)) |
| **A race read as a flake** | An engine race, the first flake investigated (root `CLAUDE.md`) | Re-running instead of reading the log | "A flaky test is a bug until shown otherwise"; two-caller tests |
| **Executing a file just written** | ETXTBSY on Linux running the fake `security` (0.5.0) | Copy-then-exec races with other test threads | Run scripts through their interpreter |
| **A check that a later step makes true** | The first `sim-usage.ps1` check of recovery's pick by weekly score passed with the old pick (2026-11-30) | It waited for the live login to become the expected account; weekly balancing moved it there after recovery picked the wrong one | Check the decision's own result (`toLabel` of the recovery), and run the check once against the old code to see it fail |
| **A shell construct that exits dash** | `{ : </dev/tty; }` ends dash at once without a terminal | Tested only with a terminal | `notty` cases in `test-install.sh` under dash and bash |

## See also

- [CI and release](../components/ci-and-release.md), [Freshness](../concepts/freshness.md), [Policy](../components/policy.md)
