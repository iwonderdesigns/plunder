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

function observer(broker, activate) {
  const plugin = { apiVersion: 1, id: 'test.lifecycle', name: 'Lifecycle', version: '1.0.0',
    permissions: ['mail.headers', 'storage'], preferences: {},
    events: ['beforeStartup', 'afterStartup', 'beforeReceive', 'afterReceive', 'afterSend'], activate }
  const json = JSON.stringify({ ...plugin, author: 'Fixture', minimumHost: '0.1.0',
    entry: 'bundle.js', views: [], messageActions: [], strings: {}, resources: [] })
  return broker.enable(json, plugin, 'work', plugin.permissions, 'Ctrl+L')
}

test('revocation during activation or startup cannot leave a registered session', async () => {
  for (const phase of ['activate', 'beforeStartup']) {
    const broker = new Broker()
    const log = []
    const revoke = () => broker.revoke('test.lifecycle', 'work')
    await assert.rejects(observer(broker, () => {
      if (phase === 'activate') void revoke()
      return { hooks: {
        async beforeStartup() { if (phase === 'beforeStartup') await revoke() },
        afterStartup() { log.push('started') },
        afterReceive() { log.push('received') }
      } }
    }), /revoked/)
    await broker.receive(fixtures.headers)
    assert.equal(broker.shortcut('work', 'Ctrl+L'), undefined)
    assert.deepEqual(log, [])
    await observer(broker, () => ({}))
    await revoke()
  }
})

test('revoking during a receive drops its remaining hook and queued acceptance', async () => {
  const broker = new Broker()
  const log = []
  const started = Promise.withResolvers()
  const release = Promise.withResolvers()
  let store
  await observer(broker, ({ storage }) => {
    store = storage
    return { hooks: {
      async beforeReceive() { started.resolve(); await release.promise },
      afterReceive() { log.push('received') },
      afterSend() { log.push('sent') }
    } }
  })
  const receive = broker.receive(fixtures.headers)
  await started.promise
  const transport = Promise.withResolvers()
  const send = broker.send(fixtures.headers, [], async () => { transport.resolve() })
  await transport.promise
  const revoke = broker.revoke('test.lifecycle', 'work')
  release.resolve()
  await Promise.all([receive, send, revoke])
  assert.deepEqual(log, [])
  assert.throws(() => store.set('late', true), /revoked/)
})

test('a send cannot bypass activation on its account', async () => {
  const broker = new Broker()
  const ready = Promise.withResolvers()
  const enabling = observer(broker, () => ({ hooks: { beforeStartup: () => ready.promise } }))
  const sent = []
  const send = account => broker.send({ ...fixtures.headers, account }, [], async () => { sent.push(account) })
  await assert.rejects(send('work'), /starting/)
  await send('home')
  ready.resolve()
  await enabling
  await send('work')
  assert.deepEqual(sent, ['home', 'work'])
})

test('incoming mail waits for startup in account order', async () => {
  const broker = new Broker()
  const ready = Promise.withResolvers()
  const log = []
  const enabling = observer(broker, () => ({ hooks: {
    beforeStartup: () => ready.promise,
    afterStartup() { log.push('started') },
    afterReceive(mail) { log.push(mail.id) }
  } }))
  const first = broker.receive(fixtures.headers)
  const second = broker.receive({ ...fixtures.headers, id: 'm2' })
  ready.resolve()
  await Promise.all([enabling, first, second])
  assert.deepEqual(log, ['started', 'm1', 'm2'])
})

import subject from '../plugins/blank-subject/index.mts'
import subjectManifest from '../plugins/blank-subject/manifest.json' with { type: 'json' }
import followUps from '../plugins/follow-ups/index.mts'
import followManifest from '../plugins/follow-ups/manifest.json' with { type: 'json' }

