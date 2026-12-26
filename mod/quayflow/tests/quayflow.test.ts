// Hooks: handshake, engine start, the request hook (report, verify, recover,
// one retry) and the headless contract, against a mocked engine.
// Run: claude plugin test mod/quayflow
import { describe, expect, test } from 'claude-code/testing'

import { pathCovers } from '../hooks/format'
import { errorKindOf, isFailedRequest } from '../hooks/step'
import { STATE, failed, ok } from './fixtures'
import { ENGINE_EXE, LINUX_ENGINE_EXE, PROFILE_UUID, STEP, quay, refuse, start, step, world } from './harness'

async function hash12(value: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value))
  return Array.from(new Uint8Array(digest).slice(0, 6), b => b.toString(16).padStart(2, '0')).join('')
}

describe('handshake and engine start', () => {
  test('an incompatible engine turns everything off: no report, no recovery, no retry', async ($, on) => {
    const w = world(on, { hello: { compatible: false, protocol: 1, acceptedProtocols: [2, 3], engineVersion: '0.3.0', message: 'protocol 1 is too old' } })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return failed(e)
    })
    await start($, w, false)
    const r = await step($)
    expect(r.stopReason).toBeNull()
    expect(requests).toBe(1)
    expect(w.routes()).toEqual(['/v1/hello'])
    expect(w.bodies('/v1/hello')[0]).toEqual({ protocol: 1, modVersion: '0.6.0', sessionId: 'S1', headless: true, claudeVersion: '2.1.316' })
  })

  test('nothing listening: the engine is started at once, without retrying the handshake for seconds', async ($, on) => {
    const w = world(on, { down: true, staleConn: true, start: 'no_consent' })
    await start($, w, false)
    await w.clock.settle()
    expect(w.runs).toEqual([[ENGINE_EXE, 'start', '--if-consented']])
    // One refused hello before the start (each refusal takes about 2 s on Windows), one after.
    expect(w.refused()).toBe(2)
  })

  test('no engine: start runs once with --if-consented; no_consent is respected', async ($, on) => {
    const w = world(on, { down: true, start: 'no_consent' })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return failed(e)
    })
    await start($, w, false)
    await step($)
    await step($, { ...STEP, index: 1 })
    expect(requests).toBe(2)
    expect(w.runs).toEqual([[ENGINE_EXE, 'start', '--if-consented']])
    expect(w.sent).toEqual([])
  })
})

