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
