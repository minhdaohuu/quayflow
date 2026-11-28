---
summary: qf-adapter - Claude's login files and macOS Keychain item, Claude's locks, lanes and processes
sources: [crates/qf-adapter/CLAUDE.md, crates/qf-adapter/src/login.rs, crates/qf-adapter/src/keychain.rs, crates/qf-adapter/src/lock.rs, crates/qf-adapter/tests-support/fake-security.py]
updated: 2026-11-28
---

# Adapter (`crates/qf-adapter`)

Everything that touches Claude's own files: reading and writing the login under Claude's locks,
the macOS Keychain item, lanes, the session registry, processes. A bug here can destroy or leak a
login. Rules: [qf-adapter/CLAUDE.md](../../crates/qf-adapter/CLAUDE.md).

## Map

- [login.rs](../../crates/qf-adapter/src/login.rs): swap and retire a login; `Store` for the Keychain on macOS. `PreWrite` (nothing changed) versus `PostWrite` (state changed or unknown).
- [keychain.rs](../../crates/qf-adapter/src/keychain.rs): runs `/usr/bin/security`; secrets go over stdin, never argv.
- [lock.rs](../../crates/qf-adapter/src/lock.rs): Claude's lock protocol, in Claude's order ([Claude Code facts](../facts/claude-code.md)).
- `env.rs`, `lanes.rs`, `process.rs`, `sessions.rs`, `policy.rs`: environments, lanes, running Claude processes, managed-login policy.

## Testing

The Keychain is exercised with a fake `security` ([fake-security.py](../../crates/qf-adapter/tests-support/fake-security.py))
with faults (`write fail`, `write silent`, timeouts). Since 0.5.0 the fake runs through `python3`
(an executed copy hit ETXTBSY on Linux). On a Mac with a real login, run tests with `QUAYFLOW_KEYCHAIN=off`.

## Open (low, [0.5.0 review](../raw/reviews/2026-11-28-pre-0.5.0-low-findings.md#adapter))

An unchecked Keychain rollback can be reported as `PreWrite`; some fault branches have no test; a
failed stdin write leaves the child unwaited.

## See also

- [Switching](../concepts/switching.md), [Logins and refresh](../concepts/logins-and-refresh.md), [Engine](engine.md)
