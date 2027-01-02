import test from 'node:test'
import assert from 'node:assert/strict'
import { Scenario } from './scenario.mts'
import { simulate } from './simulator.mts'
import fixtures from './conformance.json' with { type: 'json' }

const work = { plugin: 'example.rules', account: 'work' }
const home = { ...work, account: 'home' }
const approval = { ...work, domains: ['files.example.invalid'],
  commands: [{ executable: 'fixture-editor', args: ['--stdin'] }], recipients: fixtures.headers.to }
const mail = { to: fixtures.headers.to, cc: [], bcc: [], generatedBy: [] }

test('every hop, argument and recipient is checked at its scope, including queued work', () => {
  const host = new Scenario(approval)
  const url = 'https://files.example.invalid/'
  assert.equal(host.destination(work, [url, '/next']), url + 'next')
  for (const redirect of ['//other.invalid/', 'http://files.example.invalid', url.replace('invalid/', 'invalid:8443/')])
    assert.throws(() => host.destination(work, [url, redirect]), /denied/)
  assert.throws(() => host.command(home, 'fixture-editor', ['--stdin']), /Scope/)
  assert.throws(() => host.command(work, 'fixture-editor', ['--stdin', 'extra']), /Command/)
  assert.throws(() => host.queue({ ...work, plugin: 'other' }, mail), /Scope/)
  for (const key of ['to','cc','bcc'])
    assert.throws(() => host.queue(work, { ...mail, [key]: ['other@example.invalid'] }), /Recipient/)
  const dispatch = host.queue(work, mail)
  assert.throws(() => host.queue(work, { ...mail, generatedBy: dispatch() }), /loop/)
  host.revoke()
  assert.throws(dispatch, /Scope/)
})

test('mail.headers excludes blind recipients, bodies and arbitrary extra properties', async () => {
  let observed
  const app = simulate({ apiVersion: 1, permissions: ['mail.headers'], events: ['afterReceive'],
    preferences: {}, activate: () => ({ hooks: { afterReceive(mail) { observed = mail } } }) })
  await app.start()
  await app.receive({ ...fixtures.headers, bcc: ['other@example.invalid'], body: 'fixture' })
  assert.deepEqual(observed, fixtures.headers)
  await app.shutdown()
})

import { protect, dashboard, selectAlias } from './privacy.mts'
test('alias availability and optional privacy reporting follow the owning account', () => {
  const aliases = ['alias@example.invalid']
  const ids = ['home','work'].map(account => ({ account, address: aliases[0], enabled: true }))
  const host = new Scenario({ ...work, aliases, reporting: true })
  const select = () => selectAlias(host, work, aliases[0], ids)
  assert.equal(select(), aliases[0])
  ids[1].enabled = false
  assert.throws(select, /unavailable/)
  const protectWork = () => protect('work', '1', 2, 1)
  const events = [...protectWork().findings, ...protectWork().findings,
    ...protect('home', '2', 1, 1).findings, { account: 'work', id: '2', kind: 'suspicious' }]
  assert.deepEqual(dashboard(host, work, events), { remote: 1, tracker: 1, suspicious: 0 })
  assert.equal(dashboard(new Scenario({ ...work, reporting: true, securityFindings: true }), work, events).suspicious, 1)
  assert.throws(() => dashboard(host, home, events), /Scope/)
  host.revoke()
  assert.throws(() => dashboard(host, work, events), /Scope/)
  assert.equal(protectWork().blocked, 3)
})