describe('request hook', () => {
  test('a failed request: failure shape, one recover, exactly one retry', async ($, on) => {
    const w = world(on)
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return failed(e)
    })
    await start($, w, false)
    const r = await step($)
    // The retry failed too: Claude's own result stands and nothing more is tried.
    expect(r.stopReason).toBeNull()
    expect(requests).toBe(2)
    expect(w.bodies('/v1/recover')).toHaveLength(1)

    const failure = w.bodies('/v1/failure')[0]!
    expect(failure).toMatchObject({ sessionId: 'S1', model: 'claude-opus-5-5', answerEmpty: true, toolUses: 0, hasUsage: false, simulated: false })
    expect(failure.fields).toEqual(['answer', 'index', 'stopReason', 'toolUses', 'turnId', 'usage'])
    expect(JSON.stringify(w.sent)).not.toContain('opaque-handle')

    expect(w.bodies('/v1/recover')[0]).toMatchObject({
      sessionId: 'S1',
      turnId: 'turn-1',
      index: 0,
      agentId: null,
      model: 'claude-opus-5-5',
      simulated: false,
      rateLimits: [{ kind: 'five_hour', percentUsed: 100, resetsAt: '2027-01-15T10:00:00Z' }],
    })

    // The same request failing again is not recovered a second time.
    await step($)
    expect(w.bodies('/v1/recover')).toHaveLength(1)
    expect(requests).toBe(3)
  })

  test('the engine declines recovery: no retry, the result stands', async ($, on) => {
    const w = world(on, { recover: { retry: false, switched: false, why: 'not a confirmed usage limit' } })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return failed(e)
    })
    await start($, w, false)
    await step($)
    expect(requests).toBe(1)
    expect(w.bodies('/v1/recover')).toHaveLength(1)
  })

  test('a successful retry is the result Claude receives', async ($, on) => {
    const w = world(on)
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return requests === 1 ? failed(e) : ok(e)
    })
    await start($, w, false)
    const r = await step($)
    expect(r.answer).toBe('done')
    expect(requests).toBe(2)
    expect(w.bodies('/v1/step').map(b => b.ok)).toEqual([false, true])
  })

  test('Linux: the engine is found in ~/.local/share/quayflow and the simulated limit is taken with mv', async ($, on) => {
    const w = world(on, { linux: true, simLimit: '{"atStep":0}', env: { QUAYFLOW_SIM_LIMIT: '1' }, recover: { retry: false, why: 'test' } })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return ok(e)
    })
    await start($, w, false)
    // The connection file was read from the Linux data folder: the handshake happened.
    expect(w.routes()).toContain('/v1/hello')
    await step($)
    expect(requests).toBe(0)
    const taken = w.runs.filter(r => r[0] === 'mv')
    expect(taken).toHaveLength(1)
    expect(taken[0]?.[1]).toBe('/home/t/.local/share/quayflow/simulate-limit.json')
    expect(w.runs.some(r => /cmd/i.test(r[0] ?? ''))).toBe(false)
  })

  test('Linux: an interactive session hands its desktop to the engine; a headless one does not', async ($, on) => {
    const w = world(on, { linux: true, env: { DISPLAY: ':0', XDG_RUNTIME_DIR: '/run/user/1000', SSH_AUTH_SOCK: '/tmp/agent' } })
    await start($, w, true)
    expect(w.bodies('/v1/hello')[0]?.desktop).toEqual({ DISPLAY: ':0', XDG_RUNTIME_DIR: '/run/user/1000' })
  })

  test('Linux: headless sends no desktop', async ($, on) => {
    const w = world(on, { linux: true, env: { DISPLAY: ':0' } })
    await start($, w, false)
    expect(w.bodies('/v1/hello')[0]?.desktop).toBeUndefined()
  })

  test('the session hands its config folder variables to the engine exactly as set', async ($, on) => {
    const w = world(on, { linux: true, env: { CLAUDE_CONFIG_DIR: '/Users/t/work/', CLAUDE_SECURESTORAGE_CONFIG_DIR: '' } })
    await start($, w, false)
    const body = w.bodies('/v1/hello')[0]
    expect(body?.configDir).toBe('/Users/t/work/')
    expect(body?.secureStorageDir).toBe('')
  })

  test('unset config folder variables are not sent', async ($, on) => {
    const w = world(on, { linux: true })
    await start($, w, true)
    const body = w.bodies('/v1/hello')[0]
    expect(body?.configDir).toBeUndefined()
    expect(body?.secureStorageDir).toBeUndefined()
  })

  test('Linux: no engine runs bin/quayflow start --if-consented', async ($, on) => {
    const w = world(on, { linux: true, down: true, start: 'no_consent' })
    await start($, w, false)
    await w.clock.settle()
    expect(w.runs).toEqual([[LINUX_ENGINE_EXE, 'start', '--if-consented']])
  })

  test('simulate-limit.json is ignored unless QUAYFLOW_SIM_LIMIT=1', async ($, on) => {
    const w = world(on, { simLimit: '{"atStep":0}' })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return ok(e)
    })
    await start($, w, false)
    await step($)
    expect(requests).toBe(1)
    expect(w.routes()).not.toContain('/v1/failure')
    expect(w.runs.filter(r => r.includes('move'))).toEqual([])
  })

  test('with QUAYFLOW_SIM_LIMIT=1 the simulated limit is taken by rename and fires once', async ($, on) => {
    const w = world(on, { simLimit: '{"atStep":0}', env: { QUAYFLOW_SIM_LIMIT: '1' }, recover: { retry: false, why: 'test' } })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return ok(e)
    })
    await start($, w, false)
    await step($)
    // Answered as failed without being sent.
    expect(requests).toBe(0)
    expect(w.bodies('/v1/failure')).toEqual([expect.objectContaining({ simulated: true })])
    expect(w.runs.filter(r => r.includes('move'))).toHaveLength(1)
    await step($, { ...STEP, turnId: 'turn-2' })
    expect(requests).toBe(1)
    expect(w.bodies('/v1/failure')).toHaveLength(1)
  })

  test('an interrupted request is never recovered or retried', async ($, on) => {
    const w = world(on)
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      yield { kind: 'text', index: 0, text: 'partial', ref: 1 } as never
      return failed(e)
    })
    await start($, w, false)
    const stream = $.turn.step(STEP)
    await stream.next()
    // The person interrupts while the response streams: the dispatch is abandoned.
    await stream.return(undefined as never).catch(() => undefined)
    await w.clock.settle()
    expect(requests).toBe(1)
    expect(w.routes()).not.toContain('/v1/recover')
    expect(w.routes()).not.toContain('/v1/failure')
  })

  test('verify: the identity hash of the account each request used goes to /v1/adoption', async ($, on) => {
    const w = world(on, { step: { verify: true, transition: 'tr-7' } })
    on('turn.step', async function* (_$, e) {
      return ok(e)
    })
    await start($, w, false)
    const t0 = Date.now()
    await step($)
    await step($, { ...STEP, index: 1 })
    const expected = await hash12(PROFILE_UUID)
    expect(expected).toHaveLength(12)
    // Every verify: true is answered (the live canary asks on every request).
    const any = expect.any(Number)
    expect(w.bodies('/v1/adoption')).toEqual([
      { sessionId: 'S1', account: expected, transition: 'tr-7', startedAt: any },
      { sessionId: 'S1', account: expected, transition: 'tr-7', startedAt: any },
    ])
    const steps = w.bodies('/v1/step')
    expect(steps[0]).toMatchObject({ sessionId: 'S1', turnId: 'turn-1', index: 0, ok: true, stopReason: 'end_turn', model: 'claude-opus-5-5' })
    // The start time is taken before the request, so the engine can tell requests that were
    // already in flight at a switch from the first request after it.
    const s0 = Number(steps[0]?.startedAt)
    const s1 = Number(steps[1]?.startedAt)
    expect(s0).toBeGreaterThanOrEqual(t0)
    expect(s1).toBeGreaterThanOrEqual(s0)
    expect(w.bodies('/v1/adoption')[0]?.startedAt).toBe(s0)
  })

  test('a project path covers its own folder and subfolders only', () => {
    expect(pathCovers('C:\\code\\app', 'C:\\code\\app')).toBe(true)
    expect(pathCovers('C:\\code\\app\\', 'c:\\CODE\\app')).toBe(true)
    expect(pathCovers('C:\\code\\app', 'C:\\code\\app\\src')).toBe(true)
    expect(pathCovers('C:/code/app', 'C:\\code\\app\\src')).toBe(true)
    expect(pathCovers('C:\\code\\app', 'C:\\code\\app-v2')).toBe(false)
    expect(pathCovers('C:\\code\\app', 'C:\\code')).toBe(false)
    expect(pathCovers('C:\\', 'C:\\code')).toBe(true)
    expect(pathCovers('', 'C:\\code')).toBe(false)
  })

  test('failure rules', () => {
    expect(isFailedRequest(failed(STEP), false)).toBe(true)
    expect(isFailedRequest(failed(STEP), true)).toBe(false)
    expect(isFailedRequest(ok(STEP), false)).toBe(false)
    expect(errorKindOf({ error: { type: 'not_found_error', message: 'model: claude-x' } })).toBe('model_not_found')
    expect(errorKindOf({ detail: 'model_not_found' })).toBe('model_not_found')
    expect(errorKindOf({ status: '401', error: 'authentication_error' })).toBe('auth')
    expect(errorKindOf({ message: 'OAuth token has expired. Please run /login' })).toBe('auth')
    expect(errorKindOf({ answer: '', stopReason: null })).toBeUndefined()
  })
})

