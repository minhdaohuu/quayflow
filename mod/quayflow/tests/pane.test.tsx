// The /quay pane (early check C2): tab buttons, Input and Select, driven by
// key on the terminal and desktop surfaces, against a mocked engine.
import { describe, expect, test } from 'claude-code/testing'

import type { StateView } from '../types'
import { STATE } from './fixtures'
import { ENGINE_EXE, quay, refuse, start, world } from './harness'

const PANE = {
  plugin: 'quayflow',
  component: 'Pane',
  requestId: 'quay',
  props: {
    title: 'Quayflow',
    isFocused: true,
    bodyColumns: 100,
    placement: 'dock',
    scroll: { offset: 0, bodyRows: 40 },
    view: {},
  },
} as const

const MIXED: StateView = {
  ...STATE,
  accounts: [...STATE.accounts, { ...STATE.accounts[1]!, id: 'c3c3c3c3c3c3', label: 'client', kind: 'organization', groups: [], liveIn: [] }],
}

describe('navigation and switching', () => {
  test('tabs, account detail and the switch flow, on terminal and desktop', async ($, on) => {
    const w = world(on, {
      routes: {
        '/v1/switch': {
          ok: true,
          transition: { id: 'tr-1', env: 'default', from: 'a1a1a1a1a1a1', to: 'b2b2b2b2b2b2', how: 'manual', reason: 'manual', state: 'verifying_adoption', requestedAt: 1 },
        },
      },
    })
    await start($, w, true)
    for (const surface of ['terminal', 'desktop'] as const) {
      await quay($, '')
      const ui = await $.ui.mount({ ...PANE, surface })
      // Facts first: the live account with its marks; explanations wait for "? Hints".
      expect(await ui.find({ key: 'ov-acct:a1a1a1a1a1a1' })).toBeDefined()
      expect(await ui.find({ type: 'Text', text: /^ LIVE $/ })).toBeDefined()
      expect(await ui.find({ type: 'Text', text: /may not be listed/ })).toBeUndefined()
      await ui.press({ key: 'hints' })
      expect(await ui.find({ type: 'Text', text: /may not be listed/ })).toBeDefined()
      await ui.press({ key: 'hints' })

      await ui.press({ key: 'tab:accounts' })
      await ui.press({ key: 'acct:b2b2b2b2b2b2' })
      expect(await ui.find({ type: 'Text', text: /access token expired/ })).toBeDefined()
      expect(await ui.find({ type: 'Input', key: 'rename:b2b2b2b2b2b2' })).toBeDefined()

      await ui.press({ key: 'ad-switch' })
      expect(await ui.find({ type: 'Text', text: /Moves\s+2 sessions in default/ })).toBeDefined()
      expect(await ui.find({ type: 'Text', text: /Pin duration\s+2 h/ })).toBeDefined()
      expect(await ui.find({ key: 'sw:idle' })).toBeDefined()
      await ui.press({ key: 'sw-go' })
      expect(w.bodies('/v1/switch').pop()).toMatchObject({ to: 'b2b2b2b2b2b2', env: 'default', sessionId: 'S1', idleWait: false })
      await ui.unmount()
    }
  })

  test('a group conflict names the blocking session and offers a lane', async ($, on) => {
    const w = world(on, {
      routes: {
        '/v1/accept': { ok: false, message: 'group conflict', blockedBy: { pid: 101, sessionId: 'S2', env: 'default', name: 'docs', cwd: 'C:\\work\\docs', group: 'Client' } },
      },
    })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'hints' })
    await ui.press({ key: 'ov-accept' })
    // Accepting opens the compact review first; nothing is sent before the person accepts.
    expect(w.routes()).not.toContain('/v1/accept')
    expect(await ui.find({ type: 'Text', text: /does not pin/ })).toBeDefined()
    // Accepting writes at once: no Wait for idle toggle that the engine would ignore.
    expect(await ui.find({ key: 'sw:idle' })).toBeUndefined()
    await ui.press({ key: 'sw-accept' })
    expect(await ui.find({ type: 'Text', text: /Session "docs" \(project C:\\work\\docs, group Client\) does not permit "personal"/ })).toBeDefined()
    expect(await ui.find({ key: 'cf-lanes' })).toBeDefined()
    await ui.unmount()
  })
})

