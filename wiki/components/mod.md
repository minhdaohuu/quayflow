---
summary: The Mod - Claude Code plugin with the request hook, engine link, status line and the /quay pane
sources: [mod/CLAUDE.md, mod/quayflow/hooks/step.ts, mod/quayflow/hooks/pane.tsx, mod/quayflow/hooks/groupedit.tsx, mod/quayflow/tests/pane.test.tsx]
updated: 2026-12-01
---

# The Mod (`mod/quayflow`)

A Claude Code plugin in TypeScript. Rules: [mod/CLAUDE.md](../../mod/CLAUDE.md); test harness
notes in the root `CLAUDE.md` ("Mod notes").

## Map

- [step.ts](../../mod/quayflow/hooks/step.ts): the request hook and recovery ([Recovery](../concepts/recovery.md)).
- [engine.ts](../../mod/quayflow/hooks/engine.ts), [watcher.ts](../../mod/quayflow/hooks/watcher.ts): link and handshake with the engine, event long-poll, status line.
- [pane.tsx](../../mod/quayflow/hooks/pane.tsx), [groupedit.tsx](../../mod/quayflow/hooks/groupedit.tsx), [flows.tsx](../../mod/quayflow/hooks/flows.tsx), [review.tsx](../../mod/quayflow/hooks/review.tsx): the `/quay` pane; the group editor with its draft and **What if** ([Groups and modes](../concepts/groups-and-modes.md)).
- [ui.tsx](../../mod/quayflow/hooks/ui.tsx), [chart.ts](../../mod/quayflow/hooks/chart.ts): design kit and Raster graphics.

## Risks

- **Headless output is never changed** (`Q.headless` gates).
- State lives in `$.state` atoms per session; module variables reset on reload.
- Never spread an argument next to `$`.
- A preview (What if) must follow the engine's rules or say it is a preview; the 0.5.0 review found it predicting switches the engine never makes.
- A control must reach the request it describes. The switch review offered **Wait for idle** when accepting a suggestion, but `/v1/accept` has no idle wait, so the toggle did nothing (found by the docs review after 0.5.0; the toggle now shows only for a manual switch, and `pane.test.tsx` checks both reviews).
- Tests talk to a fake engine world that does not change its state after a POST, so "saved, then gone from the draft" is not exercised. The TypeScript type check is skipped in CI without Claude Code's declaration file.

- The request hook keeps the newest recovery (`recovery` atom) and the failures it could not report (`skipped` atom) in session state, so both survive a reload; see [Recovery](../concepts/recovery.md) ([decision 2026-12-01](../raw/decisions/2026-12-01-closing-week-and-post-switch-retry.md)).

## See also

- [Engine](engine.md), [CI and release](ci-and-release.md)
