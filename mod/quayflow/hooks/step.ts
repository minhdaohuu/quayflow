// The request hook (T41, FR-13, FR-15): report every request, verify adoption
// when the engine asks, and on a failed request ask the engine to recover and
// retry the same request at most once. Never prints in a headless run; every
// failure of the Mod's own calls leaves Claude's result standing.
import type { EngineInterface, StreamNext, TurnStepChunk, TurnStepInput, TurnStepResult } from 'claude-code'

import type { FailureShape, QuaySkipReason, RecoverRequest, RecoverResponse, SessionRateLimitWire, StepReport, StepResponse } from '../types'
import { Q, errorText, lastRecovery, pause, queueSkipped, rememberRecovery, takeSkipped, uiLog } from './context'
import { EngineError, call, clockNow, dataPath, ensureLink, establish, layout, markUnreachable, startable, waitReady, withTimeout } from './engine'
import { liveAccountHash } from './identity'

type StepEvent = Pick<TurnStepInput, 'turnId' | 'index' | 'model' | 'agentId'>

/** Request keys already given their one recovery attempt (per process). */
const recovered = new Set<string>()

export function requestKey(e: StepEvent): string {
  return `${e.turnId}:${e.index}:${e.agentId ?? 'main'}`
}

/** No response arrived: no stop reason, no text, no tool call, and not cancelled (FR-15). */
export function isFailedRequest(r: TurnStepResult | undefined, aborted: boolean): boolean {
  return !!r && !aborted && r.stopReason === null && r.answer === '' && r.toolUses.length === 0
}

/**
 * The error class the engine acts on, read from any string in the result:
 * `model_not_found` (a missing model) or `auth` (401, authentication_error,
 * an OAuth token or /login message); else undefined. Only the class leaves.
 */
export function errorKindOf(r: unknown): string | undefined {
  const strings: string[] = []
  const walk = (v: unknown, depth: number): void => {
    if (depth > 6 || strings.length > 200) return
    if (typeof v === 'string') strings.push(v)
    else if (Array.isArray(v)) v.forEach(x => walk(x, depth + 1))
    else if (v && typeof v === 'object') Object.values(v as Record<string, unknown>).forEach(x => walk(x, depth + 1))
  }
  walk(r, 0)
  const hit =
    strings.some(s => /model_not_found/i.test(s)) ||
    (strings.some(s => /not_found_error/i.test(s)) && strings.some(s => /model/i.test(s)))
  if (hit) return 'model_not_found'
  const auth = strings.some(s => /\b401\b|authentication_error|OAuth token|\/login\b/i.test(s))
  return auth ? 'auth' : undefined
}

/** The session's own rate-limit readings (free: no breakdown is computed). */
async function rateLimits($: EngineInterface): Promise<SessionRateLimitWire[]> {
  try {
    const u = await $.session.usage()
    return u.rateLimits.map(r => ({ kind: r.kind, percentUsed: r.percentUsed, resetsAt: r.resetsAt ?? null }))
  } catch {
    return []
  }
}

/**
 * Test hook, off unless `QUAYFLOW_SIM_LIMIT=1` is set for the Claude process:
 * `simulate-limit.json` in the data folder, `{"atStep": n}`, answers the
 * first main-agent request with index >= n as failed, without sending it, once.
 * The file is taken by an atomic rename, so of several sessions only one fires.
 */
async function takeSimulatedLimit($: EngineInterface, e: StepEvent): Promise<boolean> {
  if (e.agentId) return false
  if ((await $.env.get('QUAYFLOW_SIM_LIMIT').catch(() => undefined)) !== '1') return false
  let file: string
  try {
    file = await dataPath($, 'simulate-limit.json')
  } catch {
    return false
  }
  let sim: { atStep?: unknown }
  try {
    sim = JSON.parse(await $.fs.read(file)) as { atStep?: unknown }
  } catch {
    return false
  }
  if (typeof sim.atStep !== 'number' || e.index < sim.atStep) return false
  // The plugin file API has no rename: `move` (MoveFileEx) or `mv` (rename) succeeds for
  // exactly one taker.
  const taken = `${file}.${Q.sessionId.replace(/[^0-9A-Za-z-]/g, '')}-${e.index}.taken`
  const windows = (await layout($)).sep === '\\'
  const cmd = windows ? (await $.env.get('ComSpec').catch(() => undefined)) || 'cmd.exe' : ''
  const move = windows ? [cmd, '/d', '/c', 'move', '/y', file, taken] : ['mv', file, taken]
  const moved = await $.process.run(move, { timeoutMs: 5_000 }).catch(() => undefined)
  if (moved?.exitCode !== 0) return false
  const del = windows ? [cmd, '/d', '/c', 'del', '/q', taken] : ['rm', '-f', taken]
  await $.process.run(del, { timeoutMs: 5_000 }).catch(() => undefined)
  return true
}

