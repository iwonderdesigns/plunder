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

test('recurring approval binds a revision and retries only the confirmed follow-on action', () => {
  const host = new Scenario(approval)
  const review = host.queue(work, mail)
  const due = { ...work, series: 'weekly', at: 1, revision: 1, action: 'archive' }
  let ledger = {}
  const step = (name, patch = {}) => {
    ledger = JSON.parse(JSON.stringify(advanceSend(ledger, { ...due, ...patch }, name, review)))
  }
  step('approve')
  for (const patch of [{ at: 2 }, { revision: 2 }, { action: 'move' }])
    assert.throws(() => step('submit', patch), /Review/)
  step('submit')
  assert.throws(() => step('finish'), /Review/)
  assert.throws(() => step('submit'), /Review/)
  step('confirm')
  assert.throws(() => step('submit'), /Review/)
  step('finish')
  assert.throws(() => step('finish'), /Review/)
  assert.throws(() => step('approve', { revision: 2 }), /Review/)
  step('approve', { at: 2 })
  host.revoke()
  assert.throws(() => step('submit', { at: 2 }), /Scope/)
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