describe('switch progress', () => {
  const transition = { id: 'tr-9', env: 'default', from: 'a1a1a1a1a1a1', to: 'b2b2b2b2b2b2', how: 'manual' as const, reason: 'manual', requestedAt: 1 }

  test('a held lock is reported from the failure code; the login is unchanged', async ($, on) => {
    const failedSwitch = { ...transition, state: 'failed' as const, failure: 'lock_held' as const, detail: 'refresh lock held 9 s' }
    const state: StateView = { ...STATE, envs: [{ ...STATE.envs[0]!, lastSwitch: failedSwitch }] }
    const w = world(on, { state, routes: { '/v1/switch': { ok: true, transition: { ...transition, state: 'preparing' } } } })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:accounts' })
    await ui.press({ key: 'acct:b2b2b2b2b2b2' })
    await ui.press({ key: 'ad-switch' })
    await ui.press({ key: 'sw-go' })
    // The engine's state now says the switch failed on a held lock.
    expect(await ui.find({ type: 'Text', text: /a Claude credential lock is still held; the switch did not apply and the login is unchanged/ })).toBeDefined()
    expect(await ui.find({ key: 'sp-cancel' })).toBeUndefined()
    await ui.unmount()
  })

  test('cancel after the write says "Switch already started; checking its state"', async ($, on) => {
    const state: StateView = { ...STATE, envs: [{ ...STATE.envs[0]!, transition: { ...transition, state: 'preparing' } }] }
    const w = world(on, { state, routes: { '/v1/transition/cancel': { ok: true, message: 'Switch already started; checking its state', started: true } } })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'ov-progress' })
    expect(await ui.find({ type: 'Text', text: /^preparing\.$/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /^Prepared/ })).toBeDefined()
    await ui.press({ key: 'sp-cancel' })
    expect(w.bodies('/v1/transition/cancel')).toEqual([{ id: 'tr-9' }])
    expect(await ui.find({ type: 'Text', text: /Switch already started; checking its state\./ })).toBeDefined()
    await ui.unmount()
  })
})