function emptyResult(e: StepEvent): TurnStepResult {
  return { turnId: e.turnId, index: e.index, answer: '', toolUses: [], stopReason: null, usage: null }
}

/** POST /v1/step, then /v1/adoption when the engine asks for verification. */
async function report($: EngineInterface, e: StepEvent, result: TurnStepResult, ok: boolean, limits: SessionRateLimitWire[], startedAt: number): Promise<void> {
  const body: StepReport = {
    sessionId: Q.sessionId,
    turnId: e.turnId,
    index: e.index,
    agentId: e.agentId ?? null,
    ok,
    stopReason: result.stopReason,
    model: e.model,
    rateLimits: limits,
    startedAt,
  }
  let res: StepResponse
  try {
    res = await call<StepResponse>($, 'POST', '/v1/step', body, { timeoutMs: 3_000 })
  } catch (err) {
    if ((err as { code?: string }).code === 'unreachable') await markUnreachable($)
    return
  }
  if (!res.verify) return
  let account: string | undefined
  try {
    account = await liveAccountHash($)
  } catch {
    account = undefined
  }
  await call($, 'POST', '/v1/adoption', { sessionId: Q.sessionId, account: account ?? null, transition: res.transition ?? null, startedAt }, { timeoutMs: 3_000 }).catch(() => {})
}

/** Whether the engine took it. */
async function postFailure($: EngineInterface, e: StepEvent, result: TurnStepResult, limits: SessionRateLimitWire[], simulated: boolean, errorKind: string | undefined): Promise<boolean> {
  // Field names and counts only: no text, tool input or response content.
  const shape: FailureShape = {
    sessionId: Q.sessionId,
    model: e.model,
    stopReason: result.stopReason,
    answerEmpty: result.answer === '',
    toolUses: result.toolUses.length,
    hasUsage: result.usage !== null,
    errorKind,
    fields: Object.keys(result).sort(),
    rateLimits: limits,
    simulated,
    agentId: e.agentId ?? null,
  }
  return call($, 'POST', '/v1/failure', shape, { timeoutMs: 3_000 }).then(
    () => true,
    () => false,
  )
}

/** The engine's answer; `unreachable` when the request never reached it (refused, no engine). */
async function askRecover($: EngineInterface, e: StepEvent, limits: SessionRateLimitWire[], simulated: boolean, errorKind: string | undefined): Promise<RecoverResponse | 'unreachable' | undefined> {
  const body: RecoverRequest = {
    sessionId: Q.sessionId,
    turnId: e.turnId,
    index: e.index,
    agentId: e.agentId ?? null,
    model: e.model,
    simulated,
    rateLimits: limits,
    errorKind,
    requestId: `${Q.sessionId}:${requestKey(e)}`,
  }
  try {
    // The engine may switch under Claude's locks (bounded per lock); still bounded here.
    return await call<RecoverResponse>($, 'POST', '/v1/recover', body, { timeoutMs: 60_000 })
  } catch (err) {
    // An HTTP error or a timeout reached the engine, which may have decided: never shared here.
    return err instanceof EngineError && err.code === 'unreachable' ? 'unreachable' : undefined
  }
}

/** How long a session's first request may wait for an engine that is starting. */
export const FIRST_REQUEST_WAIT_MS = 10_000

/** Resolves when `signal` aborts (never rejects): a wait raced against it ends with the request. */
function aborted(signal: AbortSignal): Promise<void> {
  return new Promise(resolve => {
    if (signal.aborted) return resolve()
    signal.addEventListener('abort', () => resolve(), { once: true })
  })
}

/**
 * Before a session's first request: when the engine is not running or still starting,
 * start it or join the start, then wait for its first round, so a proactive switch away
 * from an account at its limit happens before the request is sent. At most 10 s in all,
 * only while a start can help (never after `quayflow stop` or without consent), and none
 * at all when the engine is up and ready. Only the hook's own `$` calls wait (budget).
 */
