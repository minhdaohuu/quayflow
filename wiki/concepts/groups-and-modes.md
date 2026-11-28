---
summary: Groups are data approvals - members, Suggest/Manual/Automatic, approvals, mixed identities, home and ranks
sources: [crates/qf-model/src/config.rs, crates/qf-policy/src/lib.rs, crates/qf-engine/src/accounts.rs, mod/quayflow/hooks/groupedit.tsx, docs/user-guide.md]
updated: 2026-11-28
---

# Groups and modes

A **group** says which accounts may carry which sessions' data. Putting an account in a group is a
data approval, so the rules below are about consent, not convenience. For users:
[Groups are data approvals](../../docs/user-guide.md#groups-are-data-approvals) and [Modes](../../docs/user-guide.md#modes).

## Rules

- **Modes:** Suggest (tell the person), Manual (nothing moves by itself), Automatic (switch). The strictest mode among an environment's running sessions applies.
- **Approval for Automatic.** A new configuration's Default group starts in Automatic, approved (the welcome screen says so). Any other group needs a one-time explicit approval. An existing configuration's modes are never changed by an upgrade.
- **Mixed identities** (an organization with personal accounts, or several organizations: `mixed_identities` in [config.rs](../../crates/qf-model/src/config.rs)) need the disclosure. The engine decides when (`acceptDisclosure: false` first); the approval names exactly the accounts the group will hold after the change, and saves that whole change (0.5.0 fix: removals were dropped, [review](../raw/reviews/2026-11-28-pre-0.5.0.md)).
- **Home (Preferred) and ranks.** Return home needs every governing group to name the same home (`effective_home`); weekly balancing is off when any of them has one. So with different homes, neither runs. Ranks (Normal, Backup) break close choices only.
- **Switch point:** threshold and margin per group; presets Early 75/10, Balanced 85/10, Late 95/5. Config accepts threshold 100 and margin 0: keep those corners in tests.
- **Group editor** ([groupedit.tsx](../../mod/quayflow/hooks/groupedit.tsx)): edits are a draft in `$.state`; **Save** applies them in order (members, tuning, home, ranks, mode) and stops at the first refusal; **What if** previews with current usage but the engine decides.

## See also

- [Switching](switching.md), [Weekly balancing](weekly-balancing.md), [Mod component](../components/mod.md), [Policy component](../components/policy.md)
