// Session context shared by the hooks module's files, and the `$.state` atoms
// the pane draws from. Module variables start over on a reload (register and
// session.start run again); the atoms survive it.
import { atom, read, update } from 'claude-code'
import type { EngineInterface } from 'claude-code'

import type { QuayCacheEntry, QuayDisclosure, QuayFlash, QuayForm, QuayLink, QuayRecovery, QuayReport, QuaySignin, QuaySkipped, QuayView, SigninStatus, StateView } from '../types'

export const MOD_VERSION = '0.6.0'
export const PROTOCOL = 1
export const PANE_ID = 'quay'

export type Conn = { port: number; token: string; pid?: number; protocol?: number; version?: string }

/** Per-session facts and the engine link, owned by this module instance. */
export const Q = {
  sessionId: '',
  cwd: '',
  /** The running Claude Code version (`$.session.version()`), sent in the handshake. */
  claudeVersion: '',
  /** `claude -p` / SDK: no pane, prompt, toast, status or log line from Quayflow. */
  headless: true,
  started: false,
  conn: undefined as Conn | undefined,
  link: { on: false, reason: 'connecting' } as QuayLink,
  /** Settles once the first handshake (and engine start, if any) has an outcome. */
  ready: Promise.resolve() as Promise<void>,
  /** The session's first start attempt has been made (its first handshake retries quickly). */
  startAttempted: false,
  lastLinkTry: 0,
  /** When this module last ran `quayflow start`: a request starts a stopped engine at most once a minute. */
  lastStartTry: 0,
  /** `quayflow start` runs under way from this module: a request joins one instead of waiting it out. */
  starting: 0,
  /** The last start this module ran was refused (no consent, stopped by the person): no request starts again until a handshake succeeds. */
  startRefused: '' as '' | 'no_consent' | 'stopped_by_user',
  /** The session whose first request has passed the gate (waits for an engine that is starting). */
  gatedSession: '',
  /** Ticket of the newest `establish` attempt; each attempt takes the next one. */
  linkTicket: 0,
  /** The newest ticket handed out when the link last turned on. */
  linkOnTicket: 0,
  /** `establish` attempts still running: a pane showing "connecting" with none starts one. */
  linkAttempts: 0,
  state: undefined as StateView | undefined,
  seq: 0,
  requestCounter: 0,
  /** When this session (or this module instance, after a reload) started: older engine events are history. */
  startedAt: 0,
  /** True once the terminal drew the prompt hint: the everyday status goes in its tail. */
  footer: false,
  /** Repaints the status through a long-lived session handle (set by the watcher and session
   * start); a draw's own handle stops working once the draw returns. */
  repaint: undefined as (() => void) | undefined,
  /** The text this session adds after the prompt hint (the everyday status line); null until
   * this module instance wrote it, as an earlier instance's text may still be in session state. */
  hint: null as string | null | undefined,
  /** The terminal's width as the last `/quay` saw it; the status line is budgeted to it. */
  columns: undefined as number | undefined,
  /** The `statusLine` option is `warnings`: only a line that needs the person is drawn. */
  warningsOnly: false,
  /** The `statusLineUsage` option: whether the status line shows usage figures. */
  usageDisplay: 'auto' as UsageDisplay,
  /** The model of this session's last main-thread request, for the per-model weekly window. */
  model: undefined as string | undefined,
  /** Copies of the `recovery` and `skipped` atoms, for a host where session state is not available. */
  recovery: null as QuayRecovery | null,
  skipped: [] as QuaySkipped[],
  /** The session whose skipped failures (an earlier module instance's too) were looked for once the link was on. */
  skippedChecked: '',
}

/** `auto`: hide the usage % when Claude Code's own status line already shows the limits. */
export type UsageDisplay = 'auto' | 'show' | 'hide'