async function firstRequestGate($: EngineInterface, signal: AbortSignal): Promise<void> {
  const until = Date.now() + FIRST_REQUEST_WAIT_MS
  const gate = (async () => {
    if (!Q.link.on) await ensureLink($, FIRST_REQUEST_WAIT_MS)
    const left = until - Date.now()
    if (Q.link.on && left >= 1_000) await waitReady($, left)
  })().catch(() => {})
  await Promise.race([gate, aborted(signal)])
}

/**
 * How long after a recovery a failed request that started before it may share it without the
 * engine (the engine's own `concurrentWindowS` default).
 */
export const SHARE_WINDOW_MS = 30_000
/** How long a failed request waits for a lost engine link, trying again every `RECONNECT_PAUSE_MS`. */
export const RECONNECT_MS = 35_000
const RECONNECT_PAUSE_MS = 2_000
/** Time kept to ask the engine before its share window ends (the answer itself takes a moment). */
const ASK_MARGIN_MS = 5_000

/**
 * Brings the link back for a failed request (maybe a usage limit): `ensureLink`, as for any
 * failed request (a start when one is due, up to 35 s). Right after a recovery in this session,
 * Claude Code re-initializes for the new account and the engine may be out of reach for a while,
 * so then it keeps trying, a handshake every 2 s, until `ASK_MARGIN_MS` before the engine's share
 * window for that recovery ends (25 s after it by default), `RECONNECT_MS` or a cancellation: one
 * attempt and give up would lose the concurrent failure's retry. Only while a start or a handshake
 * can help (never after `quayflow stop`, without consent or with an incompatible engine).
 */
async function reconnect($: EngineInterface, signal: AbortSignal): Promise<boolean> {
  const r = await lastRecovery($)
  const recent = !!r && Date.now() - r.at <= r.windowMs
  // The engine shares a recovery for `concurrentWindowS` after its switch, counted when it is
  // asked: after one, stop in time to ask it within that window, else share locally
  // (`shareLocally`). The time left is taken once and measured on the session clock.
  const budget = r && recent ? Math.max(0, Math.min(RECONNECT_MS, r.at + r.windowMs - ASK_MARGIN_MS - Date.now())) : RECONNECT_MS
  const until = (await clockNow($)) + budget
  const left = async () => until - (await clockNow($))
  await Promise.race([ensureLink($, budget).catch(() => false), aborted(signal)])
  if (!recent) return Q.link.on
  for (;;) {
    if (Q.link.on) return true
    if (signal.aborted || !startable() || (await left()) <= 0) return false
    const wait = Math.min(RECONNECT_PAUSE_MS, await left())
    if (wait > 0) await Promise.race([pause($, wait), aborted(signal)])
    if (signal.aborted || (await left()) <= 0) return Q.link.on
    // `ensureLink` makes no attempt while a start is not due and a handshake was just tried
    // (by the watcher, say): a handshake of this request's own.
    const ms = Math.min(await left(), 5_000)
    await Promise.race([withTimeout($, establish($, { allowStart: false }), ms, 'reconnect').catch(() => {}), aborted(signal)])
  }
}

/**
 * A failed request the engine could not be asked about, retried on the switch already made
 * for a concurrent failure: the engine's own rule (`share` in recovery.rs), kept here for when
 * the engine is out of reach. The request started before that recovery was asked, so it ran on
 * the account whose usage limit the engine had just confirmed, and it failed within
 * the window the engine gave (`shareWindowS`, else `SHARE_WINDOW_MS`) of the answer, and the session
 * still reads a window at its limit. No switch is made here, and the retry is still the only one.
 */
async function shareLocally($: EngineInterface, startedAt: number, errorKind: string | undefined, limits: SessionRateLimitWire[]): Promise<RecoverResponse | undefined> {
  // Another kind of failure (a missing model, a refused login) is not a usage limit, and neither
  // is one the session's own readings do not show at the limit (an overloaded API, a network
  // error): the engine confirms the same way before it shares (`confirm_limit`).
  if (errorKind || !atLimit(limits)) return undefined
  const r = await lastRecovery($)
  // `sentAt` was taken before the recovery was asked, and the switch is written after that: a
  // request that started at or before it ran on the previous account. It may have failed just
  // before that recovery was asked (both at the same limit) or after it. The window is counted
  // now, as the engine counts it when asked.
  if (!r || startedAt > r.sentAt || Date.now() - r.at > r.windowMs) return undefined
  return {
    retry: true,
    switched: false,
    to: r.to,
    toLabel: r.toLabel,
    transition: r.transition,
    why: 'already switched for a concurrent failure, and the engine could not be reached; retrying on the new account',
  }
}