describe('headless runs', () => {
  test('no pane, question, toast, status or log line, even while recovering', async ($, on) => {
    const w = world(on)
    on('turn.step', async function* (_$, e) {
      return failed(e)
    })
    await start($, w, false)
    await step($)
    await step($, { ...STEP, turnId: 'turn-2' })
    await w.clock.advance(120_000)
    expect(w.routes()).toContain('/v1/recover')
    expect(w.ui).toEqual([])
    expect(w.routes()).not.toContain('/v1/events')
  })

  test('/quay prints text and never asks: approvals must be typed', async ($, on) => {
    const w = world(on, {
      routes: {
        '/v1/groups/mode': (b: Record<string, unknown>) => (b.approveAutomatic ? { ok: true } : refuse('needs_approval', 'Approve it explicitly (approveAutomatic).')),
      },
    })
    await start($, w, false)
    const status = await quay($, 'status')
    expect(status).toContain('Running sessions of default (other clients, such as editor extensions, may not be listed)')
    expect(status).toContain('Recommendation: switch to "personal"')
    expect(await quay($, 'mode automatic Default')).toContain('/quay mode automatic Default --approve')
    expect(w.routes()).not.toContain('/v1/groups/mode')
    expect(await quay($, 'mode automatic Default --approve')).toContain('now in Automatic mode')
    expect(w.bodies('/v1/groups/mode')).toEqual([{ group: 'Default', mode: 'automatic', approveAutomatic: true }])
    expect(w.ui).toEqual([])
  })

  test('/quay register: a mixed group needs --accept-disclosure', async ($, on) => {
    const w = world(on, {
      routes: {
        '/v1/accounts/register': (b: Record<string, unknown>) =>
          b.acceptDisclosure ? { id: 'c3c3c3c3c3c3', label: 'client', kind: 'organization' } : refuse('needs_disclosure', 'Group "Default" would mix two organizations.'),
      },
    })
    await start($, w, false)
    const refused = await quay($, 'register client Default')
    expect(refused).toContain('would mix two organizations')
    expect(refused).toContain('--accept-disclosure')
    const saved = await quay($, 'register client Default --accept-disclosure')
    expect(saved).toContain('Saved "client"')
    expect(saved).toContain('Nothing was switched')
    expect(w.bodies('/v1/accounts/register').map(b => b.acceptDisclosure)).toEqual([false, true])
  })
})

