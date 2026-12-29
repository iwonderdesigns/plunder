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
