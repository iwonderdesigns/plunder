import test from 'node:test'
import assert from 'node:assert/strict'
import { simulate } from './simulator.mts'
import plugin from '../plugins/follow-ups/index.mts'

const now = new Date(2026, 11, 28, 10).getTime()
const mail = { account: 'work', thread: 'a', id: '1', from: 'maya@example.com',
  to: ['alex@example.com'], subject: 'Winter field notes', timestamp: now }

test('message action, sidebar, rescheduling and matching replies', async () => {
  const app = simulate(plugin)
  await app.start()
  const { today, upcoming, completed } = app.ui.sidebar.views
  await app.ui.messageActions.remind.run(mail, { time: now + 60000 })
  const [row] = today.rows(now)
  today.actions.reschedule(row.id, now + 86400000)
  assert.equal(today.rows(now).length, 0)
  const reply = { ...mail, timestamp: now + 1 }
  await app.receive({ ...reply, id: '2', account: 'personal' })
  await app.receive({ ...reply, id: '3', from: 'other@example.com' })
  await app.receive({ ...reply, id: '4', thread: 'b' })
  await app.receive(mail)
  assert.equal(upcoming.rows(now).length, 1)
  await app.receive({ ...reply, id: '5' })
  assert.equal(completed.rows(now)[0].id, row.id)
  assert.deepEqual(app.errors, [])
})

test('automatic reminders, deduplication and lifecycle order', async () => {
  const app = simulate(plugin, { automatic: true, action: false })
  assert.equal(app.ui.messageActions, undefined)
  await app.start()
  await app.send(mail)
  assert.equal(app.ui.sidebar.views.upcoming.rows(now)[0].time, new Date(2026,11,29,9).getTime())
  await app.receive(mail)
  await app.receive(mail)
  await app.shutdown()
  assert.deepEqual(app.trace, ['beforeStartup','afterStartup','beforeSend','afterSend',
    'beforeReceive','stored','afterReceive','beforeShutdown','servicesClosed','afterShutdown'])
  await assert.rejects(app.send(mail), /closed/)
})

test('a failed transport never schedules a reminder', async () => {
  const app = simulate(plugin, { automatic: true })
  await app.start()
  await assert.rejects(app.send(mail, async () => { throw Error('offline') }), /offline/)
  assert.equal(app.trace.includes('afterSend'), false)
  assert.deepEqual(app.ui.sidebar.views.upcoming.rows(now), [])
})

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
