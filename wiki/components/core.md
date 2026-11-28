---
summary: qf-model, qf-vault and qf-provider - shared types and config, the vault, and the usage and profile API
sources: [crates/qf-model/src/lib.rs, crates/qf-model/src/config.rs, crates/qf-model/src/api.rs, crates/qf-vault/src/lib.rs, crates/qf-provider/src/lib.rs, crates/qf-engine/src/core.rs]
updated: 2026-11-28
---

# Core crates

## qf-model ([lib.rs](../../crates/qf-model/src/lib.rs), [config.rs](../../crates/qf-model/src/config.rs), [api.rs](../../crates/qf-model/src/api.rs))

Shared types: `Observation`, `Window`, `Account`, `Group`, `Config` and `Tuning` (defaults:
cooldown 300 s, pin 120 min, hard limit 99%, live freshness 300 s), the API v1 structs.

- **Compatibility.** A config.json from an earlier version must load: new fields have `serde(default)` and nothing uses `deny_unknown_fields`. At start, `load_config` (in [qf-engine core.rs](../../crates/qf-engine/src/core.rs)) clamps `cooldown_s` (at most 3600) and `pin_minutes` (5-1440) from a hand-edited file; any other invalid value fails `Config::validate` and the engine does not start. Modes are never changed.
- **API.** New fields are additive; the Mod's types in [index.d.ts](../../mod/quayflow/types/index.d.ts) must match `api.rs`.

## qf-vault ([lib.rs](../../crates/qf-vault/src/lib.rs))

Saved logins: DPAPI on Windows, owner-only files on Linux and macOS. See [Logins and refresh](../concepts/logins-and-refresh.md).

## qf-provider ([lib.rs](../../crates/qf-provider/src/lib.rs))

The usage and profile endpoints, the poll `Schedule` (backoff after a refusal, slow pace for an hour
after a 429, Retry-After capped by `backoffMaxS`), and the idle-token refresh call. Pacing for users:
[known limits](../../docs/known-limits.md#depends-on-undocumented-behavior).

## See also

- [Policy](policy.md), [Engine](engine.md), [Freshness](../concepts/freshness.md)
