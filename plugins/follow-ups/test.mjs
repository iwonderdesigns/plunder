import test from 'node:test'
import assert from 'node:assert/strict'
import { simulate } from '../../sdk/simulator.mts'
import plugin from './index.mts'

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

test('explicit Waiting for choices survive automatic tracking and replay', async () => {
  const app = simulate(plugin, { automatic: true })
  await app.start()
  const due = now + 60000
  await app.ui.messageActions.remind.run(mail, { time: due, checked: false })
  const sent = { ...mail, to: [mail.from, mail.from] }
  await app.send(sent)
  await app.send(sent)
  await app.receive({ ...mail, id: 'reply', timestamp: now + 1 })
  const { today, upcoming, completed } = app.ui.sidebar.views
  assert.deepEqual(today.rows(now).map(r => r.time), [due])
  assert.deepEqual(upcoming.rows(now), [])
  assert.deepEqual(completed.rows(now), [])
  await app.shutdown()
})

test('a delayed reply cannot clear a newer request in the same thread', async () => {
  const app = simulate(plugin, { automatic: true })
  await app.start()
  const { upcoming, completed } = app.ui.sidebar.views
  await app.send(mail)
  const [original] = upcoming.rows(now)
  await app.send({ ...mail, id: 'second', timestamp: now + 20 })
  await app.accepted(mail, 'old-receipt')
  const reply = { ...mail, from: mail.to[0], id: 'late', timestamp: now + 10 }
  await app.receive(reply)
  assert.deepEqual(upcoming.rows(now).map(row => row.time), [original.time])
  await app.receive({ ...reply, id: 'new', timestamp: now + 30 })
  assert.deepEqual(completed.rows(now).map(row => row.id), [original.id])
  await app.shutdown()
})