describe('interactive sessions', () => {
  test('a resume in this process: the new session says hello under its id and is not left "connecting"', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await w.clock.settle()
    w.newSession('S2')
    await $.session.end({ reason: 'resume' } as never)
    await w.clock.advance(1_000)
    await w.clock.settle()
    expect(w.bodies('/v1/hello').map(b => b.sessionId)).toEqual(['S1', 'S2'])
    expect(await quay($, 'status')).not.toContain('Quayflow is off')
  })

  test('status line, and a suggestion announced once across polls', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(status).toBe('Quayflow · work · Suggest · 5h 91% · 7d 40% | personal suggested')
    await w.clock.advance(30_000)
    await w.clock.advance(30_000)
    expect(w.ui.filter(u => u.kind === 'ui.log' && /suggests "personal"/.test(u.text ?? ''))).toHaveLength(1)
    expect(w.ui.filter(u => u.kind === 'ui.toast')).toHaveLength(1)
    expect(w.routes()).toContain('/v1/events')
  })

  test('the everyday status line goes quietly after the prompt hint; one that needs the person stays pinned', async ($, on) => {
    const calm = JSON.parse(JSON.stringify(STATE)) as typeof STATE
    for (const e of calm.envs) (e as { suggestion: unknown }).suggestion = null
    let state: unknown = calm
    let events: unknown[] = []
    const w = world(on, { routes: { '/v1/state': () => state, '/v1/events': () => ({ seq: STATE.seq + events.length, events }) } })
    // The engine's own hint line: its text, then the tail a plugin added.
    on('ui.render', { component: 'PromptHint' }, (_$, e) => {
      const p = e.props as { hint: string; tail?: string }
      return { type: 'Text', children: [`${p.hint}${p.tail ?? ''}`] } as never
    })
    await start($, w, true)
    const pinned = () => w.ui.filter(u => u.kind === 'ui.status').pop()?.text
    // Before the terminal draws its prompt hint, the line is pinned as before.
    expect(pinned()).toMatch(/^Quayflow · work · Suggest/)
    const HINT = { plugin: 'quayflow', surface: 'terminal', component: 'PromptHint', props: { isDraft: false, isWorking: false, hint: '? for shortcuts' } } as const
    let hint = await $.ui.mount(HINT)
    // The repaint runs from a timer, not inside the draw (drawing is pure).
    await w.clock.advance(10)
    await w.clock.settle()
    expect(pinned()).toBeUndefined()
    // Claude Code draws the hint line again when the session state it read changes; the test
    // kit does not, so draw it again here.
    const redraw = async () => {
      await hint.unmount()
      hint = await $.ui.mount(HINT)
    }
    await redraw()
    expect(JSON.stringify(await hint.drawn())).toContain('? for shortcuts  Quayflow · work · Suggest · Home account · 5h 91% · 7d 40%')
    // A suggestion to accept needs the person: pinned again, and gone from the hint.
    state = STATE
    events = [{ seq: STATE.seq + 1, ts: 1_799_999_960_000, kind: 'usage', env: 'default' }]
    await w.clock.advance(31_000)
    await w.clock.settle()
    expect(pinned()).toBe('Quayflow · work · Suggest · 5h 91% · 7d 40% | personal suggested')
    await redraw()
    expect(JSON.stringify(await hint.drawn())).not.toContain('Quayflow')
    await hint.unmount()
  })

  test('statusLine = warnings: the everyday line is drawn nowhere; one that needs the person still is', { options: { statusLine: 'warnings' } }, async ($, on) => {
    const calm = JSON.parse(JSON.stringify(STATE)) as typeof STATE
    for (const e of calm.envs) (e as { suggestion: unknown }).suggestion = null
    let state: unknown = calm
    let events: unknown[] = []
    const w = world(on, { routes: { '/v1/state': () => state, '/v1/events': () => ({ seq: STATE.seq + events.length, events }) } })
    on('ui.render', { component: 'PromptHint' }, (_$, e) => {
      const p = e.props as { hint: string; tail?: string }
      return { type: 'Text', children: [`${p.hint}${p.tail ?? ''}`] } as never
    })
    await start($, w, true)
    const pinned = () => w.ui.filter(u => u.kind === 'ui.status').pop()?.text
    // Not pinned before the terminal draws its prompt hint, nor on a surface that never does.
    expect(pinned()).toBeUndefined()
    const HINT = { plugin: 'quayflow', surface: 'terminal', component: 'PromptHint', props: { isDraft: false, isWorking: false, hint: '? for shortcuts' } } as const
    let hint = await $.ui.mount(HINT)
    await w.clock.advance(10)
    await w.clock.settle()
    await hint.unmount()
    hint = await $.ui.mount(HINT)
    expect(JSON.stringify(await hint.drawn())).toContain('? for shortcuts')
    expect(JSON.stringify(await hint.drawn())).not.toContain('Quayflow')
    expect(pinned()).toBeUndefined()
    state = STATE
    events = [{ seq: STATE.seq + 1, ts: 1_799_999_960_000, kind: 'usage', env: 'default' }]
    await w.clock.advance(31_000)
    await w.clock.settle()
    expect(pinned()).toBe('Quayflow · work · Suggest · 5h 91% · 7d 40% | personal suggested')
    await hint.unmount()
  })

  test('a session opened before setup notices the engine once it runs, without starting it', async ($, on) => {
    const w = world(on, { down: true, start: 'no_consent' })
    await start($, w, true)
    const off = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(off).toContain('not set up')
    const starts = w.runs.length
    // The person installs and sets up Quayflow from the command line; the engine now runs.
    w.up()
    await w.clock.advance(31_000)
    await w.clock.settle()
    const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(status).toMatch(/^Quayflow · work · Suggest/)
    // Only a handshake: the Mod never launched quayflow.exe for a sticky reason.
    expect(w.runs.length).toBe(starts)
  })

  test('a first handshake that fails once is retried: the link comes on without starting the engine', async ($, on) => {
    let hellos = 0
    const w = world(on, {
      routes: {
        '/v1/hello': () => {
          hellos += 1
          return hellos === 1
            ? { status: 503, body: { error: 'still starting', code: 'busy' } }
            : { compatible: true, protocol: 1, acceptedProtocols: [1], engineVersion: '0.1.0' }
        },
      },
    })
    await start($, w, true)
    await w.clock.advance(1_000)
    await w.clock.settle()
    expect(hellos).toBe(2)
    expect(w.runs).toEqual([])
    const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(status).toMatch(/^Quayflow · work · Suggest/)
  })

  test('quayflow stop from a terminal says "stopped by you"; quayflow start brings the line back', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    const last = () => w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(last()).toMatch(/^Quayflow · work · Suggest/)
    w.stopByPerson()
    await w.clock.advance(10_000)
    await w.clock.settle()
    expect(last()).toBe('Quayflow · off · engine stopped by you (/quay start)')
    // Not restarted by the Mod: only the person's own start brings it back.
    expect(w.runs).toEqual([])
    // The Mod looks again every 30 s while stopped (a handshake only, never a start).
    w.up()
    await w.clock.advance(65_000)
    await w.clock.settle()
    expect(last()).toMatch(/^Quayflow · work · Suggest/)
  })

  test('after a reconnect the status line is repainted "on"', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    const last = () => w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(last()).toMatch(/^Quayflow · work · Suggest/)
    w.down()
    await w.clock.advance(10_000)
    await w.clock.settle()
    expect(last()).toMatch(/^Quayflow · off/)
    w.up()
    await w.clock.advance(60_000)
    await w.clock.settle()
    expect(last()).toMatch(/^Quayflow · work · Suggest/)
  })

  for (const [what, events] of [
    ['a missing route', { status: 404, body: { error: 'no such route', code: 'not_found' } }],
    ['an answer without events', { ok: true }],
  ] as const) {
    test(`/v1/events failing at once (${what}) is retried with backoff, link kept`, async ($, on) => {
      const w = world(on, { routes: { '/v1/events': events } })
      await start($, w, true)
      await w.clock.advance(120_000)
      await w.clock.settle()
      const polls = w.routes().filter(r => r === '/v1/events').length
      // Backoff 5, 10, 20, 40, 60 s: a handful of tries in two minutes, not a hot loop.
      expect(polls).toBeGreaterThanOrEqual(2)
      expect(polls).toBeLessThanOrEqual(7)
      // The engine answered: the link stays on, and no handshake was repeated.
      expect(w.routes().filter(r => r === '/v1/hello')).toHaveLength(1)
      const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
      expect(status).toMatch(/^Quayflow · work · Suggest/)
    })
  }

  test('a failed refresh after an event batch keeps the sequence, so the batch is read again', async ($, on) => {
    const seq0 = STATE.seq
    let states = 0
    const since: number[] = []
    const w = world(on, {
      routes: {
        // First read at start-up works; the read after the event batch fails once; later reads see the new state.
        '/v1/state': () => {
          states += 1
          if (states === 2) return { status: 503, body: { error: 'busy', code: 'busy' } }
          return states === 1 ? STATE : { ...STATE, seq: seq0 + 1 }
        },
        '/v1/events': (_b: Record<string, unknown>, q: URLSearchParams) => {
          const s = Number(q.get('since'))
          since.push(s)
          return s < seq0 + 1 ? { seq: seq0 + 1, events: [{ seq: seq0 + 1, ts: 1, kind: 'usage' }] } : { seq: seq0 + 1, events: [] }
        },
      },
    })
    await start($, w, true)
    await w.clock.advance(60_000)
    await w.clock.settle()
    // The failed read did not advance the sequence: the state was read again and only then did polling move on.
    expect(states).toBeGreaterThanOrEqual(3)
    expect(since[0]).toBe(seq0)
    expect(since).toContain(seq0 + 1)
  })

  test('a late failing start-up attempt does not overwrite a link /quay start brought on', async ($, on) => {
    let helloOk = true
    const w = world(on, {
      down: true,
      start: 'stopped_by_user',
      startDelayMs: 20_000,
      routes: {
        '/v1/hello': () =>
          helloOk ? { compatible: true, protocol: 1, acceptedProtocols: [1], engineVersion: '0.1.0' } : { status: 503, body: { error: 'busy', code: 'busy' } },
      },
    })
    await start($, w, true)
    // The start-up attempt's quick handshakes fail; it is now waiting on `quayflow start`.
    await w.clock.advance(2_000)
    expect(w.runs).toHaveLength(1)
    // Meanwhile the person starts the engine with /quay start, which comes on.
    w.up()
    expect(await quay($, 'start')).toContain('engine is running')
    // The engine is briefly busy when the start-up attempt finally hears back.
    helloOk = false
    await w.clock.advance(25_000)
    await w.clock.settle()
    helloOk = true
    expect(await quay($, 'status')).not.toContain('Quayflow is off')
    const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(status).toMatch(/^Quayflow · work · Suggest/)
  })

  test('a failed start keeps the CLI\'s own words in the link message', async ($, on) => {
    const w = world(on, { down: true, startLine: { state: 'failed', error: 'port 47123 in use' } })
    await start($, w, true)
    await w.clock.advance(2_000)
    await w.clock.settle()
    const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(status).toContain('engine did not start (port 47123 in use)')
  })

  test('an incompatible engine says how to update', async ($, on) => {
    const w = world(on, { hello: { compatible: false, protocol: 1, acceptedProtocols: [2], engineVersion: '0.3.0' } })
    await start($, w, true)
    const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(status).toContain('incompatible with engine 0.3.0')
    expect(status).toContain('quayflow update')
  })
})