test('bundled plugins coexist with an independently granted guard and share one acceptance', async () => {
  const broker = new Broker()
  const receipts = []
  const extra = { ...subject, id: 'test.recipient', events: ['beforeSend', 'afterSend'],
    activate: () => ({ hooks: {
      beforeSend(mail) { if (!mail.to.length) return { cancel: 'Missing recipient' } },
      afterSend(_, event) { receipts.push(event.id) }
    } }) }
  const enable = (manifest, plugin) => broker.enable(JSON.stringify(manifest), plugin, 'work', plugin.permissions)
  await enable(subjectManifest, subject)
  await enable(followManifest, followUps)
  for (const id of [extra.id, 'test.second'])
    await enable({ ...subjectManifest, id, events: extra.events }, { ...extra, id })
  let deliveries = 0
  const required = [subject.id, extra.id]
  const send = patch => broker.send({ ...fixtures.headers, ...patch }, required, async () => { deliveries++ })
  assert.equal((await send({ subject: '' })).reason, 'Add a subject before sending.')
  assert.equal((await send({ to: [] })).reason, 'Missing recipient')
  assert.deepEqual(receipts, [])
  assert.equal((await send({})).sent, true)
  assert.equal(receipts.length, 2)
  assert.equal(receipts[0], receipts[1])
  await broker.revoke(extra.id, 'work')
  await assert.rejects(send({}), /unavailable/)
  assert.equal(deliveries, 1)
})

test('an observer failure retries the original receipt without another transport or peer callback', async () => {
  const broker = new Broker()
  const receipts = []
  let transports = 0
  let peerCalls = 0
  await observer(broker, () => ({ hooks: {
    afterSend(mail, event) {
      receipts.push([mail.subject, event.id])
      if (receipts.length === 1) throw Error('worker stopped')
    }
  } }))
  const peer = { ...subject, id: 'test.peer', events: ['afterSend'], permissions: ['mail.headers'],
    activate: () => ({ hooks: { afterSend() { peerCalls++ } } }) }
  await broker.enable(JSON.stringify({ ...subjectManifest, ...peer }), peer, 'work', peer.permissions)
  const input = structuredClone(fixtures.headers)
  const result = await broker.send(input, [], async () => { transports++ })
  assert.equal(result.sent, true)
  assert.deepEqual(result.pending.map(p => p.id), ['test.lifecycle'])
  input.subject = 'changed'
  const [delivery] = result.pending
  assert.deepEqual(await Promise.all([delivery.retry(), delivery.retry()]), [true, true])
  assert.equal(transports, 1)
  assert.equal(peerCalls, 1)
  assert.equal(receipts.length, 2)
  assert.deepEqual(receipts[0], receipts[1])
})

test('acceptances stay in order and pending handles cannot reach a replacement grant', async () => {
  const broker = new Broker()
  const calls = []
  let fail = true
  const enable = () => observer(broker, () => ({ hooks: {
    afterSend(mail) {
      calls.push(mail.id)
      if (fail) throw Error('offline')
    }
  } }))
  await enable()
  const send = async id => (await broker.send({ ...fixtures.headers, id }, [], async () => {})).pending[0]
  const first = await send('one')
  const next = await send('two')
  assert.deepEqual(calls, ['one'])
  fail = false
  assert.equal(await next.retry(), false)
  assert.equal(await first.retry(), true)
  assert.equal(await next.retry(), true)
  fail = true
  const old = await send('three')
  await broker.revoke(old.id, old.account)
  await enable()
  fail = false
  assert.equal(await old.retry(), false)
  assert.equal((await broker.send(fixtures.headers, [], async () => {})).sent, true)
  assert.deepEqual(calls, ['one', 'one', 'two', 'three', fixtures.headers.id])
})

test('stalled startup times out, fences late storage and releases the slot', { timeout: 2000 }, async () => {
  const broker = new Broker(30)
  let store
  const release = Promise.withResolvers()
  const calls = []
  await assert.rejects(observer(broker, ({ storage }) => {
    store = storage
    return { hooks: {
      beforeStartup: () => release.promise,
      afterStartup: () => calls.push('late')
    } }
  }), /timed out/)
  assert.throws(() => store.set('late', true), /revoked/)
  await observer(broker, () => ({}))
  release.resolve()
  await broker.receive(fixtures.headers)
  assert.deepEqual(calls, [])
  await broker.revoke('test.lifecycle', 'work')
})

test('revoking a stalled startup promptly releases the account', { timeout: 2000 }, async () => {
  const broker = new Broker()
  const ready = Promise.withResolvers()
  const enabling = observer(broker, () => ({ hooks: {
    beforeStartup() { ready.resolve(); return new Promise(() => {}) }
  } }))
  await ready.promise
  await broker.revoke('test.lifecycle', 'work')
  await assert.rejects(enabling, /revoked/)
  await observer(broker, () => ({}))
})