import { browse, uploadPlan, snippet, advanceSend } from './composition.mts'
const parts = [
  { account: 'work', id: '1', name: 'sample.txt', local: true, decrypted: false },
  { account: 'work', id: '2', name: 'encrypted.txt', local: true, decrypted: true },
  { account: 'work', id: '3', name: 'remote.txt', local: false, decrypted: false },
  { account: 'home', id: '4', name: 'personal.txt', local: true, decrypted: false }
]
test('snippet expansion is literal and uploading requires separate consent and a local part', () => {
  assert.equal(snippet('Hi {{name}}', { name: '{{other}}' }), 'Hi {{other}}')
  assert.throws(() => snippet('{{missing}}', {}), /Missing/)
  const url = 'https://files.example.invalid/'
  const host = new Scenario({ ...approval, attachments: true })
  assert.deepEqual(browse(host, work, parts).map(p => p.id), ['1','3'])
  assert.throws(() => uploadPlan(host, work, parts, '1', [url]), /denied/)
  const allowed = new Scenario({ ...approval, attachments: true, upload: true })
  assert.equal(uploadPlan(allowed, work, parts, '1', [url]).destination, url)
  for (const id of ['2','3','4']) assert.throws(() => uploadPlan(allowed, work, parts, id, [url]), /denied/)
  assert.throws(() => uploadPlan(allowed, work, parts, '1', [url, '//other.invalid']), /Destination/)
})

test('recurring approval binds a revision and retries only the confirmed follow-on action', async () => {
  const host = new Scenario(approval)
  const review = host.queue(work, mail)
  const due = { ...work, series: 'weekly', at: 1, revision: 1, action: 'archive' }
  let ledger = {}
  const step = async (name, patch = {}, dispatch = review) => {
    ledger = JSON.parse(JSON.stringify(await advanceSend(ledger, { ...due, ...patch }, name, dispatch)))
  }
  for (const patch of [{ at: NaN }, { at: Infinity }, { revision: -1 }, { series: '' }])
    await assert.rejects(step('approve', patch), /Review/)
  await step('approve')
  const redirected = host.queue(work, { ...mail, to: [], bcc: mail.to })
  await assert.rejects(step('submit', {}, redirected), /Review/)
  assert.ok(!JSON.stringify(ledger).includes(mail.to[0]))
  for (const patch of [{ at: 2 }, { revision: 2 }, { action: 'move' }])
    await assert.rejects(step('submit', patch), /Review/)
  await step('submit')
  await assert.rejects(step('finish'), /Review/)
  await assert.rejects(step('submit'), /Review/)
  await step('confirm')
  await assert.rejects(step('submit'), /Review/)
  await step('finish')
  await assert.rejects(step('finish'), /Review/)
  await assert.rejects(step('approve', { revision: 2 }), /Review/)
  await step('approve', { at: 2 })
  host.revoke()
  await assert.rejects(step('submit', { at: 2 }), /Scope/)
})

import { ocrPlan } from './search.mts'
test('OCR needs separate consent, local content and a fresh grant for decrypted files', () => {
  const host = new Scenario({ ...work, attachments: true })
  assert.throws(() => ocrPlan(host, work, parts), /OCR/)
  const grant = { ...work, attachments: true, ocr: true }
  assert.deepEqual(ocrPlan(new Scenario(grant), work, parts), ['1'])
  const expanded = new Scenario({ ...grant, decrypted: true })
  assert.deepEqual(ocrPlan(expanded, work, parts), ['1', '2'])
  expanded.revoke()
  assert.throws(() => ocrPlan(expanded, work, parts), /Scope/)
})

import { editor, Commands } from './commands.mts'
test('editor proposals bind the original content, revision, account and command approval', () => {
  const grant = { ...approval, draftRead: true, draftWrite: true }
  const host = new Scenario(grant)
  const draft = { account: 'work', id: '1', revision: 4, body: 'Fixture' }
  const open = h => editor(h, work, draft, 'fixture-editor', ['--stdin'])
  assert.throws(() => open(new Scenario(approval)), /Draft access/)
  const session = open(host)
  const text = session.text + ' edited'
  for (const patch of [{ account: 'home' }, { id: '2' }, { body: 'replacement' }, { revision: 5 }])
    assert.throws(() => session.apply({ ...draft, ...patch }, text), /Stale/)
  assert.deepEqual(session.apply(draft, text), { ...draft, revision: 5, body: text })
  assert.throws(() => session.apply(draft, 'replayed'), /Stale/)
  const pending = open(host)
  host.revoke()
  assert.throws(() => pending.apply(draft, text), /Scope/)
})