const linkAtom = atom({ plugin: 'quayflow', key: 'link' } as const, { on: false, reason: 'connecting' })
const snapshotAtom = atom({ plugin: 'quayflow', key: 'snapshot' } as const, null, { shape: 'state-v1' })
const viewAtom = atom({ plugin: 'quayflow', key: 'view' } as const, { tab: 'overview' })
const formAtom = atom({ plugin: 'quayflow', key: 'form' } as const, {})
const flashAtom = atom({ plugin: 'quayflow', key: 'flash' } as const, null)
const signinAtom = atom({ plugin: 'quayflow', key: 'signin' } as const, null)
const disclosureAtom = atom({ plugin: 'quayflow', key: 'disclosure' } as const, null)
const reportAtom = atom({ plugin: 'quayflow', key: 'report' } as const, null)
const announcedAtom = atom({ plugin: 'quayflow', key: 'announced' } as const, [])
const cacheAtom = atom({ plugin: 'quayflow', key: 'cache' } as const, {})
/** The everyday status line drawn after the prompt hint. Only the PromptHint hook reads it, so
 * a write redraws the hint line alone (never the pane, whose pending reads it would cancel). */
const hintAtom = atom({ plugin: 'quayflow', key: 'hint' } as const, null)
/** The newest recovery answered for this session; in session state, so it outlives a reload of this module. */
const recoveryAtom = atom({ plugin: 'quayflow', key: 'recovery' } as const, null)
const skippedAtom = atom({ plugin: 'quayflow', key: 'skipped' } as const, [])

/** At most this many skipped failures wait for the link (the oldest are dropped). */
const MAX_SKIPPED = 10

export async function rememberRecovery($: EngineInterface, r: QuayRecovery): Promise<void> {
  Q.recovery = r
  await update($, recoveryAtom, () => r).catch(() => {})
}

/** The newest recovery answered for this session, by this module instance or an earlier one. */
export async function lastRecovery($: EngineInterface): Promise<QuayRecovery | null> {
  const saved = await read($, recoveryAtom).catch(() => null)
  // The module's copy (shared by every session it serves) counts only for the session it was for.
  const mine = Q.recovery?.sessionId === Q.sessionId ? Q.recovery : null
  if (!saved) return mine
  if (!mine) return saved
  return mine.at >= saved.at ? mine : saved
}

export async function queueSkipped($: EngineInterface, s: QuaySkipped): Promise<void> {
  Q.skipped = [...Q.skipped, s].slice(-MAX_SKIPPED)
  await update($, skippedAtom, list => [...list, s].slice(-MAX_SKIPPED)).catch(() => {})
}

/** Takes the skipped failures waiting for the link (each is handed out once). */
export async function takeSkipped($: EngineInterface): Promise<QuaySkipped[]> {
  // Read and cleared in one update: a failure queued meanwhile is in the list taken or stays.
  let saved: QuaySkipped[] = []
  await update($, skippedAtom, list => {
    saved = list
    return []
  }).catch(() => {})
  const mine = Q.skipped
  Q.skipped = []
  // Session state holds an earlier module instance's failures; this module's own list holds
  // those queued under an earlier session id (before a /clear or a resume) or when session
  // state failed. Both, each failure once.
  const seen = new Set(saved.map(skippedKey))
  return [...saved, ...mine.filter(s => !seen.has(skippedKey(s)))]
}

function skippedKey(s: QuaySkipped): string {
  return `${s.sessionId}:${s.failedAt}:${s.agentId ?? ''}:${s.reason}`
}

/** A request id for a mutating call: a repeat returns the first response (tech-spec §6). */
export function requestId(): string {
  Q.requestCounter += 1
  return `${Q.sessionId || 'mod'}-${Date.now().toString(36)}-${Q.requestCounter}`
}

// ---- UI gates: every UI call goes through these, and none reaches a headless run.

export function uiStatus($: EngineInterface, text: string | undefined): void {
  if (Q.headless) return
  try {
    $.ui.status(text)
  } catch {}
}

export function uiLog($: EngineInterface, text: string): void {
  if (Q.headless) return
  try {
    $.ui.log(text)
  } catch {}
}

export function uiToast($: EngineInterface, text: string): void {
  if (Q.headless) return
  try {
    $.ui.toast(text)
  } catch {}
}

/** The link the pane last drew (it survives a reload of this module; `Q.link` does not). */
export async function shownLink($: EngineInterface): Promise<QuayLink | undefined> {
  if (Q.headless) return undefined
  return read($, linkAtom).catch(() => undefined)
}

export async function setLink($: EngineInterface, link: QuayLink): Promise<void> {
  Q.link = link
  if (Q.headless) return
  await update($, linkAtom, () => link).catch(() => {})
}

