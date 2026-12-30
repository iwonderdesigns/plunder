import test from 'node:test'
import assert from 'node:assert/strict'
import { Broker } from './broker.mts'
import fixtures from './conformance.json' with { type: 'json' }

test('concurrent observers serialize each account, drop revoked work and reject upgrades', async () => {
  const broker = new Broker()
  const log = []
  let release
  const barrier = new Promise(resolve => { release = resolve })
  const enable = (id, scope, extra = {}) => {
    const plugin = { apiVersion: 1, id, name: id, version: '1.0.0', permissions: ['mail.headers'],
      events: ['afterReceive'], preferences: {}, ...extra, activate: () => ({ hooks: {
        async afterReceive(mail) {
          log.push([id, mail.account, mail.id])
          if (id === 'test.a' && mail.account === 'work') await barrier
        }
      } }) }
    return broker.enable(JSON.stringify({ ...plugin, author: 'Fixture', minimumHost: '0.1.0',
      entry: 'bundle.js', views: [], messageActions: [], strings: {}, resources: [] }),
      plugin, scope, ['mail.headers'], 'Ctrl+K')
  }
  await Promise.all([enable('test.a', 'work'), enable('test.b', 'work'), enable('test.a', 'home')])
  assert.throws(() => broker.shortcut('work', 'Ctrl+K'), /conflict/)
  const first = broker.receive(fixtures.headers)
  const second = broker.receive({ ...fixtures.headers, id: 'm2' })
  await broker.receive({ ...fixtures.headers, account: 'home' })
  const revoked = broker.revoke('test.a', 'work')
  release()
  await Promise.all([first, second, revoked])
  assert.deepEqual(log.filter(([id]) => id === 'test.a'), [['test.a','work','m1'], ['test.a','home','m1']])
  assert.deepEqual(log.filter(([id]) => id === 'test.b'), [['test.b','work','m1'], ['test.b','work','m2']])
  assert.equal(broker.shortcut('work', 'Ctrl+K'), 'test.b')
  await assert.rejects(enable('test.a', 'work', { permissions: ['mail.headers','storage'] }), /Review/)
  await assert.rejects(enable('test.a', 'work', { apiVersion: 2 }), /apiVersion/)
  await broker.revoke('test.b', 'work')
  await broker.revoke('test.a', 'home')
})

test('checks run in ID order, guard failures hold sending and receipt still works', async () => {
  const broker = new Broker()
  const log = []
  let outcome
  const enable = async id => {
    const plugin = { apiVersion: 1, id, name: id, version: '1.0.0',
      permissions: ['mail.headers', 'send.cancel'], preferences: {},
      events: ['beforeSend','afterSend','afterReceive'],
      activate: () => ({ hooks: {
        beforeSend() { log.push(id); if (id === 'test.a') return outcome?.() },
        afterSend() { log.push('sent ' + id) },
        afterReceive() { log.push('received ' + id) }
      } }) }
    const manifest = { ...plugin, author: 'Fixture', minimumHost: '0.1.0',
      entry: 'bundle.js', views: [], messageActions: [], strings: {}, resources: [] }
    await broker.enable(JSON.stringify(manifest), plugin, 'work', plugin.permissions)
  }
  await enable('test.b')
  await enable('test.a')
  const send = () => broker.send(fixtures.headers, ['test.a'], async () => { log.push('transport') })
  outcome = () => ({ cancel: 'Review' })
  assert.deepEqual(await send(), { sent: false, reason: 'Review' })
  assert.deepEqual(log.splice(0), ['test.a'])
  outcome = () => { throw Error('offline') }
  await assert.rejects(send, /offline/)
  outcome = () => false
  await assert.rejects(send, /Invalid send decision/)
  await broker.receive(fixtures.headers)
  assert.deepEqual(log.splice(0), ['test.a','test.a','received test.a','received test.b'])
  outcome = undefined
  await send()
  assert.deepEqual(log.splice(0), ['test.a','test.b','transport','sent test.a','sent test.b'])
  let revoked
  outcome = () => { revoked = broker.revoke('test.a', 'work') }
  await assert.rejects(send, /grants changed/)
  await revoked
  await assert.rejects(send, /unavailable/)
  assert.ok(!log.includes('transport'))
  await broker.revoke('test.b', 'work')
})

test('delayed revisions bind the original grants and rerun current checks before transport', async () => {
  const broker = new Broker()
  const id = 'test.guard'
  const permissions = ['mail.headers', 'send.cancel']
  let hold = false
  const plugin = { apiVersion: 1, id, name: id, version: '1.0.0', permissions, preferences: {},
    events: ['beforeSend'], activate: () => ({ hooks: {
      beforeSend() { if (hold) return { cancel: 'Review' } }
    } }) }
  const manifest = JSON.stringify({ ...plugin, author: 'Fixture', minimumHost: '0.1.0',
    entry: 'bundle.js', views: [], messageActions: [], strings: {}, resources: [] })
  const enable = () => broker.enable(manifest, plugin, 'work', permissions)
  await enable()
  const sent = []
  const transport = async mail => { sent.push(mail) }
  const headers = structuredClone(fixtures.headers)
  const queued = broker.prepareSend(headers, 1, [id])
  await broker.revoke(id, 'work')
  await assert.rejects(queued(1, [], transport), /grants changed/)
  await enable()
  await assert.rejects(queued(1, [id], transport), /grants changed/)

  const due = broker.prepareSend(headers, 2, [id])
  headers.to.length = 0
  await assert.rejects(due(3, [id], transport), /Stale/)
  await assert.rejects(due(2, ['test.extra'], transport), /unavailable/)
  hold = true
  assert.deepEqual(await due(2, [], transport), { sent: false, reason: 'Review' })
  assert.deepEqual(sent, [])
  hold = false
  await due(2, [], transport)
  await assert.rejects(due(2, [], transport), /Stale/)
  assert.deepEqual(sent, [fixtures.headers])
  await broker.revoke(id, 'work')
})