/** Keeps a failure the engine did not hear about; it is posted once the link is back. */
async function skip($: EngineInterface, e: StepEvent, reason: QuaySkipReason, failedAt: number, limits: SessionRateLimitWire[]): Promise<void> {
  await queueSkipped($, { sessionId: Q.sessionId, failedAt, reason, model: e.model, agentId: e.agentId ?? null, rateLimits: limits }).catch(() => {})
}

/** Whether the session's own readings show a window at its limit. */
function atLimit(limits: SessionRateLimitWire[]): boolean {
  return limits.some(l => typeof l.percentUsed === 'number' && l.percentUsed >= 100)
}

/**
 * Whether a failure may be a usage limit: the readings show one, or there are none (the engine
 * confirms from its own reading then), and it is not another known kind (sign-in, missing model).
 */
function mayBeLimit(limits: SessionRateLimitWire[], errorKind: string | undefined): boolean {
  return !errorKind && (atLimit(limits) || !limits.some(l => typeof l.percentUsed === 'number'))
}

/** A cancelled request that had failed at a usage limit (a plain cancellation is not noted). */
async function noteAborted($: EngineInterface, e: StepEvent, failedAt: number): Promise<void> {
  const limits = await rateLimits($)
  if (atLimit(limits)) await skip($, e, 'aborted', failedAt, limits)
}

/** Posts the failures the engine did not hear about when they happened (link on). */
async function flushSkipped($: EngineInterface): Promise<void> {
  const list = await takeSkipped($).catch(() => [])
  for (const s of list) {
    const shape: FailureShape = {
      sessionId: s.sessionId || Q.sessionId,
      model: s.model,
      stopReason: null,
      answerEmpty: true,
      toolUses: 0,
      hasUsage: false,
      fields: [],
      rateLimits: s.rateLimits,
      simulated: false,
      agentId: s.agentId,
      skipped: s.reason,
      failedAt: s.failedAt,
    }
    // One the engine did not take (the link dropped again) is kept for the next time.
    const posted = await call($, 'POST', '/v1/failure', shape, { timeoutMs: 3_000 }).then(
      () => true,
      () => false,
    )
    if (!posted) await queueSkipped($, s).catch(() => {})
  }
}

