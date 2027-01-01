import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { parseManifest, bindManifest } from './manifest.mts'
import { simulate } from './simulator.mts'
import plugin from '../plugins/follow-ups/index.mts'

const read = file => readFileSync(new URL(file, import.meta.url), 'utf8')
const { hostVersion, invalidOverrides, headers, traces } = JSON.parse(read('conformance.json'))
const manifest = parseManifest(read('../plugins/follow-ups/manifest.json'), hostVersion)

test('static v1 manifest rejects incompatible or invalid declarations', () => {
  for (const patch of invalidOverrides)
    assert.throws(() => parseManifest(JSON.stringify({ ...manifest, ...patch }), hostVersion),
      /Invalid manifest/, JSON.stringify(patch))
  assert.deepEqual(parseManifest(JSON.stringify(manifest), '0.10.0'), manifest)
})

test('Follow-ups matches static metadata before activation and only exposes declared UI', () => {
  let activated = false
  const changed = { ...plugin, activate() { activated = true; return {} } }
  for (const patch of [{ permissions: [] }, { events: [] }, { preferences: {} }, { id: 'other.example' }])
    assert.throws(() => simulate(bindManifest(manifest, { ...changed, ...patch })), /Invalid manifest/)
  assert.equal(activated, false)
  assert.throws(() => simulate(bindManifest({ ...manifest, views: [] }, plugin)), /views/)
  const bound = bindManifest(manifest, plugin)
  const { ui } = simulate(bound)
  assert.deepEqual(Object.keys(ui.messageActions), manifest.messageActions)
  assert.deepEqual(Object.keys(ui.sidebar.views), manifest.views)
  assert.equal(simulate(bound, { sidebar: false }).ui.sidebar, undefined)
})

test('event boundaries preserve the accepted snapshot and deduplicate per account', async () => {
  const observed = []
  let hold = false
  const app = simulate({ ...plugin, permissions: ['mail.headers', 'send.cancel'],
    events: ['beforeSend', 'afterSend', 'beforeReceive', 'afterReceive'],
    activate: () => ({ hooks: {
      beforeSend(mail) { mail.to.length = 0; if (hold) return { cancel: 'Review' } },
      afterSend(mail) { observed.push(mail) },
      beforeReceive(mail) { mail.subject = '' },
      afterReceive(mail) { observed.push(mail) }
    } }) })
  await app.start()
  assert.deepEqual(app.trace.splice(0), ['beforeStartup', 'afterStartup'])
  const outgoing = structuredClone(headers)
  await app.send(outgoing, async () => { outgoing.to.length = 0 })
  assert.deepEqual(app.trace.splice(0), traces.accepted)
  assert.deepEqual(observed.pop(), headers)
  await assert.rejects(app.send(headers, async () => { throw Error('offline') }), /offline/)
  assert.deepEqual(app.trace.splice(0), traces.transportFailure)
  hold = true
  await app.send(headers, async () => assert.fail())
  assert.deepEqual(app.trace.splice(0), traces.held)
  const incoming = structuredClone(headers)
  const pending = app.receive(incoming)
  incoming.subject = 'changed'
  await pending
  assert.deepEqual(observed.pop(), headers)
  assert.deepEqual(app.trace.splice(0), traces.incoming)
  await app.receive(headers)
  assert.deepEqual(app.trace.splice(0), traces.duplicate)
  await app.receive({ ...headers, account: 'home' })
  assert.deepEqual(app.trace.splice(0), traces.incoming)
  await app.shutdown()
  assert.deepEqual(app.trace, traces.shutdown)
  assert.deepEqual(app.errors, [])
})

test('published editor schema stays synchronized with v1 declarations', async () => {
  const { manifestSchema } = await import('./manifest.mts')
  assert.deepEqual(JSON.parse(read('manifest.schema.json')), manifestSchema)
})

test('mailbox macros are ordered, declared and limited to supported actions', () => {
  const check = macros => parseManifest(JSON.stringify({ ...manifest, messageActions: ['file'], macros }), hostVersion)
  const steps = ['travel', 'read', 'archive']
  assert.deepEqual(check({ file: steps }).macros.file, steps)
  for (const invalid of [{ unknown: steps }, { file: [] }, { file: ['script'] },
    { file: ['star', 'unstar'] }, { file: ['snoozeDay', 'archive'] }, { file: ['archive', 'read'] }])
    assert.throws(() => check(invalid), /macros/)
})