describe('groups', () => {
  test('Automatic needs its explicit approval; an Input creates a group', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gd-mode:automatic' })
    expect(await ui.find({ type: 'Text', text: /one-time approval: Save opens it/ })).toBeDefined()
    await ui.press({ key: 'gd-save' })
    expect(w.routes()).not.toContain('/v1/groups/mode')
    expect(await ui.find({ type: 'Text', text: /Approve Automatic for group Default\?/ })).toBeDefined()
    await ui.press({ key: 'au-approve' })
    expect(w.bodies('/v1/groups/mode')).toEqual([{ group: 'Default', mode: 'automatic', approveAutomatic: true }])

    await ui.press({ key: 'tab:groups' })
    await ui.input({ key: 'new-group', text: 'Team' })
    expect(w.bodies('/v1/groups/create')).toEqual([{ name: 'Team' }])
    await ui.unmount()
  })

  // The session runs in C:\work\app: an assignment for C:\work\ap does not cover it, while
  // C:\WORK\app (any case) does.
  for (const [path, covered] of [
    ['C:\\work\\ap', false],
    ['C:\\WORK\\app', true],
  ] as const) {
    test(`project assignment ${path} ${covered ? 'covers' : 'does not cover'} C:\\work\\app`, async ($, on) => {
      const state: StateView = {
        ...STATE,
        session: { ...STATE.session!, group: 'Default', groupSource: 'assigned' },
        projects: [{ path, group: 'Default' }],
      }
      const w = world(on, { state })
      await start($, w, true)
      await quay($, '')
      const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
      await ui.press({ key: 'tab:groups' })
      if (covered) {
        expect(await ui.find({ type: 'Text', text: /assigned: C:\\WORK\\app/ })).toBeDefined()
        await ui.press({ key: 'gr-unassign' })
        expect(w.bodies('/v1/projects/unassign')).toEqual([{ path }])
      } else {
        expect(await ui.find({ type: 'Text', text: /\(default group\)/ })).toBeDefined()
        expect(await ui.find({ key: 'gr-unassign' })).toBeUndefined()
      }
      await ui.unmount()
    })
  }

  test('mixed identities: membership is resent with acceptDisclosure only after approval', async ($, on) => {
    const w = world(on, {
      state: MIXED,
      routes: {
        '/v1/groups/members': (b: Record<string, unknown>) =>
          b.acceptDisclosure ? { ok: true } : { ok: false, needsDisclosure: true, disclosure: 'Group "Default" would mix two organizations and a personal account.' },
      },
    })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gm-add:c3c3c3c3c3c3' })
    expect(w.routes()).not.toContain('/v1/groups/members')
    await ui.press({ key: 'gd-save' })
    expect(await ui.find({ type: 'Text', text: /would mix two organizations/ })).toBeDefined()
    expect(w.bodies('/v1/groups/members').map(b => b.acceptDisclosure)).toEqual([false])
    // The approval is an explicit box, not the button alone.
    await ui.press({ key: 'dc-approve' })
    expect(w.bodies('/v1/groups/members').map(b => b.acceptDisclosure)).toEqual([false])
    expect(await ui.find({ type: 'Text', text: /client \(organization\)/ })).toBeDefined()
    await ui.press({ key: 'dc:approve' })
    await ui.press({ key: 'dc-approve' })
    expect(w.bodies('/v1/groups/members').map(b => b.acceptDisclosure)).toEqual([false, true])
    await ui.unmount()
  })

  test('mixed identities: the approval saves the removals of the draft too, and never names a leaving account', async ($, on) => {
    const w = world(on, {
      state: MIXED,
      routes: {
        '/v1/groups/members': (b: Record<string, unknown>) =>
          b.acceptDisclosure ? { ok: true } : { ok: false, needsDisclosure: true, disclosure: 'Group "Default" would mix two organizations.' },
      },
    })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gm-add:c3c3c3c3c3c3' })
    await ui.press({ key: 'gm-rm:b2b2b2b2b2b2' })
    await ui.press({ key: 'gd-save' })
    expect(await ui.find({ type: 'Text', text: /^Approve work \(.*\), client \(organization\) in Default\?$/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /personal \(personal\)/ })).toBeUndefined()
    await ui.press({ key: 'dc:approve' })
    await ui.press({ key: 'dc-approve' })
    expect(w.bodies('/v1/groups/members')).toEqual([
      { group: 'Default', add: ['c3c3c3c3c3c3'], remove: ['b2b2b2b2b2b2'], acceptDisclosure: false },
      { group: 'Default', add: ['c3c3c3c3c3c3'], remove: ['b2b2b2b2b2b2'], acceptDisclosure: true },
    ])
    await ui.unmount()
  })
})

