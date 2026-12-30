import test from 'node:test'
import assert from 'node:assert/strict'
import { simulate } from './simulator.mts'

const plugin = {
  apiVersion: 1, id: 'test.observer', name: 'Observer', version: '1.0.0',
  permissions: ['mail.headers'], preferences: {}
}

const now = new Date(2026, 11, 28, 10).getTime()
const mail = { account: 'work', thread: 'a', id: '1', from: 'maya@example.com',
  to: ['alex@example.com'], subject: 'Winter field notes', timestamp: now }

test('beforeSend can stop transport only with declared access', async () => {
  const guard = { ...plugin, events: ['beforeSend'],
    activate: () => ({ hooks: { beforeSend: () => ({ cancel: 'Missing subject' }) } }) }
  const denied = simulate(guard)
  await denied.start()
  await assert.rejects(denied.send(mail), /send.cancel/)
  const allowed = simulate({ ...guard, permissions: ['send.cancel', 'mail.headers'] })
  await allowed.start()
  assert.deepEqual(await allowed.send(mail, async () => assert.fail()), { sent: false, reason: 'Missing subject' })
})

test('observer errors do not lose mail or interrupt shutdown', async () => {
  const calls = []
  const app = simulate({ ...plugin, events: ['beforeReceive','afterReceive','beforeShutdown','afterShutdown'],
    activate: () => ({ hooks: {
      beforeReceive() { throw Error('broken') },
      afterReceive() { calls.push('received') },
      beforeShutdown() { calls.push('closing') },
      afterShutdown() { calls.push('closed') }
    } }) })
  await app.start()
  await app.receive(mail)
  await app.shutdown()
  assert.equal(app.errors.length, 1)
  assert.deepEqual(calls, ['received','closing','closed'])
})

test('activation cannot expand grants or replace a registered send guard', async () => {
  const permissions = ['mail.headers']
  const hooks = { beforeSend: () => ({ cancel: 'Hold' }) }
  let storage
  const host = simulate({ ...plugin, permissions, events: ['beforeSend'],
    activate(ctx) {
      storage = ctx.storage
      permissions.push('storage', 'send.cancel')
      return { hooks }
    }
  })
  await host.start()
  assert.throws(() => storage.set('key', true), /Missing permission: storage/)
  delete hooks.beforeSend
  await assert.rejects(host.send(mail, async () => assert.fail('guard removed')), /send.cancel/)
})

test('only hooks declared before activation can receive mail', async () => {
  const events = []
  assert.throws(() => simulate({ ...plugin, events, activate() {
    events.push('afterSend')
    return { hooks: { afterSend() {} } }
  } }), /Undeclared event/)
  const calls = []
  const hooks = {}
  const host = simulate({ ...plugin, events: [], activate: () => ({ hooks }) })
  hooks.afterReceive = () => calls.push('unexpected')
  await host.start()
  await host.receive(mail)
  assert.deepEqual(calls, [])
})

import fixtures from './conformance.json' with { type: 'json' }
test('committed events identify replay, separate acceptances and account boundaries', async () => {
  const observed = []
  const capture = (_, event) => { observed.push(event) }
  const start = async () => {
    const app = simulate({ ...plugin, events: ['afterSend', 'afterReceive'],
      activate: () => ({ hooks: { afterSend: capture, afterReceive: capture } }) })
    await app.start()
    return app
  }
  const a = await start()
  await a.receive(fixtures.headers)
  assert.deepEqual(observed[0], fixtures.committed)
  assert.ok(Object.isFrozen(observed[0]))
  await a.accepted(fixtures.headers, 'm1')
  assert.deepEqual(observed[1], fixtures.accepted)
  assert.ok(Object.isFrozen(observed[1]))
  const b = await start()
  await b.accepted(fixtures.headers, 'm1')
  assert.deepEqual(observed[1], observed[2])
  await b.accepted({ ...fixtures.headers, account: 'home' }, 'm1')
  await b.send(fixtures.headers)
  await b.send(fixtures.headers)
  assert.equal(new Set(observed.map(e => e.id)).size, 5)
})

test('acceptance acknowledges only a completed observer under a current grant', async () => {
  const grant = new AbortController()
  let attempts = 0
  const app = simulate({ ...plugin, events: ['afterSend'], activate: () => ({ hooks: {
    async afterSend() {
      if (++attempts === 1) throw Error('transient')
      if (attempts === 3) grant.abort()
    }
  } }) }, {}, grant.signal)
  await app.start()
  assert.equal(await app.accepted(mail, 'one'), false)
  assert.equal(app.errors.length, 1)
  assert.equal(await app.accepted(mail, 'one'), true)
  assert.equal(await app.accepted(mail, 'two'), false)
  assert.equal(await app.accepted(mail, 'two'), false)
  assert.equal(attempts, 3)
})