test('a stalled shutdown cannot retain the registration or its storage', { timeout: 2000 }, async () => {
  const broker = new Broker(30)
  let storage
  const plugin = { ...subject, permissions: ['storage'], events: ['beforeShutdown'],
    activate(ctx) {
      storage = ctx.storage
      return { hooks: { beforeShutdown: () => new Promise(() => {}) } }
    } }
  const manifest = JSON.stringify({ ...subjectManifest, ...plugin })
  await broker.enable(manifest, plugin, 'work', plugin.permissions, 'Ctrl+L')
  await assert.rejects(broker.revoke(plugin.id, 'work'), /timed out/)
  assert.equal(broker.shortcut('work', 'Ctrl+L'), undefined)
  assert.throws(() => storage.get('x'), /revoked/)
})

test('a timed out guard holds transport and cannot authorize a later send', { timeout: 2000 }, async () => {
  const broker = new Broker(40)
  const release = Promise.withResolvers()
  let calls = 0
  const plugin = { ...subject, activate: () => ({ hooks: {
    beforeSend() { calls++; return release.promise }
  } }) }
  await broker.enable(JSON.stringify(subjectManifest), plugin, 'work', plugin.permissions)
  let deliveries = 0
  const send = () => broker.send(fixtures.headers, [plugin.id], async () => { deliveries++ })
  await assert.rejects(send, /timed out/)
  release.resolve()
  await assert.rejects(send, /unavailable/)
  assert.equal(calls, 1)
  assert.equal(deliveries, 0)
  await broker.revoke(plugin.id, 'work')
  await broker.enable(JSON.stringify(subjectManifest), subject, 'work', subject.permissions)
  await send()
  assert.equal(deliveries, 1)
})

test('a stalled receipt cannot undo transport or regain storage after timeout', { timeout: 2000 }, async () => {
  const broker = new Broker(40)
  const release = Promise.withResolvers()
  let store
  let deliveries = 0
  await observer(broker, ctx => {
    store = ctx.storage
    return { hooks: { afterSend: () => release.promise } }
  })
  const result = await broker.send(fixtures.headers, [], async () => { deliveries++ })
  assert.equal(result.sent, true)
  assert.equal(broker.timedOut('test.lifecycle', 'work'), true)
  assert.equal(broker.timedOut('test.lifecycle', 'home'), false)
  assert.equal(broker.shortcut('work', 'Ctrl+L'), undefined)
  assert.throws(() => store.set('late', true), /revoked/)
  release.resolve()
  assert.equal(await result.pending[0].retry(), false)
  assert.equal(deliveries, 1)
  await broker.revoke('test.lifecycle', 'work')
  await observer(broker, () => ({}))
  assert.equal(broker.timedOut('test.lifecycle', 'work'), false)
})

test('incoming timeout drops queued callbacks and leaves the host responsive', { timeout: 2000 }, async () => {
  const broker = new Broker(40)
  const calls = []
  await observer(broker, () => ({ hooks: {
    beforeReceive(mail) { calls.push(mail.id); return new Promise(() => {}) },
    afterReceive() { calls.push('unexpected') }
  } }))
  await Promise.all([broker.receive(fixtures.headers), broker.receive({ ...fixtures.headers, id: 'later' })])
  assert.deepEqual(calls, [fixtures.headers.id])
  assert.equal(broker.timedOut('test.lifecycle', 'work'), true)
  await broker.revoke('test.lifecycle', 'work')
})

test('revoking a stalled acceptance releases the host without replay or timeout', { timeout: 1500 }, async () => {
  const broker = new Broker()
  const started = Promise.withResolvers()
  await observer(broker, () => ({ hooks: {
    afterSend() { started.resolve(); return new Promise(() => {}) }
  } }))
  let deliveries = 0
  const send = broker.send(fixtures.headers, [], async () => { deliveries++ })
  await started.promise
  await broker.revoke('test.lifecycle', 'work')
  assert.deepEqual(await send, { sent: true })
  assert.equal(deliveries, 1)
  await observer(broker, () => ({}))
  assert.equal(broker.timedOut('test.lifecycle', 'work'), false)
})