describe('group editor: a draft with a what-if, saved in one step', () => {
  test('a preset is a draft: the what-if follows it, Revert drops it, Save sends it once', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    // Current settings: work (live, 91%) is past 85% in Suggest mode.
    expect(await ui.find({ type: 'Text', text: /^saved$/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /What if: work at 91% ≥ 85%: would suggest personal \(12%\)\./ })).toBeDefined()

    await ui.press({ key: 'gd-preset:late' })
    expect(await ui.find({ type: 'Text', text: /● 2 unsaved/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /threshold 85% → 95% · margin 10 → 5/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /What if: work at 91%, below 95%: stays/ })).toBeDefined()
    await ui.press({ key: 'gd-revert' })
    expect(await ui.find({ type: 'Text', text: /^saved$/ })).toBeDefined()

    // Only what differs is sent: Early's margin (10) is the current one.
    await ui.press({ key: 'gd-preset:early' })
    await ui.press({ key: 'gd-save' })
    expect(w.bodies('/v1/groups/tuning')).toEqual([{ group: 'Default', threshold: 75 }])
    expect(await ui.find({ type: 'Text', text: /Saved: switch point\./ })).toBeDefined()
    expect(w.routes()).not.toContain('/v1/groups/mode')
    await ui.unmount()
  })

  test('home, ranks and a removal go in one Save, in order; a bad number saves nothing', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gm-home:b2b2b2b2b2b2' })
    await ui.press({ key: 'gm-rank:a1a1a1a1a1a1:backup' })
    expect(await ui.find({ type: 'Text', text: /● 2 unsaved/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /What if: work at 91%: would suggest returning to home personal \(12%\)\./ })).toBeDefined()
    await ui.press({ key: 'gd-mode:manual' })
    expect(await ui.find({ type: 'Text', text: /What if: work at 91%: Manual: nothing moves by itself \(best: home personal \(12%\)\)\./ })).toBeDefined()
    await ui.press({ key: 'gd-mode:suggest' })

    // A threshold out of range: shown, and Save sends nothing at all.
    await ui.input({ key: 'gd:Default:thr', text: '150', kind: 'change' })
    expect(await ui.find({ type: 'Text', text: /Threshold is a percentage, 1-100\./ })).toBeDefined()
    await ui.press({ key: 'gd-save' })
    expect(w.routes().filter(r => r.startsWith('/v1/groups/'))).toEqual([])

    await ui.input({ key: 'gd:Default:thr', text: '', kind: 'change' })
    await ui.press({ key: 'gd-save' })
    expect(w.bodies('/v1/groups/preferred')).toEqual([{ group: 'Default', account: 'b2b2b2b2b2b2' }])
    expect(w.bodies('/v1/groups/rank')).toEqual([{ group: 'Default', account: 'a1a1a1a1a1a1', rank: 'backup' }])
    expect(w.routes().filter(r => r.startsWith('/v1/groups/'))).toEqual(['/v1/groups/preferred', '/v1/groups/rank'])
    await ui.unmount()
  })

  test('Remove is a draft too, with Keep to take it back', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gm-rm:b2b2b2b2b2b2' })
    expect(await ui.find({ type: 'Text', text: /^ REMOVING $/ })).toBeDefined()
    await ui.press({ key: 'gm-keep:b2b2b2b2b2b2' })
    expect(await ui.find({ type: 'Text', text: /^saved$/ })).toBeDefined()
    await ui.press({ key: 'gm-rm:b2b2b2b2b2b2' })
    await ui.press({ key: 'gd-save' })
    expect(w.bodies('/v1/groups/members')).toEqual([{ group: 'Default', add: [], remove: ['b2b2b2b2b2b2'], acceptDisclosure: false }])
    await ui.unmount()
  })

  test('What if: a draft that removes the live account says the group no longer moves it', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gm-rm:a1a1a1a1a1a1' })
    expect(await ui.find({ type: 'Text', text: /work is not in this group after Save: the group does not move it/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /would switch now|would suggest/ })).toBeUndefined()
    await ui.unmount()
  })
})

describe('group editor: review fixes', () => {
  test('a home among the removed accounts is no change; the rest still saves', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    // Preferred is the home in the engine: the rank buttons are Normal and Backup only.
    expect(await ui.find({ key: 'gm-rank:b2b2b2b2b2b2:preferred' })).toBeUndefined()
    await ui.press({ key: 'gm-home:b2b2b2b2b2b2' })
    await ui.press({ key: 'gm-rm:b2b2b2b2b2b2' })
    await ui.press({ key: 'gd-mode:manual' })
    expect(await ui.find({ type: 'Text', text: /^remove personal · mode Suggest → Manual$|mode Suggest → Manual · remove personal|remove personal/ })).toBeDefined()
    await ui.press({ key: 'gd-save' })
    expect(w.routes().filter(r => r.startsWith('/v1/groups/'))).toEqual(['/v1/groups/members', '/v1/groups/mode'])
    await ui.unmount()
  })

  test('going back to the current setting leaves no change behind', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gd-mode:automatic' })
    await ui.press({ key: 'gd-mode:suggest' })
    await ui.press({ key: 'gd-preset:late' })
    await ui.press({ key: 'gd-preset:balanced' })
    expect(await ui.find({ type: 'Text', text: /^saved$/ })).toBeDefined()
    await ui.press({ key: 'gd-back' })
    expect(await ui.find({ type: 'Text', text: /● unsaved/ })).toBeUndefined()
    expect(w.routes().filter(r => r.startsWith('/v1/groups/'))).toEqual([])
    await ui.unmount()
  })

  test('a refusal part-way says what was saved', async ($, on) => {
    const w = world(on, { routes: { '/v1/groups/preferred': refuse('invalid', 'the Preferred account must be a member of the group') } })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:groups' })
    await ui.press({ key: 'grp:Default' })
    await ui.press({ key: 'gd-preset:late' })
    await ui.press({ key: 'gm-home:b2b2b2b2b2b2' })
    await ui.press({ key: 'gd-save' })
    expect(w.bodies('/v1/groups/tuning')).toEqual([{ group: 'Default', threshold: 95, margin: 5 }])
    // The engine's reason, then what was saved before it.
    expect(await ui.find({ type: 'Text', text: /must be a member of the group.*Saved: switch point\. The rest stays unsaved\./ })).toBeDefined()
    await ui.unmount()
  })
})