export async function setHintText($: EngineInterface, text: string | null): Promise<void> {
  if (Q.headless) return
  await update($, hintAtom, () => text).catch(() => {})
}

export async function readHintText($: EngineInterface): Promise<string | null> {
  return read($, hintAtom).catch(() => null)
}

export async function setSnapshot($: EngineInterface, s: StateView | null): Promise<void> {
  if (Q.headless) return
  await update($, snapshotAtom, () => s).catch(() => {})
}

export async function setView($: EngineInterface, view: QuayView): Promise<void> {
  await update($, viewAtom, () => view).catch(() => {})
}

export async function flash($: EngineInterface, tone: QuayFlash['tone'], text: string): Promise<void> {
  const at = Date.now()
  await update($, flashAtom, () => ({ tone, text, at })).catch(() => {})
}

// The atoms are only touched here: a module's state reads and writes name
// their atoms in the file that defines them.

export async function clearFlash($: EngineInterface): Promise<void> {
  await update($, flashAtom, () => null).catch(() => {})
}

export async function setFormValue($: EngineInterface, key: string, value: string): Promise<void> {
  await update($, formAtom, f => ({ ...f, [key]: value })).catch(() => {})
}

export async function clearFormKeys($: EngineInterface, keys: string[]): Promise<void> {
  await update($, formAtom, f => {
    const next = { ...f }
    for (const k of keys) delete next[k]
    return next
  }).catch(() => {})
}

export async function setSignin($: EngineInterface, value: QuaySignin | null): Promise<void> {
  await update($, signinAtom, () => value).catch(() => {})
}

export async function patchSigninStatus($: EngineInterface, status: SigninStatus): Promise<void> {
  await update($, signinAtom, cur => (cur && cur.status.id === status.id ? { ...cur, status } : cur)).catch(() => {})
}

export async function setDisclosure($: EngineInterface, value: QuayDisclosure | null): Promise<void> {
  await update($, disclosureAtom, () => value).catch(() => {})
}

export async function setReport($: EngineInterface, value: QuayReport | null): Promise<void> {
  await update($, reportAtom, () => value).catch(() => {})
}

/** Stores an engine read for a review screen in its slot (one entry per slot). */
export async function setCacheEntry($: EngineInterface, slot: string, entry: QuayCacheEntry | null): Promise<void> {
  await update($, cacheAtom, c => {
    const next = { ...c }
    if (entry) next[slot] = entry
    else delete next[slot]
    return next
  }).catch(() => {})
}

/** Marks ids as already announced (no transcript line for them). */
export async function seedAnnounced($: EngineInterface, ids: string[]): Promise<void> {
  await update($, announcedAtom, list => [...new Set([...list, ...ids])].slice(-1000)).catch(() => {})
}

/** Of `ids`, those not announced yet (suggestions, notices, engine events by sequence); they are marked announced as they are returned. */
export async function takeUnannounced($: EngineInterface, ids: string[]): Promise<string[]> {
  const seen = new Set(await read($, announcedAtom).catch(() => [] as string[]))
  const fresh = ids.filter(id => !seen.has(id))
  if (fresh.length) await update($, announcedAtom, list => [...list, ...fresh].slice(-1000)).catch(() => {})
  return fresh
}

export type PaneState = {
  link: QuayLink
  s: StateView | null
  view: QuayView
  form: QuayForm
  flash: QuayFlash | null
  signin: QuaySignin | null
  disclosure: QuayDisclosure | null
  report: QuayReport | null
  cache: Record<string, QuayCacheEntry>
}

/** Every value the pane draws from; read while drawing, so a write redraws it. */
export async function readPaneState($: EngineInterface): Promise<PaneState> {
  return {
    link: await read($, linkAtom),
    s: await read($, snapshotAtom),
    view: await read($, viewAtom),
    form: await read($, formAtom),
    flash: await read($, flashAtom),
    signin: await read($, signinAtom),
    disclosure: await read($, disclosureAtom),
    report: await read($, reportAtom),
    cache: await read($, cacheAtom),
  }
}

/** Resolves after `ms` on the session clock (a `$` timer: free of the hook budget). */
export function pause($: EngineInterface, ms: number): Promise<void> {
  return new Promise(resolve => {
    try {
      $.clock.after(ms, () => resolve())
    } catch {
      resolve()
    }
  })
}

export function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err)
}