test('macro previews recheck permissions, choose one route and remove commands on disable', () => {
  const host = new Scenario({ ...approval, mailActions: ['archive', 'markRead'] })
  const registry = new Commands(host, work)
  const actions = [{ kind: 'archive' }, { kind: 'markRead' }]
  const script = { kind: 'script', ...approval.commands[0] }
  assert.throws(() => registry.register('bad', [{ ...script, args: ['other'] }]), /Command/)
  assert.throws(() => registry.register('text', [{ kind: 'type', text: 'fixture' }]), /Unsupported/)
  registry.register('sort', actions)
  registry.register('custom', [...actions, script])
  const all = ['archive','markRead','script']
  assert.equal(registry.preview('sort', 'work', all).route, 'provider')
  assert.equal(registry.preview('sort', 'work', ['archive']).route, 'local')
  assert.deepEqual(registry.preview('custom', 'work', all), { route: 'local', steps: all })
  assert.throws(() => registry.preview('sort', 'home', all), /Scope/)
  host.revoke()
  assert.throws(() => registry.preview('custom', 'work', all), /Scope/)
  registry.disable()
  assert.throws(() => registry.preview('sort', 'work', all), /Missing/)
})

test('queued mail rejects malformed lists, duplicate recipients and invalid provenance', () => {
  const host = new Scenario(approval)
  const [address] = mail.to
  for (const patch of [{ cc: [address] }, { bcc: [address] }, { to: [address, address] },
    { cc: '' }, { bcc: [], to: [] }])
    assert.throws(() => host.queue(work, { ...mail, ...patch }), /Recipient/)
  for (const generatedBy of ['', [null], [''], ['other', 'other'], ['a','b','c','d']])
    assert.throws(() => host.queue(work, { ...mail, generatedBy }), /loop/)
})

test('queued aliases require a current account identity and separate recurring approval', async () => {
  const aliases = ['first@example.invalid', 'second@example.invalid']
  const host = new Scenario({ ...approval, aliases })
  const ids = aliases.map(address => ({ account: 'work', address, enabled: true }))
  host.updateIdentities(ids)
  const first = host.queue(work, { ...mail, alias: aliases[0] })
  const other = host.queue(work, { ...mail, alias: aliases[1] })
  const due = { ...work, series: 'monthly', at: 1, revision: 1, action: 'archive' }
  const ledger = await advanceSend({}, due, 'approve', first)
  await assert.rejects(advanceSend(ledger, due, 'submit', other), /Review/)
  host.updateIdentities([{ ...ids[0], account: 'home' }, { ...ids[0], enabled: false }, ids[1]])
  await assert.rejects(advanceSend(ledger, due, 'submit', first), /Alias/)
  assert.deepEqual(other(), [work.plugin])
})

test('selection review pins exact script arguments, checks approval and stops on removal', async () => {
  const registry = new Commands(new Scenario({ ...approval, mailActions: ['markRead'] }), work)
  const script = { kind: 'script', ...approval.commands[0] }
  registry.register('custom', [{ kind: 'markRead' }, script])
  const review = (ids = ['a', 'b']) => registry.review('custom', 'work', ['markRead'], ids)
  assert.throws(() => review(['a', 'a']), /selection/)
  const { plan, simulate } = review()
  assert.equal(plan.route, 'local')
  assert.deepEqual(plan.steps[1], script)
  plan.ids.reverse()
  plan.steps[1].args[0] = '--changed'
  const calls = []
  const stop = new AbortController()
  const apply = async (step, target) => {
    calls.push([step, target])
    if (step.kind === 'script') stop.abort()
  }
  await assert.rejects(simulate(false, apply), /Approval/)
  assert.deepEqual(calls, [])
  assert.deepEqual(await simulate(true, apply, stop.signal), { completed: 1, stopped: true })
  assert.deepEqual(calls, [[{ kind: 'markRead' }, 'a'], [{ kind: 'markRead' }, 'b'], [script, 'a']])
  await assert.rejects(simulate(true, apply), /Approval/)
  await assert.rejects(review().simulate(true, async () => registry.disable()), /Missing/)
})
