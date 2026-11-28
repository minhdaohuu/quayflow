---
summary: Saved logins, the vault, who refreshes which token, set-aside accounts, and keeping secrets out
sources: [crates/qf-vault/src/lib.rs, crates/qf-engine/src/core.rs, crates/qf-provider/src/lib.rs, docs/security.md]
updated: 2026-11-28
---

# Logins, the vault and refresh

Quayflow keeps a saved copy of each approved account's login in its **vault** and writes one into an
environment to switch. Security detail for users: [security notes](../../docs/security.md).

## Rules

- **Vault** ([qf-vault](../../crates/qf-vault/src/lib.rs)): DPAPI on Windows; owner-only files on Linux and macOS (`OwnerOnly`); `atomic_write` keeps file modes. On macOS Claude's own login is a Keychain item ([adapter](../components/adapter.md)).
- **The live login is Claude's to refresh.** The engine refreshes only an idle account's saved copy (`refresh_idle` in [core.rs](../../crates/qf-engine/src/core.rs)), under `cred_lock`, and skips it while any environment's login files hold the same refresh token, or when one of them cannot be read. Lock order: `observe_lock`, then `cred_lock`, then the engine lock.
- **Set aside.** A refresh the sign-in service refuses marks the account `RefreshRejected`: not a candidate until a sign-in through Quayflow (`quayflow reauth`, **Sign in again**). No other health value replaces it, and it survives a restart (0.5.0).
- **Renewal times** (0.5.0): `registeredAt`, `signedInAt`, `renewedAt` per account, shown in `quayflow status` and `/quay`. A sign-in's end is not known in advance, so there is no countdown.
- **Secrets** never reach logs, the journal, reports, the Mod or state views. Logs and the journal name accounts by id; labels are scrubbed. CLI output may show labels.

## See also

- [Switching](switching.md), [Claude Code facts](../facts/claude-code.md), [Engine component](../components/engine.md), [Core crates](../components/core.md)