describe('the engine is started again by requests (v0.4.0)', () => {
  const START = [ENGINE_EXE, 'start', '--if-consented']

  test('an engine that stopped mid-session is started by the next failed request, which is recovered', async ($, on) => {
    const w = world(on, { start: 'started' })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return requests === 2 ? failed(e) : ok(e)
    })
    await start($, w, false)
    await step($)
    expect(w.runs).toEqual([])
    // The engine crashes between two requests; the next one fails at a usage limit.
    w.down()
    const r = await step($, { ...STEP, index: 1 })
    expect(w.runs).toEqual([START])
    expect(w.bodies('/v1/recover')).toHaveLength(1)
    expect(r.answer).toBe('done')
    expect(requests).toBe(3)
  })

  test('an engine stopped on purpose is never started: the CLI refuses once, then no request asks again', async ($, on) => {
    const w = world(on, { start: 'stopped_by_user' })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return failed(e)
    })
    await start($, w, false)
    w.stopByPerson()
    const r = await step($)
    expect(r.stopReason).toBeNull()
    expect(w.runs).toEqual([START])
    await w.clock.advance(120_000)
    await step($, { ...STEP, index: 1 })
    expect(w.runs).toEqual([START])
    expect(w.bodies('/v1/recover')).toHaveLength(0)
    expect(requests).toBe(2)
  })

  test('a refused start is not run again, even when a handshake finishes after it', async ($, on) => {
    const w = world(on, { down: true, start: 'no_consent', startDelayMs: 3_000 })
    on('turn.step', async function* (_$, e) {
      return failed(e)
    })
    // Interactive: the status watcher shakes hands while the session's start still runs.
    await start($, w, true)
    // The first request arrives while the session's start is still running.
    const pending = step($)
    await w.clock.advance(3_000)
    await w.clock.settle()
    await pending
    const runs = w.runs.length
    expect(runs).toBeGreaterThanOrEqual(1)
    await w.clock.advance(61_000)
    await step($, { ...STEP, index: 1 })
    await w.clock.advance(61_000)
    await step($, { ...STEP, index: 2 })
    expect(w.runs).toHaveLength(runs)
    const status = w.ui.filter(u => u.kind === 'ui.status').pop()?.text ?? ''
    expect(status).not.toContain('not running')
  })

  test('a start that fails is tried again at most once a minute', async ($, on) => {
    const w = world(on, { down: true, start: 'failed' })
    on('turn.step', async function* (_$, e) {
      return failed(e)
    })
    await start($, w, false)
    expect(w.runs).toEqual([START])
    await step($)
    await step($, { ...STEP, index: 1 })
    expect(w.runs).toEqual([START])
    // Just under a minute after the session's start: still not tried again.
    await w.clock.advance(56_500)
    await step($, { ...STEP, index: 2 })
    expect(w.runs).toEqual([START])
    await w.clock.advance(2_000)
    await step($, { ...STEP, index: 3 })
    expect(w.runs).toEqual([START, START])
  })

  test('after a request that succeeded, a stopped engine is started in the background', async ($, on) => {
    const w = world(on, { start: 'started', startDelayMs: 5_000 })
    on('turn.step', async function* (_$, e) {
      return ok(e)
    })
    await start($, w, false)
    await step($)
    w.down()
    // Resolves with the start still under way (the mocked clock has not moved): not held.
    const r = await step($, { ...STEP, index: 1 })
    expect(r.answer).toBe('done')
    await w.clock.settle()
    expect(w.runs).toEqual([START])
    await w.clock.advance(5_000)
    await w.clock.settle()
    // The next request finds it up again.
    await step($, { ...STEP, index: 2 })
    expect(w.bodies('/v1/step')).toHaveLength(2)
  })
})