describe('first use', () => {
  const FRESH: StateView = { ...STATE, onboarded: false, consents: {} }

  test('without the required consents, Continue does nothing and the engine stays off', async ($, on) => {
    const w = world(on, { down: true, start: 'no_consent', state: FRESH })
    await start($, w, true)
    expect(w.runs).toEqual([[ENGINE_EXE, 'start', '--if-consented']])
    expect(w.ui.filter(u => u.kind === 'ui.status').pop()?.text).toContain('not set up')
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    expect(await ui.find({ type: 'Text', text: /Shared login, shared effect/ })).toBeDefined()
    await ui.press({ key: 'welcome-continue' })
    expect(w.runs).toHaveLength(1)
    expect(w.routes()).not.toContain('/v1/onboarding')
    await ui.unmount()
  })

  test('Continue records each consent separately', async ($, on) => {
    const w = world(on, { down: true, start: 'started', state: FRESH })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'c:engineStart' })
    await ui.press({ key: 'c:terms' })
    await ui.press({ key: 'welcome-continue' })
    // Optional consents left alone are not sent: an explicit false would revoke them.
    expect(w.bodies('/v1/onboarding')).toEqual([{ consents: { engineStart: true, terms: true }, complete: true }])
    await ui.unmount()
  })

  const GIVEN: StateView = { ...STATE, onboarded: false, consents: { engineStart: 1, signinStartup: 1, credentialStorage: 1, terms: 1 } }

  test('Welcome starts from the consents already given; Continue revokes nothing', async ($, on) => {
    const w = world(on, { state: GIVEN })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    for (const key of ['c:engineStart', 'c:signinStartup', 'c:credentialStorage', 'c:terms']) {
      expect((await ui.find({ key }))?.text).toMatch(/^\[x\] /)
    }
    await ui.press({ key: 'welcome-continue' })
    expect(w.bodies('/v1/onboarding')).toEqual([{ consents: { engineStart: true, terms: true }, complete: true }])
    await ui.unmount()
  })

  test('unticking a consent already given revokes only that one', async ($, on) => {
    const w = world(on, { state: GIVEN })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'c:signinStartup' })
    expect((await ui.find({ key: 'c:signinStartup' }))?.text).toMatch(/^\[ \] /)
    await ui.press({ key: 'welcome-continue' })
    expect(w.bodies('/v1/onboarding')).toEqual([{ consents: { engineStart: true, terms: true, signinStartup: false }, complete: true }])
    await ui.unmount()
  })

  test('registering into a mixed group shows the disclosure, then resends with acceptDisclosure', async ($, on) => {
    const unknownLive: StateView = { ...STATE, envs: [{ ...STATE.envs[0]!, live: { account: 'c3c3c3c3c3c3', known: false } }] }
    const w = world(on, {
      state: unknownLive,
      routes: {
        '/v1/accounts/register': (b: Record<string, unknown>) =>
          b.acceptDisclosure ? { id: 'c3c3c3c3c3c3', label: 'client', kind: 'organization' } : refuse('needs_disclosure', 'Group "Default" would mix two organizations.'),
      },
    })
    await start($, w, true)
    await quay($, 'register')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    // The vault consent was given once already: Enter on the name saves.
    expect(await ui.find({ key: 'reg:consent' })).toBeUndefined()
    await ui.input({ key: 'reg:label', text: 'client' })
    expect(await ui.find({ type: 'Text', text: /would mix two organizations/ })).toBeDefined()
    expect(w.bodies('/v1/accounts/register').map(b => b.acceptDisclosure)).toEqual([false])
    await ui.press({ key: 'dc:approve' })
    await ui.press({ key: 'dc-approve' })
    expect(w.bodies('/v1/accounts/register')[1]).toMatchObject({ label: 'client', group: 'Default', acceptDisclosure: true })
    await ui.unmount()
  })
})