/** The `turn.step` hook body. */
export async function* onStep($: EngineInterface, e: TurnStepInput, next: StreamNext<'turn.step'>): AsyncGenerator<TurnStepChunk, TurnStepResult> {
  if (!e.agentId && e.model) Q.model = e.model
  if (!e.agentId && Q.gatedSession !== Q.sessionId) {
    Q.gatedSession = Q.sessionId
    await firstRequestGate($, next.signal)
  }
  const simulated = Q.link.on ? await takeSimulatedLimit($, e).catch(() => false) : false
  // Taken before the request: a request already in flight when a switch is written finishes on
  // the previous account by design, so the engine must not read it as adoption evidence.
  let startedAt = Date.now()
  let result: TurnStepResult = simulated ? emptyResult(e) : yield* next(e)
  const failedAt = Date.now()
  const failed = isFailedRequest(result, false)
  // A cancelled request is never recovered or retried. One that failed at a usage limit (as the
  // session sees it) before it was cancelled is noted, so the engine's log shows it.
  if (next.signal.aborted) {
    if (failed) await noteAborted($, e, failedAt)
    return result
  }
  if (!Q.link.on) {
    if (failed) {
      // Waits for the engine end when the person cancels: a cancelled request is never
      // recovered (no switch for it either), even while its hook is still waiting for the engine.
      await reconnect($, next.signal)
    } else {
      void ensureLink($, 30_000).catch(() => false)
      return result
    }
  }
  const limits = await rateLimits($)
  const errorKind = failed ? errorKindOf(result) : undefined
  if (Q.link.on && !next.signal.aborted) {
    await report($, e, result, !failed, limits, startedAt).catch(() => {})
    // The report is often what finds an engine gone (it crashed since the last request): a
    // failed request starts it again and waits for it, as when the link was already off;
    // after a request that succeeded it starts in the background, for the next request.
    if (!Q.link.on) {
      if (failed) await reconnect($, next.signal)
      else void ensureLink($, 30_000).catch(() => false)
    }
  }
  if (Q.link.on && (Q.skipped.length || Q.skippedChecked !== Q.sessionId)) {
    Q.skippedChecked = Q.sessionId
    void flushSkipped($).catch(() => {})
  }
  if (!failed) return result
  if (next.signal.aborted) {
    await noteAborted($, e, failedAt)
    return result
  }

  const key = requestKey(e)
  if (recovered.has(key)) return result
  let rec: RecoverResponse | undefined
  if (Q.link.on) {
    const posted = await postFailure($, e, result, limits, simulated, errorKind)
    if (next.signal.aborted) return result
    recovered.add(key)
    const sentAt = Date.now()
    const answer = await askRecover($, e, limits, simulated, errorKind)
    rec = answer === 'unreachable' ? undefined : answer
    // Only a switch this request's recovery made: a shared answer keeps the original switch's
    // time, so a request that started after that switch is never taken for one before it.
    if (rec?.retry && rec.switched && rec.to) {
      const windowMs = (rec.shareWindowS ?? SHARE_WINDOW_MS / 1000) * 1000
      await rememberRecovery($, { sessionId: Q.sessionId, sentAt, at: Date.now(), to: rec.to, toLabel: rec.toLabel ?? null, transition: rec.transition ?? null, windowMs })
    }
    // The engine was out of reach for the failure and for the recovery (Claude Code
    // re-initializing): it heard of neither, so a switch already made is shared here, as when
    // the link was off, and the failure is posted later. When the failure reached it, the
    // recovery may have too (a connection lost after sending it): the engine decided, nothing
    // is retried here.
    if (answer === 'unreachable' && !posted) {
      rec = await shareLocally($, startedAt, errorKind, limits)
      // Kept for the engine only when it may be a usage limit: another failure is none of
      // Quayflow's business.
      if (rec || mayBeLimit(limits, errorKind)) await skip($, e, rec ? 'retried_locally' : 'link_off', failedAt, limits)
    }
  } else {
    // Quayflow is off on purpose (stopped, no consent, an incompatible engine): nothing to do.
    if (!startable()) return result
    // The engine cannot be reached: only a switch already made for a concurrent failure is shared.
    rec = await shareLocally($, startedAt, errorKind, limits)
    if (rec || mayBeLimit(limits, errorKind)) await skip($, e, rec ? 'retried_locally' : 'link_off', failedAt, limits)
    if (!rec) {
      // Said only for a usage limit: another failure is none of Quayflow's business.
      if (atLimit(limits)) uiLog($, "Quayflow: the request ended at a usage limit while the engine could not be reached; Claude's own result stands.")
      return result
    }
    recovered.add(key)
  }
  if (!rec) return result
  if (!rec.retry) {
    uiLog($, rec.switched
      ? `Quayflow: switched to "${rec.toLabel ?? rec.to ?? '?'}" without a retry (${rec.why}). Claude's own result stands.`
      : `Quayflow: the request ended without a response; not switching (${rec.why}). Claude's own result stands.`)
    return result
  }
  if (next.signal.aborted) return result
  const to = rec.toLabel ?? rec.to ?? 'the account already switched to'
  uiLog($, `Quayflow: ${rec.switched ? `switched to "${to}"` : `using "${to}"`} (${rec.why}); retrying the same request once.`)
  try {
    startedAt = Date.now()
    result = yield* next(e)
  } catch (err) {
    // A cancellation during the retry is the person's: it is never turned into a result.
    if (next.signal.aborted) throw err
    uiLog($, `Quayflow: the retry could not run (${errorText(err)}).`)
    return result
  }
  if (next.signal.aborted) return result
  const retryFailed = isFailedRequest(result, false)
  await report($, e, result, !retryFailed, await rateLimits($), startedAt).catch(() => {})
  if (retryFailed) {
    const after = await rateLimits($)
    // A failed retry the engine could not take (still out of reach) is posted later.
    if (!(await postFailure($, e, result, after, false, errorKindOf(result)))) await skip($, e, 'link_off', Date.now(), after)
  }
  return result
}