describe('the first request of a session waits for an engine that is starting', () => {
  test('engine up and ready: one readiness check, no other wait; later requests skip it', async ($, on) => {
    const w = world(on, { routes: { '/v1/ready': { ready: true } } })
    on('turn.step', async function* (_$, e) {
      return ok(e)
    })
    await start($, w, false)
    await step($)
    await step($, { ...STEP, index: 1 })
    expect(w.routes().filter(r => r === '/v1/ready')).toHaveLength(1)
    expect(w.sent.find(s => s.route === '/v1/ready')).toBeDefined()
  })

  test('the request goes out only after the engine started and finished its first round', async ($, on) => {
    let readyAsked = 0
    const w = world(on, { down: true, start: 'started', startDelayMs: 3_000, routes: { '/v1/ready': () => ((readyAsked += 1), { ready: true }) } })
    let sentAfterReady = false
    on('turn.step', async function* (_$, e) {
      sentAfterReady = readyAsked > 0
      return ok(e)
    })
    await start($, w, false)
    const pending = step($)
    await w.clock.advance(3_000)
    await w.clock.settle()
    const r = await pending
    expect(r.answer).toBe('done')
    expect(sentAfterReady).toBe(true)
    expect(w.routes()).toContain('/v1/hello')
  })

  test('no consent: the first request is not held and nothing more is started', async ($, on) => {
    const w = world(on, { down: true, start: 'no_consent' })
    on('turn.step', async function* (_$, e) {
      return ok(e)
    })
    await start($, w, false)
    const refusedBefore = w.refused()
    // Resolves without the mocked clock moving: nothing held the request.
    await step($)
    expect(w.runs).toEqual([[ENGINE_EXE, 'start', '--if-consented']])
    // Calls to a down engine are refused before they are recorded: none was even tried.
    expect(w.refused()).toBe(refusedBefore)
  })

  test('an engine before v0.4.0 (no /v1/ready) counts as ready', async ($, on) => {
    const w = world(on, { routes: { '/v1/ready': { status: 404, body: { error: 'not found', code: 'not_found' } } } })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return ok(e)
    })
    await start($, w, false)
    const r = await step($)
    expect(r.answer).toBe('done')
    expect(requests).toBe(1)
    expect(w.routes().filter(x => x === '/v1/ready')).toHaveLength(1)
  })
})