describe('trust and settings', () => {
  test('the managed-login exception names the organization and needs the typed acknowledgment', async ($, on) => {
    const state: StateView = {
      ...STATE,
      envs: [{ ...STATE.envs[0]!, managed: { forceOrg: ['0f0f0f0f0f0f'], sources: ['registry:HKLM'] }, managedOrgNames: ['Acme Corp'] }],
    }
    const w = world(on, { state })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:settings' })
    await ui.press({ key: 'se-dorg' })
    expect(await ui.find({ type: 'Text', text: /Acme Corp \(#0f0f0f0f0f0f\) enforces/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /can violate your employment or organization policy/ })).toBeDefined()
    await ui.input({ key: 'dorg:ack', text: 'yes' })
    await ui.press({ key: 'dorg-enable' })
    expect(w.routes()).not.toContain('/v1/policy/dorg')
    await ui.input({ key: 'dorg:ack', text: 'I accept the risk for Acme Corp' })
    await ui.press({ key: 'dorg-enable' })
    // The phrase alone is not enough: the risk box is a separate, explicit step.
    expect(w.routes()).not.toContain('/v1/policy/dorg')
    await ui.press({ key: 'dorg:understand' })
    await ui.press({ key: 'dorg-enable' })
    // The engine records the organization by its hash; the name is for the person.
    expect(w.bodies('/v1/policy/dorg')).toEqual([{ enable: true, confirmOrg: '0f0f0f0f0f0f', acknowledge: 'I accept the risk for Acme Corp' }])
    await ui.unmount()
  })

  test('settings show the integrity line, version and hash from the engine', async ($, on) => {
    const w = world(on)
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    await ui.press({ key: 'tab:settings' })
    // Integrity and the update command are details: shown with hints on.
    expect(await ui.find({ type: 'Text', text: /Integrity:/ })).toBeUndefined()
    await ui.press({ key: 'hints' })
    expect(await ui.find({ type: 'Text', text: /Integrity: not code-signed; verify with SHA256SUMS · version 0\.1\.0 · SHA-256 ab12cd34/ })).toBeDefined()
    expect(await ui.find({ type: 'Text', text: /quayflow update/ })).toBeDefined()
    await ui.unmount()
  })
})

describe('usage is shown only while current', () => {
  // personal's last reading is old: no figure for it anywhere, and one engine read is asked for.
  const STALE: StateView = {
    ...STATE,
    accounts: STATE.accounts.map(a => (a.id === 'b2b2b2b2b2b2' ? { ...a, usage: { ...a.usage!, fresh: false, ageS: 39_600 } } : a)),
  }

  test('a stale account shows no percentage; the pane asks for one fresh read', async ($, on) => {
    const w = world(on, { state: STALE })
    await start($, w, true)
    await quay($, '')
    const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
    // The fleet chart draws no column for it, and says why in words.
    expect(await ui.find({ type: 'Text', text: /personal: (reading|usage unknown)/ })).toBeDefined()
    expect(await ui.find({ type: 'Raster' })).toBeDefined()
    await ui.press({ key: 'tab:accounts' })
    expect((await ui.find({ key: 'fleet:b2b2b2b2b2b2' }))?.text).not.toMatch(/\d+%/)
    await ui.press({ key: 'acct:b2b2b2b2b2b2' })
    expect(await ui.find({ type: 'Text', text: /^12%$|^3%$/ })).toBeUndefined()
    // Opening the pane and the Accounts tab asked once, not on every draw.
    expect(w.routes().filter(r => r === '/v1/poll')).toHaveLength(1)
    await ui.unmount()
  })
})