describe('a failure while the engine is out of reach right after a switch', () => {
  // Claude Code re-initializes for the new account after a switch; for a while the Mod cannot
  // reach the engine. A main-thread request that was in flight when a teammate's failure was
  // recovered fails at the same usage limit inside that window.
  const AGENT = { ...STEP, turnId: 'turn-a', agentId: 'adirector-1' }
  const MAIN = { ...STEP, turnId: 'turn-m', index: 35 }
  /** Waits for the next millisecond, so two moments a test orders are never equal. */
  const tick = () => {
    const t = Date.now()
    while (Date.now() <= t) {}
  }

  test('a request that started before the recovery shares it: one retry on the new account, then the engine hears of it', async ($, on) => {
    const w = world(on, { start: 'failed' })
    let release: () => void = () => {}
    const gate = new Promise<void>(resolve => (release = resolve))
    const calls: string[] = []
    on('turn.step', async function* (_$, e) {
      const who = e.agentId ? 'agent' : 'main'
      calls.push(who)
      const first = calls.filter(c => c === who).length === 1
      if (who === 'main' && first) await gate
      return first ? failed(e) : ok(e)
    })
    await start($, w, false)
    // The main request goes out first and is still waiting for its answer.
    const main = step($, MAIN)
    await w.clock.settle()
    tick()
    // The teammate's request fails and is recovered: one switch, one retry.
    expect((await step($, AGENT)).answer).toBe('done')
    expect(w.bodies('/v1/recover')).toHaveLength(1)
    // Now the engine cannot be reached, and the main request fails at the same limit.
    w.down()
    release()
    // It stops trying 25 s after the recovery, while the engine would still share it (30 s).
    await w.clock.advance(26_000)
    const r = await main
    expect(r.answer).toBe('done')
    expect(calls).toEqual(['main', 'agent', 'agent', 'main'])
    // No second recovery was asked for: the engine was out of reach.
    expect(w.bodies('/v1/recover')).toHaveLength(1)
    // The engine is back: the next request reports, and the skipped failure is posted once.
    w.up()
    await w.clock.advance(61_000)
    await step($, { ...STEP, turnId: 'turn-n' })
    await w.clock.settle()
    await step($, { ...STEP, turnId: 'turn-o' })
    await w.clock.settle()
    const late = w.bodies('/v1/failure').filter(b => b.skipped)
    expect(late).toHaveLength(1)
    expect(late[0]).toMatchObject({ sessionId: 'S1', skipped: 'retried_locally', agentId: null, model: 'claude-opus-5-5' })
    expect(typeof late[0]?.failedAt).toBe('number')
  })

  test('a local retry that fails too is posted later as well', async ($, on) => {
    const w = world(on, { start: 'failed' })
    let release: () => void = () => {}
    const gate = new Promise<void>(resolve => (release = resolve))
    const calls: string[] = []
    on('turn.step', async function* (_$, e) {
      const who = e.agentId ? 'agent' : 'main'
      calls.push(who)
      const first = calls.filter(c => c === who).length === 1
      if (who === 'main' && first) await gate
      // The main thread fails twice: its retry hits the limit too.
      return who === 'main' || first ? (calls.length <= 4 ? failed(e) : ok(e)) : ok(e)
    })
    await start($, w, false)
    const main = step($, MAIN)
    await w.clock.settle()
    tick()
    expect((await step($, AGENT)).answer).toBe('done')
    w.down()
    release()
    await w.clock.advance(26_000)
    const r = await main
    expect(r.stopReason).toBeNull()
    expect(calls).toEqual(['main', 'agent', 'agent', 'main'])
    w.up()
    await w.clock.advance(61_000)
    for (const t of ['turn-n', 'turn-o']) {
      await step($, { ...STEP, turnId: t })
      await w.clock.settle()
    }
    expect(w.bodies('/v1/failure').filter(b => b.skipped).map(b => b.skipped)).toEqual(['retried_locally', 'link_off'])
  })

  test('a request that started after the recovery is not retried; the engine hears of it later', async ($, on) => {
    const w = world(on, { start: 'failed' })
    const calls: string[] = []
    on('turn.step', async function* (_$, e) {
      calls.push(e.agentId ? 'agent' : 'main')
      return e.agentId && calls.length === 1 ? failed(e) : e.agentId ? ok(e) : failed(e)
    })
    await start($, w, false)
    expect((await step($, AGENT)).answer).toBe('done')
    w.down()
    tick()
    const pending = step($, MAIN)
    await w.clock.advance(40_000)
    const r = await pending
    expect(r.stopReason).toBeNull()
    // It ran on the new account: the recovery does not cover it, and nothing is retried.
    expect(calls).toEqual(['agent', 'agent', 'main'])
    w.up()
    await w.clock.advance(61_000)
    await step($, { ...STEP, turnId: 'turn-n' })
    await w.clock.settle()
    await step($, { ...STEP, turnId: 'turn-o' })
    await w.clock.settle()
    expect(w.bodies('/v1/failure').filter(b => b.skipped).map(b => b.skipped)).toEqual(['link_off'])
  })

  test('a switch made without a retry is told as a switch, not as "not switching"', async ($, on) => {
    const why = 'every approved account is at its limit; personal is available soonest'
    const w = world(on, { routes: { '/v1/recover': { retry: false, switched: true, to: 'b', toLabel: 'personal', why } } })
    on('turn.step', async function* (_$, e) {
      return failed(e)
    })
    await start($, w, true)
    await step($, MAIN)
    const logs = w.ui.filter(u => u.kind === 'ui.log').map(u => u.text ?? '')
    expect(logs.filter(l => l.includes('switched to "personal" without a retry'))).toHaveLength(1)
    expect(logs.filter(l => l.includes('not switching'))).toHaveLength(0)
  })

  test('a failure below the limit while the engine is out of reach is not kept for it', async ($, on) => {
    let pct = 100
    const w = world(on, { start: 'failed', usagePct: () => pct })
    const calls: string[] = []
    on('turn.step', async function* (_$, e) {
      calls.push(e.agentId ? 'agent' : 'main')
      return e.agentId && calls.length === 1 ? failed(e) : e.agentId ? ok(e) : failed(e)
    })
    await start($, w, false)
    expect((await step($, AGENT)).answer).toBe('done')
    pct = 40
    w.down()
    tick()
    const pending = step($, MAIN)
    await w.clock.advance(40_000)
    expect((await pending).stopReason).toBeNull()
    w.up()
    await w.clock.advance(61_000)
    for (const t of ['turn-n', 'turn-o']) {
      await step($, { ...STEP, turnId: t })
      await w.clock.settle()
    }
    expect(w.bodies('/v1/failure').filter(b => b.skipped)).toEqual([])
  })

  test('a failure with no usage readings while the engine is out of reach is kept for it (it may be a limit)', async ($, on) => {
    let pct: number | null = 100
    const w = world(on, { start: 'failed', usagePct: () => pct })
    const calls: string[] = []
    on('turn.step', async function* (_$, e) {
      calls.push(e.agentId ? 'agent' : 'main')
      return e.agentId && calls.length === 1 ? failed(e) : e.agentId ? ok(e) : failed(e)
    })
    await start($, w, false)
    expect((await step($, AGENT)).answer).toBe('done')
    pct = null
    w.down()
    tick()
    const pending = step($, MAIN)
    await w.clock.advance(40_000)
    expect((await pending).stopReason).toBeNull()
    // Not shared locally (nothing shows the limit), but the engine hears of it later.
    expect(calls).toEqual(['agent', 'agent', 'main'])
    w.up()
    await w.clock.advance(61_000)
    for (const t of ['turn-n', 'turn-o']) {
      await step($, { ...STEP, turnId: t })
      await w.clock.settle()
    }
    expect(w.bodies('/v1/failure').filter(b => b.skipped).map(b => b.skipped)).toEqual(['link_off'])
  })

  for (const lost of ['/v1/step', '/v1/failure'] as const) {
    const heard = lost === '/v1/failure'
    test(`the engine lost after ${lost}: ${heard ? 'it heard of the failure and may have decided; no retry here' : 'it heard of nothing; the switch made is shared'}`, async ($, on) => {
      let armed = false
      let w: ReturnType<typeof world> | undefined
      const dropAfter = (answer: unknown) => () => {
        if (armed) w?.down()
        return answer
      }
      w = world(on, { start: 'failed', routes: { [lost]: dropAfter(lost === '/v1/step' ? { verify: false } : { ok: true }) } })
      let release: () => void = () => {}
      const gate = new Promise<void>(resolve => (release = resolve))
      const calls: string[] = []
      on('turn.step', async function* (_$, e) {
        const who = e.agentId ? 'agent' : 'main'
        calls.push(who)
        const first = calls.filter(c => c === who).length === 1
        if (who === 'main' && first) await gate
        return first ? failed(e) : ok(e)
      })
      await start($, w, false)
      const main = step($, MAIN)
      await w.clock.settle()
      tick()
      expect((await step($, AGENT)).answer).toBe('done')
      armed = true
      release()
      await w.clock.advance(40_000)
      await main
      expect(calls).toEqual(heard ? ['main', 'agent', 'agent'] : ['main', 'agent', 'agent', 'main'])
      expect(w.bodies('/v1/recover')).toHaveLength(1)
      armed = false
      w.up()
      await w.clock.advance(61_000)
      for (const t of ['turn-n', 'turn-o']) {
        await step($, { ...STEP, turnId: t })
        await w.clock.settle()
      }
      expect(w.bodies('/v1/failure').filter(b => b.skipped).map(b => b.skipped)).toEqual(heard ? [] : ['retried_locally'])
    })
  }

  test('a failure the session does not read at its limit is not shared (an overloaded API, a network error)', async ($, on) => {
    let percent = 100
    const w = world(on, { start: 'failed', usagePct: () => percent })
    let release: () => void = () => {}
    const gate = new Promise<void>(resolve => (release = resolve))
    const calls: string[] = []
    on('turn.step', async function* (_$, e) {
      const who = e.agentId ? 'agent' : 'main'
      calls.push(who)
      const first = calls.filter(c => c === who).length === 1
      if (who === 'main' && first) await gate
      return first ? failed(e) : ok(e)
    })
    await start($, w, false)
    const main = step($, MAIN)
    await w.clock.settle()
    tick()
    expect((await step($, AGENT)).answer).toBe('done')
    w.down()
    percent = 40
    release()
    await w.clock.advance(40_000)
    const r = await main
    expect(r.stopReason).toBeNull()
    expect(calls).toEqual(['main', 'agent', 'agent'])
  })

  test('a skipped failure the engine did not take is posted the next time', async ($, on) => {
    let refuse = true
    const w = world(on, {
      start: 'failed',
      routes: {
        '/v1/failure': (b: Record<string, unknown>) => {
          if (b.skipped && refuse) {
            refuse = false
            return { status: 503, body: { error: 'busy', code: 'internal' } }
          }
          return { ok: true }
        },
      },
    })
    const calls: string[] = []
    on('turn.step', async function* (_$, e) {
      calls.push(e.agentId ? 'agent' : 'main')
      return e.agentId && calls.length === 1 ? failed(e) : e.agentId ? ok(e) : calls.length === 3 ? failed(e) : ok(e)
    })
    await start($, w, false)
    expect((await step($, AGENT)).answer).toBe('done')
    w.down()
    tick()
    const pending = step($, MAIN)
    await w.clock.advance(40_000)
    await pending
    w.up()
    await w.clock.advance(61_000)
    for (const t of ['turn-n', 'turn-o', 'turn-p']) {
      await step($, { ...STEP, turnId: t })
      await w.clock.settle()
    }
    const late = w.bodies('/v1/failure').filter(b => b.skipped)
    // Refused once, kept, and posted again: the same failure twice in what was sent.
    expect(late.map(b => b.skipped)).toEqual(['link_off', 'link_off'])
    expect(late[0]?.failedAt).toBe(late[1]?.failedAt)
  })

  test('a failure the engine received before its recovery call failed is not posted again', async ($, on) => {
    const w = world(on, { start: 'failed', routes: { '/v1/recover': { status: 500, body: { error: 'down', code: 'internal' } } } })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return requests === 1 ? failed(e) : ok(e)
    })
    await start($, w, false)
    const r = await step($, MAIN)
    expect(r.stopReason).toBeNull()
    expect(requests).toBe(1)
    await w.clock.advance(61_000)
    await step($, { ...STEP, turnId: 'turn-n' })
    await w.clock.settle()
    await step($, { ...STEP, turnId: 'turn-o' })
    await w.clock.settle()
    // One failure shape, posted as it happened; nothing queued for later.
    expect(w.bodies('/v1/failure')).toHaveLength(1)
    expect(w.bodies('/v1/failure')[0]?.skipped).toBeUndefined()
  })

  test('without a recent recovery, a failed request with the engine away waits as before and is not retried', async ($, on) => {
    const w = world(on, { start: 'failed' })
    let requests = 0
    on('turn.step', async function* (_$, e) {
      requests += 1
      return failed(e)
    })
    await start($, w, false)
    w.down()
    const pending = step($, MAIN)
    await w.clock.advance(40_000)
    const r = await pending
    expect(r.stopReason).toBeNull()
    expect(requests).toBe(1)
    expect(w.bodies('/v1/recover')).toHaveLength(0)
  })

  test('a cancellation in that window is never retried', async ($, on) => {
    const w = world(on, { start: 'failed' })
    let main = 0
    on('turn.step', async function* (_$, e) {
      if (!e.agentId) {
        main += 1
        yield { kind: 'text', index: 0, text: 'partial', ref: 1 } as never
      }
      return failed(e)
    })
    await start($, w, false)
    await step($, AGENT)
    w.down()
    const stream = $.turn.step(MAIN)
    await stream.next()
    await stream.return(undefined as never).catch(() => undefined)
    await w.clock.advance(40_000)
    expect(main).toBe(1)
  })
})
