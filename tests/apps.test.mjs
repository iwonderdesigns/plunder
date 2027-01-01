// CTest passes the built executables. Exercise real processes and isolated fixtures.
import test from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import { connect, createServer } from 'node:net'
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, statSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const [cli, server, dev, desktop] = process.argv.slice(2)
function profile(t) {
  const cwd = mkdtempSync(join(tmpdir(), 'plunder-'))
  t.after(() => rmSync(cwd, { recursive: true, force: true }))
  const env = { ...process.env, HOME: cwd, PLUNDER_DISPOSABLE_SAMPLE: '1', PLUNDER_RUNTIME_DIR: join(cwd, 'runtime'),
    QT_QPA_PLATFORM: 'offscreen', QT_QUICK_BACKEND: 'software' }
  delete env.OMARCHY_LOOK_SCREENSHOT
  delete env.QT_QPA_PLATFORMTHEME
  return { cwd, env, encoding: 'utf8', timeout: 8000, stdio: 'pipe' }
}

// The workspace version in Cargo.toml. Every program has to report it.
const version = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8').match(/^version = "(.+)"$/m)[1]

test('every program reports the workspace version', t => {
  const options = profile(t)
  for (const [name, program] of Object.entries({ plunder: cli, plunderd: server, 'plunder-dev': dev, 'plunder-desktop': desktop }))
    assert.equal(execFileSync(program, ['--version'], options), `${name} ${version}\n`)
})

test('update status is local, validates cached releases and needs no running mailbox', t => {
  const options = profile(t)
  const channel = version.startsWith('0.') ? 'preview' : 'stable'
  const status = () => JSON.parse(execFileSync(cli, ['update', 'status', '--json'], options))
  assert.equal(status().installed, version)
  assert.equal(status().available, undefined)
  const cache = join(options.cwd, process.platform === 'darwin' ? 'Library/Caches' : '.cache', 'plunder')
  mkdirSync(cache, { recursive: true })
  const write = tag => writeFileSync(join(cache, channel + '.json'), JSON.stringify({
    checked: 1234, release: { schemaVersion: 1, channel, version: tag, minimumMacOS: '26.0' }
  }))
  write(version)
  assert.equal(status().available, false)
  write(channel === 'preview' ? '0.9999.0' : '9999.0.0')
  assert.equal(status().available, true)
  write('../other')
  assert.equal(status().checked, undefined)
})

test('the service owns one mailbox and rejects a second instance', async t => {
  const options = profile(t)
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  assert.throws(() => call('status'), /service unavailable/)
  assert.match(execFileSync(server, ['--help'], options), /restore FILE NEW_PROFILE/)
  assert.throws(() => execFileSync(server, ['backup', 'test.backup'], options), /persistent profile/)
  assert.throws(() => execFileSync(server, ['restore', 'test.backup', 'new'], options), /persistent profile/)
  const child = spawn(server, [], options)
  const done = once(child, 'exit')
  t.after(() => { child.kill() })
  await once(child.stdout, 'data')
  assert.equal(statSync(options.env.PLUNDER_RUNTIME_DIR).mode & 0o777, 0o700)
  assert.throws(() => execFileSync(server, [], options), /already running/)
  assert.throws(() => execFileSync(server, ['backup', 'test.backup'], options), /already running/)
  assert.throws(() => execFileSync(server, ['provider', 'status'], options), /persistent profile/)
  assert.equal(call('status').mode, 'sample')
  assert.equal(call('status').version, 5)
  assert.equal(call('status').appVersion, version)
  const inbox = call('list')
  assert.equal(inbox.length, 11)
  assert.ok(inbox.every(m => !('body' in m) && !('earlier' in m)))
  assert.ok(inbox.every(m => !('sheet' in m) && !('previewCover' in m)))
  const cover = call('show', 'work:1')
  assert.match(cover.earlier.body, /cover/)
  assert.equal(cover.previewCover, true)
  assert.equal(cover.coverSizeMB, 2.4)
  const part = verb => call('attachment', verb, 'work:1')
  const revision = call('status').revision
  assert.equal(part('status').cached, false)
  assert.throws(() => call('attachment', 'fetch', 'personal:1'), /attachment unavailable/)
  const fetched = part('fetch')
  assert.equal(fetched.source, 'provider')
  assert.ok(fetched.bytes > 0)
  assert.equal(part('status').cached, true)
  assert.equal(part('fetch').source, 'cache')
  assert.equal(part('evict').cached, false)
  assert.equal(part('status').cached, false)
  assert.deepEqual(part('fetch'), fetched)
  assert.equal(call('status').revision, revision)
  const issue = call('show', 'personal:5')
  assert.match(issue.body, /winter issue/)
  assert.deepEqual(issue.sheet, { heading: 'The winter issue is here',
    paragraphs: ['New fiction, poetry and interviews, for the long evenings.'], imagesBlocked: true })
  assert.ok(!JSON.stringify(issue).includes('images.example.invalid'))
  assert.deepEqual(call('list').filter(m => m.id === 3).map(m => m.accountId), ['work', 'personal'])
  assert.throws(() => call('show', '3'), /ambiguous message ID/)
  assert.throws(() => call('archive', '3'), /ambiguous message ID/)
  assert.throws(() => call('archive', 'personal:1'), /unknown message ID/)
  const listing = execFileSync(cli, ['list'], options)
  assert.match(listing, /^work:3\tWork\t/m)
  assert.match(listing, /^personal:3\tPersonal\t/m)
  const work = call('show', 'work:3')
  call('archive', 'personal:3')
  assert.equal(call('show', 'personal:3').folder, 'archive')
  assert.deepEqual(call('show', 'work:3'), work)
  assert.throws(() => call('read', '3'), /ambiguous message ID/)
  call('undo')
  assert.equal(call('show', 'personal:3').folder, 'inbox')
  assert.deepEqual(call('show', 'work:3'), work)
  assert.equal(call('list')[0].id, 1)
  assert.throws(() => call('undo'), /nothing to undo/)
  assert.throws(() => call('archive', '99999'), /unknown message ID/)
  call('archive', '1')
  assert.equal(call('show', '1').folder, 'archive')
  assert.equal(call('list')[0].id, 2)
  call('undo')
  assert.equal(call('list')[0].id, 1)
  const keys = ['work:3', 'personal:3']
  const bulk = (...args) => call('bulk', ...args, ...keys)
  const base = call('status').revision
  assert.throws(() => call('bulk', 'trash', '3'), /requires ACCOUNT:ID/)
  assert.throws(() => bulk('trash', 'work:3'), /duplicate message ID/)
  assert.throws(() => bulk('star', 'work:9999'), /unknown message ID/)
  assert.deepEqual(bulk('archive'), { changed: 2, revision: base + 1 })
  assert.deepEqual(bulk('archive'), { changed: 0, revision: base + 1 })
  assert.throws(() => bulk('--revision', String(base), 'trash'), /mailbox changed/)
  assert.equal(call('show', 'work:3').folder, 'archive')
  assert.equal(call('list').some(m => m.id === 3), false)
  bulk('label', 'Travel')
  bulk('star')
  bulk('unread')
  const partial = call('bulk-preview', 'undo', 'work:3')
  assert.equal(call('show', 'work:3').folder, 'archive')
  assert.deepEqual(partial.affected, [{ accountId: 'work', id: 3 }])
  call('bulk', '--revision', String(partial.revision), 'undo', 'work:3')
  assert.equal(call('show', 'work:3').folder, 'inbox')
  assert.equal(call('show', 'personal:3').folder, 'archive')
  assert.throws(() => call('bulk', '--revision', String(partial.revision), 'undo', 'personal:3'), /mailbox changed/)
  call('undo')
  for (const key of keys) {
    const row = call('show', key)
    assert.equal(row.folder, 'inbox')
    assert.equal(row.label, 'Travel')
    assert.equal(row.starred, true)
    assert.equal(row.unread, true)
  }
  call('shutdown')
  assert.equal((await done)[0], 0)
  assert.throws(() => call('status'), /service unavailable/)
})

test('a headless delivery publishes once and stays archived on replay', async t => {
  const options = profile(t)
  const child = spawn(server, [], options)
  t.after(() => { child.kill() })
  const done = once(child, 'exit')
  await once(child.stdout, 'data')
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  const initial = call('status')
  assert.equal(initial.pid, child.pid)
  assert.equal(initial.subscribers, 0)
  assert.deepEqual(call('receive-sample'), { received: true, revision: initial.revision + 1 })
  const row = call('list')[0]
  assert.equal(row.subject, 'Re: Winter field notes')
  assert.equal(call('status').unread, initial.unread + 1)
  const target = row.accountId + ':' + row.id
  call('archive', target)
  const archived = call('status')
  assert.equal(archived.unread, initial.unread)
  assert.deepEqual(call('receive-sample'), { received: false, revision: archived.revision })
  assert.deepEqual(call('status'), archived)
  assert.equal(call('show', target).folder, 'archive')
  call('shutdown')
  assert.equal((await done)[0], 0)
})

test('the bundled Work action and receive hook run once without a desktop', async t => {
  const options = profile(t)
  const child = spawn(server, [], options)
  const done = once(child, 'exit')
  t.after(() => child.kill())
  await once(child.stdout, 'data')
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  const plugin = (...args) => call('follow-ups', ...args)
  assert.equal(plugin().enabled, false)
  assert.throws(() => plugin('remind', 'work:1'), /enable Follow-ups/)
  assert.equal(plugin('enable', 'work').enabled, true)
  assert.throws(() => plugin('remind', 'personal:3'), /enable Follow-ups for Personal/)
  const before = call('status')
  assert.equal(before.subscribers, 0)
  plugin('remind', 'work:1')
  assert.equal(call('receive-sample').received, true)
  assert.equal(call('receive-sample').received, false)
  let summary = plugin()
  for (let i = 0; i < 100 && summary.pending; ++i) {
    await sleep(20)
    summary = plugin()
  }
  assert.deepEqual(summary, { enabled: true, account: 'work', pending: 0, active: 0,
    delivered: 1, completed: 1, paused: false })
  assert.equal(call('status').revision, before.revision + 1)
  assert.equal(call('status').pid, before.pid)

  // Use the same settings request as the desktop, then close the connection.
  const socket = connect(join(options.env.PLUNDER_RUNTIME_DIR, `mail-v${before.version}.sock`))
  const request = Buffer.from(JSON.stringify({ version: before.version, operation: {
    follow_ups: { configure: { version: 1, key: 'automatic', value: true } }
  } }))
  const prefix = Buffer.alloc(4)
  prefix.writeUInt32BE(request.length)
  socket.write(Buffer.concat([prefix, request]))
  const chunks = []
  for await (const chunk of socket) chunks.push(chunk)
  const response = Buffer.concat(chunks)
  assert.equal(response.readUInt32BE(), response.length - 4)
  assert.equal(JSON.parse(response.subarray(4)).Ok.enabled, true)

  const { operation } = call('outbox', 'queue', 'work:12', 'lost-reply')
  assert.equal(call('outbox', 'now', operation).state, 'uncertain')
  assert.deepEqual(plugin(), summary)
  for (let i = 0; i < 2; i++) assert.equal(call('outbox', 'check', operation).attempts, 1)
  for (let i = 0; i < 100 && plugin().pending; ++i) await sleep(20)
  assert.deepEqual(plugin(), { ...summary, active: 1 })
  assert.equal(call('status').revision, before.revision + 2)
  assert.equal(plugin('disable', 'work').enabled, false)
  assert.equal(plugin('enable', 'work').completed, 0)
  assert.equal(call('receive-sample').received, false)
  assert.equal(plugin().delivered, 0)
  call('shutdown')
  assert.equal((await done)[0], 0)
})

test('running out of file descriptors does not stop the service', async t => {
  const options = profile(t)
  const child = spawn('bash', ['-c', 'ulimit -n 24; exec "$0"', server], options)
  const clients = []
  t.after(() => { clients.forEach(c => c.destroy()); child.kill() })
  let log = ''
  child.stderr.on('data', data => { log += data })
  await once(child.stdout, 'data')
  execFileSync(cli, ['archive', '1'], options)
  const { version } = JSON.parse(execFileSync(cli, ['--json', 'status'], options))
  const socket = join(options.env.PLUNDER_RUNTIME_DIR, `mail-v${version}.sock`)
  for (let i = 0; i < 30; i++) {
    const client = connect(socket)
    client.on('error', () => {})
    clients.push(client)
  }
  for (let i = 0; i < 60 && !/could not accept/.test(log) && child.exitCode === null; i++) await sleep(50)
  assert.match(log, /could not accept/)
  clients.forEach(c => c.destroy())
  // Still the same process, with the earlier change.
  const message = JSON.parse(execFileSync(cli, ['--json', 'show', '1'], options))
  assert.equal(message.folder, 'archive')
  assert.equal(child.exitCode, null)
})

// These tests observe process state and CLI results. Forward Qt diagnostics
// so a full, unread pipe can never stall the desktop before it connects.
function startDesktop(args, options) {
  return spawn(desktop, args, { ...options, stdio: ['ignore', 'inherit', 'inherit'] })
}

test('login without a tray leaves just the service running', async t => {
  const options = profile(t)
  const child = startDesktop(['--background'], options)
  try {
    assert.deepEqual(await once(child, 'exit'), [0, null])
    const status = JSON.parse(execFileSync(cli, ['--json', 'status'], options))
    assert.equal(status.mode, 'sample')
    assert.equal(status.subscribers, 0)
  } finally {
    child.kill()
    try { execFileSync(cli, ['shutdown'], options) } catch { /* already stopped */ }
  }
})

test('desktop retires an older idle build and starts its adjacent service', async t => {
  const options = profile(t)
  const runtime = options.env.PLUNDER_RUNTIME_DIR
  mkdirSync(runtime, { mode: 0o700 })
  writeFileSync(join(runtime, 'mail-v5.lock'), '')
  const requests = []
  const old = createServer(stream => {
    let data = Buffer.alloc(0)
    stream.on('data', chunk => {
      data = Buffer.concat([data, chunk])
      if (data.length < 4 || data.length < 4 + data.readUInt32BE()) return
      const { operation } = JSON.parse(data.subarray(4))
      requests.push(operation)
      const status = { version: 5, pid: 123, subscribers: 0, replaceable: true, appVersion: '0.1.0' }
      const body = Buffer.from(JSON.stringify({ Ok: operation === 'status' ? status : { stopped: true } }))
      const size = Buffer.alloc(4)
      size.writeUInt32BE(body.length)
      if (operation.retire) old.close()
      stream.end(Buffer.concat([size, body]))
    })
  })
  old.listen(join(runtime, 'mail-v5.sock'))
  await once(old, 'listening')
  try {
    const launch = async () => {
      assert.deepEqual(await once(startDesktop(['--background'], options), 'exit'), [0, null])
      return JSON.parse(execFileSync(cli, ['--json', 'status'], options))
    }
    const status = await launch()
    assert.deepEqual(requests, ['status', { retire: { pid: 123 } }])
    assert.equal(status.appVersion, version)
    assert.equal((await launch()).pid, status.pid)
  } finally {
    if (old.listening) old.close()
    else try { execFileSync(cli, ['shutdown'], options) } catch { /* already stopped */ }
  }
})

test('desktop starts its own service alongside a legacy mailbox and leaves both running on close', async t => {
  const options = profile(t)
  const runtime = options.env.PLUNDER_RUNTIME_DIR
  mkdirSync(runtime, { mode: 0o700 })
  const oldSocket = join(runtime, 'mail.sock')
  let connections = 0
  const legacy = createServer(stream => {
    connections++
    stream.destroy()
  })
  legacy.listen(oldSocket)
  await once(legacy, 'listening')
  t.after(() => legacy.close())
  const original = statSync(oldSocket).ino
  const child = startDesktop([], options)
  const done = once(child, 'exit')
  const call = (...args) => execFileSync(cli, args, options)
  try {
    let output
    for (let i = 0; i < 100 && child.exitCode === null; i++) {
      await sleep(50)
      try { output = call('list'); break } catch { /* waiting for startup */ }
    }
    assert.match(output ?? '', /Winter field notes/)
    call('archive', '1')
    child.kill('SIGTERM')
    assert.equal((await done)[1], 'SIGTERM')
    assert.equal(JSON.parse(call('--json', 'show', '1')).folder, 'archive')
    const { version } = JSON.parse(call('--json', 'status'))
    assert.ok(statSync(join(runtime, `mail-v${version}.lock`)).isFile())
  } finally {
    child.kill()
    try { call('shutdown') } catch { /* already stopped */ }
  }
  assert.equal(statSync(oldSocket).ino, original)
  assert.equal(connections, 0)
})

test('developer CLI exports and checks a portable permission scenario', t => {
  const options = profile(t)
  const run = arg => execFileSync(dev, ['plugin', 'permissions', arg], options)
  const sample = JSON.parse(run('--example'))
  const file = join(options.cwd, 'scenario.json')
  const save = () => writeFileSync(file, JSON.stringify(sample))
  save()
  const result = JSON.parse(run(file))
  assert.equal(result.passed, true)
  assert.equal(result.checks.length, sample.checks.length)
  assert.ok(result.checks.some(check => check.allowed))
  assert.ok(result.checks.some(check => !check.allowed))
  sample.checks[0].expect = !sample.checks[0].expect
  save()
  assert.throws(() => run(file), error => JSON.parse(error.stdout).passed === false)
  sample.approved = []
  save()
  assert.throws(() => run(file), error => JSON.parse(error.stdout).approved === false)
})

function setupPluginWorkspace(options) {
  mkdirSync(join(options.cwd, 'sdk'))
  mkdirSync(join(options.cwd, 'plugins'))
  for (const file of ['index.mts', 'simulator.mts']) {
    copyFileSync(new URL('../sdk/' + file, import.meta.url), join(options.cwd, 'sdk', file))
  }
}

test('developer CLI scaffolds, refuses overwrites and runs the plugin smoke test', t => {
  const options = profile(t)
  setupPluginWorkspace(options)
  const run = (...args) => execFileSync(dev, ['plugin', ...args], options)
  run('create', 'example.subject-check')
  assert.throws(() => run('create', 'example.subject-check'), /EEXIST/)
  assert.match(run('test', 'plugins/subject-check'), /starts and stops cleanly/)
  const dir = 'plugins/subject-check'
  writeFileSync(join(options.cwd, dir, 'index.mts'), 'throw Error("never execute during inspection")')
  assert.deepEqual(JSON.parse(run('preview', dir)).views, [])
  const reviewed = JSON.parse(run('check', dir)).sha256
  for (const mode of ['check', 'preview']) {
    assert.equal(JSON.parse(run(mode, dir, '--sha256', reviewed)).sha256, reviewed)
    assert.throws(() => run(mode, dir, '--sha256', '0'.repeat(64)), /reviewed SHA-256/)
  }
  assert.throws(() => run('package', dir, '--sha256', '0'.repeat(64)), /reviewed SHA-256/)
  assert.throws(() => run('package', dir, '--compare-to', dir))
  const pkg = JSON.parse(run('package', dir, '--sha256', reviewed))
  assert.equal(reviewed, pkg.sha256)
  assert.equal(JSON.parse(run('inspect', pkg.path)).sha256, pkg.sha256)
  assert.equal(JSON.parse(run('inspect', pkg.path, '--sha256', pkg.sha256)).sha256, pkg.sha256)
  assert.deepEqual(JSON.parse(run('inspect', pkg.path, '--preview', '--sha256', pkg.sha256)),
    JSON.parse(run('preview', dir)))
  for (const mode of ['check', 'preview']) {
    const args = [mode, dir, '--sha256', reviewed, '--compare-to', pkg.path, '--baseline-sha256']
    assert.deepEqual(JSON.parse(run(...args, reviewed)).changes.files, [])
    assert.throws(() => run(...args, '0'.repeat(64)), /reviewed SHA-256/)
  }
  const compare = ['inspect', pkg.path, '--compare-to', pkg.path, '--baseline-sha256']
  assert.equal(JSON.parse(run(...compare, pkg.sha256)).changes.fromSha256, pkg.sha256)
  assert.equal(JSON.parse(run('inspect', pkg.path, '--sha256', pkg.sha256,
    '--compare-to', pkg.path, '--baseline-sha256', pkg.sha256)).changes.version, 'same')
  assert.throws(() => run(...compare, pkg.sha256, '--sha256', pkg.sha256))
  assert.throws(() => run(...compare))
  assert.throws(() => run('inspect', pkg.path, '--baseline-sha256', pkg.sha256))
  for (const digest of ['', 'bad', '0'.repeat(64)])
    assert.throws(() => run('inspect', pkg.path, '--sha256', digest), /reviewed SHA-256/)
  assert.throws(() => run('package', dir), /EEXIST/)
  const path = join(options.cwd, pkg.path)
  writeFileSync(path, readFileSync(path, 'utf8').replace('never execute', 'edited'))
  assert.throws(() => run('inspect', pkg.path), /Invalid source archive/)
})

test('sample outbox protects pending revisions and reconciles a lost reply once', async t => {
  const options = profile(t)
  const child = spawn(server, [], options)
  const done = once(child, 'exit')
  t.after(() => child.kill())
  await once(child.stdout, 'data')
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  const outbox = (...args) => call('outbox', ...args)
  assert.deepEqual(outbox(), [])
  writeFileSync(join(options.cwd, 'note.txt'), 'fixture')
  const draft = JSON.parse(execFileSync(cli, ['--json', 'compose', 'work', 'note.txt'], {
    ...options, input: JSON.stringify({ to: 'test@example.invalid', body: 'Hello', envelope: { format: 'markdown' } })
  }))
  const key = 'work:' + draft.id
  assert.equal(call('show', key).envelope.files[0].name, 'note.txt')
  const exchange = call('draft-export', key)
  const apply = body => execFileSync(cli, ['draft-import'], { ...options, input: JSON.stringify({ ...exchange, body }) })
  apply('Edited offline')
  assert.equal(call('show', key).body, 'Edited offline')
  assert.throws(() => apply('Stale editor'), /draft changed/)
  const pending = outbox('queue', key, 'accept')
  assert.equal(outbox('cancel', pending.operation).attempts, 0)
  assert.equal(call('show', key).folder, 'drafts')
  assert.throws(() => outbox('queue', 'work:1', 'accept'), /saved draft/)
  const work = outbox('queue', 'work:12', 'lost-reply')
  assert.equal(work.state, 'queued')
  assert.equal(work.attempts, 0)
  assert.ok(!('body' in work))
  assert.throws(() => outbox('queue', 'work:12', 'accept'), /already pending/)
  assert.throws(() => call('trash', 'work:12'), /could not save mailbox/)
  const other = outbox('queue', 'personal:12', 'accept')
  assert.equal(outbox().length, 2)
  assert.equal(outbox('cancel', other.operation).state, 'canceled')
  assert.throws(() => outbox('now', other.operation), /unavailable/)
  const uncertain = outbox('now', work.operation)
  assert.equal(uncertain.state, 'uncertain')
  assert.equal(uncertain.messageId, work.messageId)
  assert.throws(() => outbox('now', work.operation), /unavailable/)
  assert.equal(call('show', 'work:12').folder, 'drafts')
  const before = call('status').revision
  for (let i = 0; i < 2; i++) {
    const result = outbox('check', work.operation)
    assert.equal(result.state, 'accepted')
    assert.equal(result.attempts, 1)
  }
  assert.equal(call('status').revision, before + 1)
  assert.equal(call('show', 'work:12').folder, 'sent')
  assert.equal(call('show', 'personal:12').folder, 'drafts')
  assert.deepEqual(outbox(), [])
  for (const [scenario, state, attempts] of [['offline', 'held', 0], ['reject', 'rejected', 1], ['unknown', 'uncertain', 1]]) {
    const { operation } = outbox('queue', 'personal:12', scenario)
    const result = outbox('now', operation)
    assert.equal(result.state, state)
    assert.equal(result.attempts, attempts)
    if (state === 'uncertain') {
      assert.throws(() => outbox('requeue', operation), /two copies/)
      assert.throws(() => outbox('requeue', operation, '--accept-duplicate-risk'), /check unresolved/)
    }
    assert.deepEqual(outbox('check', operation), result)
    if (state === 'uncertain') {
      assert.match(execFileSync(cli, ['outbox'], options), /May have been sent/)
      assert.throws(() => outbox('cancel', operation), /unavailable/)
      const replacement = outbox('requeue', operation, '--accept-duplicate-risk')
      assert.notEqual(replacement.messageId, result.messageId)
      assert.equal(replacement.state, 'queued')
      assert.equal(outbox('now', replacement.operation).state, 'accepted')
      assert.equal(outbox('check', operation).state, 'superseded')
    } else {
      assert.equal(outbox('cancel', operation).state, 'canceled')
    }
  }
  call('shutdown')
  await done
})

test('password startup gates the service and preserves pinned bodies on restart', async t => {
  const options = profile(t)
  delete options.env.PLUNDER_DISPOSABLE_SAMPLE
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  const start = () => {
    const child = spawn(server, ['--password-stdin'], options)
    t.after(() => child.kill())
    return child
  }
  for (const fresh of [true, false]) {
    const child = start()
    const done = once(child, 'exit')
    await sleep(100)
    assert.throws(() => call('status'), /service unavailable/)
    const ready = once(child.stdout, 'data')
    child.stdin.end('synthetic test only\n')
    await ready
    if (fresh) {
      call('offline', 'work', 'pin', 'message:1')
      assert.equal(call('offline', 'work', 'bytes', '0').overBudget, true)
    }
    assert.equal(call('offline', 'work').pinned, 1)
    assert.match(call('show', 'work:3').body, /./)
    assert.equal(call('offline', 'work').cached, 1)
    call('shutdown')
    assert.equal((await done)[0], 0)
    const refused = start()
    const exit = once(refused, 'exit')
    refused.stdin.end('different synthetic test\n')
    assert.notEqual((await exit)[0], 0)
  }
})

test('scheduled draft backups and portable settings work across fresh profiles', async t => {
  const options = profile(t)
  delete options.env.PLUNDER_DISPOSABLE_SAMPLE
  const input = 'synthetic test only\n'
  const file = join(options.cwd, 'preferences.toml')
  const child = spawn(server, ['--password-stdin', '--backup-every', '60', options.cwd, 'drafts', '--sync-settings', file], options)
  t.after(() => child.kill())
  const ready = once(child.stdout, 'data')
  const done = once(child, 'exit')
  child.stdin.end(input)
  await ready
  for (let i = 0; i < 100 && !readdirSync(options.cwd).some(x => x.endsWith('.backup')); i++) await sleep(30)
  execFileSync(cli, ['shutdown'], options)
  assert.equal((await done)[0], 0)
  const plain = readFileSync(file, 'utf8')
  assert.doesNotMatch(plain, /synthetic|@|credential|token|work|enabled|mail.sqlite/)
  writeFileSync(file, plain.replace('09:00', '12:30'))
  const run = (...args) => execFileSync(server, ['--password-stdin', ...args], { ...options, input })
  assert.match(run('settings', 'sync', file), /imported/)
  assert.match(run('settings', 'diff', file), /unchanged/)
  const copy = join(options.cwd, 'copy')
  const archive = readdirSync(options.cwd).find(x => x.endsWith('.backup'))
  run('restore', archive, copy)
  options.env.PLUNDER_RUNTIME_DIR = copy
  assert.match(run('settings', 'import', file), /imported/)
  assert.match(run('backup', 'prefs.backup', 'settings'), /saved/)
})

test('local private search, prompt binding and background document extraction', async t => {
  const options = profile(t)
  const child = spawn(server, [], options)
  t.after(() => child.kill())
  const done = once(child, 'exit')
  await once(child.stdout, 'data')
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  const search = term => call('search', '--private', term)
  assert.equal(search('from:Sam filename:pdf').total, 1)
  assert.equal(search('sunflower').total, 0)
  assert.equal(call('attachment', 'status', 'work:7').cached, false)
  call('smart', 'save', 'proofs', 'account:work $term')
  assert.equal(call('index', 'pause').paused, true)
  for (const key of ['work:7', 'personal:9']) call('attachment', 'fetch', key)
  assert.equal(call('index').pending, 2)
  call('index', 'resume')
  for (let i = 0; i < 120 && call('index').pending; i++) await sleep(50)
  assert.deepEqual(call('index'), { paused: false, indexed: 2, pending: 0, failed: 0 })
  assert.deepEqual(call('smart', 'run', 'proofs', 'term=sunflower').messages, [{accountId:'work', id:7}])
  assert.equal(search('observatory').total, 1)
  assert.deepEqual(call('history'), [])
  call('attachment', 'evict', 'work:7')
  assert.equal(search('sunflower').total, 0)
  assert.equal(call('search', 'account:work is:unread').total > 0, true)
  assert.equal(call('history').length, 1)
  call('shutdown')
  await done
})

test('disposable profiles refuse provider commands before opening the keyring', t => {
  const options = profile(t)
  assert.throws(() => execFileSync(server, ['provider', 'connect', 'test'], options), /persistent profile/)
  assert.ok(!readdirSync(options.env.PLUNDER_RUNTIME_DIR).includes('readonly.sqlite'))
})

test('plugin safe mode blocks activation and leaves sample mail available', async t => {
  const options = profile(t)
  options.env.PLUNDER_SAFE_MODE = '1'
  const child = spawn(server, [], options)
  t.after(() => child.kill())
  const done = once(child, 'exit')
  await once(child.stdout, 'data')
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  assert.equal(call('follow-ups').paused, true)
  assert.throws(() => call('follow-ups', 'enable', 'work'), /safe mode/)
  assert.equal(call('list').length, 11)
  call('shutdown')
  await done
  for (const input of ['{', 'x'.repeat(131073)])
    assert.throws(() => execFileSync(server, ['--follow-ups-worker'], { ...options, input }))
})

test('send setup report refuses a missing profile without creating mailbox data', t => {
  const options = profile(t)
  delete options.env.PLUNDER_DISPOSABLE_SAMPLE
  const run = () => execFileSync(server, ['provider', 'check-send-setup', 'lab'], options)
  assert.throws(run, /No connected test profile here/)
  assert.ok(!readdirSync(options.env.PLUNDER_RUNTIME_DIR).includes('readonly.sqlite'))
})

test('installed send guard verifies both decisions without opening a profile', t => {
  const options = profile(t)
  const before = readdirSync(options.cwd)
  const check = () => execFileSync(server, ['--check-send-guard'], options)
  assert.deepEqual(JSON.parse(check()), { guard: 'plunder.blank-subject', verified: true })
  const both = () => execFileSync(server, ['--check-send-guards'], options)
  assert.deepEqual(JSON.parse(both()), {
    guards: ['plunder.blank-subject', 'plunder.subject-placeholders'], verified: true
  })
  options.env.PLUNDER_SAFE_MODE = '1'
  assert.throws(check, /Required subject check unavailable/)
  assert.throws(both, /Send guards unavailable/)
  assert.deepEqual(readdirSync(options.cwd), before)
})

test('Linux workers add a seccomp filter before receiving callback data', {
  skip: process.platform !== 'linux'
}, async t => {
  // Containers can already have filters, so mode 2 alone proves nothing.
  const status = pid => readFileSync(`/proc/${pid}/status`, 'utf8')
  const count = text => Number(/^Seccomp_filters:\s+(\d+)$/m.exec(text)?.[1])
  const inherited = count(status('self'))
  if (!Number.isFinite(inherited)) return t.skip('Kernel lacks Seccomp_filters in procfs')
  const { headers } = JSON.parse(readFileSync(new URL('../sdk/conformance.json', import.meta.url), 'utf8'))
  for (const [flag, input] of [
    ['--subject-worker', 'Synthetic subject'],
    ['--follow-ups-worker', { mail: headers, items: [] }]
  ]) {
    const child = spawn(server, [flag], profile(t))
    t.after(() => { if (child.exitCode === null) child.kill() })
    const done = once(child, 'close')
    let reply = ''
    child.stdout.setEncoding('utf8').on('data', chunk => { reply += chunk })
    let snapshot
    for (let i = 0; i < 200; i++) {
      snapshot = status(child.pid)
      if (count(snapshot) > inherited) break
      await sleep(10)
    }
    assert.ok(count(snapshot) > inherited, flag)
    assert.match(snapshot, /^NoNewPrivs:\s+1$/m)
    assert.match(snapshot, /^Seccomp:\s+2$/m)
    child.stdin.end(JSON.stringify(input))
    assert.deepEqual(await done, [0, null])
    if (flag === '--subject-worker') assert.equal(reply, 'allow')
    else assert.equal(JSON.parse(reply).length, 1)
  }
  assert.equal(count(status('self')), inherited)
})

test('bundled subject worker returns only a decision and rejects invalid input', t => {
  const options = profile(t)
  const run = input => execFileSync(server, ['--subject-worker'], { ...options, input }).toString()
  assert.equal(run(JSON.stringify('Résumé "example"')), 'allow')
  assert.equal(run(JSON.stringify(' \u00a0 ')), 'cancel')
  for (const input of ['{', '{}', JSON.stringify('x'.repeat(131073))])
    assert.throws(() => run(input))
  options.env.PLUNDER_SAFE_MODE = '1'
  assert.throws(() => run(JSON.stringify('Safe mode')), /disabled in safe mode/)
})

test('Follow-ups workers enforce Work headers and storage before manual actions', t => {
  const options = profile(t)
  const { headers } = JSON.parse(readFileSync(new URL('../sdk/conformance.json', import.meta.url), 'utf8'))
  const run = (patch, items = []) => execFileSync(server, ['--follow-ups-worker'], {
    ...options, input: JSON.stringify({ mail: { ...headers, ...patch }, items })
  })
  assert.equal(JSON.parse(run({})).length, 1)
  for (const patch of [{ account: 'personal' }, { body: 'private' }, { bcc: [] }, { to: [{}] }])
    assert.throws(() => run(patch))
  assert.throws(() => run({}, [{ account: 'personal', done: false }]))
})

test('Follow-ups rejects mixed actions and undeclared worker inputs', t => {
  const options = profile(t)
  const { headers, accepted } = JSON.parse(readFileSync(new URL('../sdk/conformance.json', import.meta.url), 'utf8'))
  const run = patch => execFileSync(server, ['--follow-ups-worker'], {
    ...options, input: JSON.stringify({ mail: headers, items: [], ...patch })
  })
  const reminder = { time: 1798554600000, checked: false }
  assert.equal(JSON.parse(run({ reminder }))[0].cancel, false)
  for (const patch of [
    { body: 'private' }, { bcc: [] }, { reminder, edit: null },
    { reminder: { ...reminder, time: 253402300800000 } },
    { reminder: { ...reminder, time: -62135596800001 } },
    { reminder: { ...reminder, checked: 'false' } }, { settings: { body: 'private' } },
    { settings: { time: '25:00' } }, { settings: { automatic: 'false' } },
    { reminder, sent: true, event: accepted }, { sent: 1, event: accepted },
    { sent: true, event: { ...accepted, extra: 'private' } }, { edit: false }
  ]) assert.throws(() => run(patch))
})

test('fresh Follow-ups workers replay one committed receipt without duplicating reminders', t => {
  const options = profile(t)
  const fixtures = JSON.parse(readFileSync(new URL('../sdk/conformance.json', import.meta.url), 'utf8'))
  const run = (items, event = fixtures.accepted) => {
    const input = JSON.stringify({ items, event, mail: fixtures.headers, sent: true, received: false,
      settings: { automatic: true, time: '09:00', cancel: true } })
    return JSON.parse(execFileSync(server, ['--follow-ups-worker'], { ...options, input }))
  }
  const first = run([])
  assert.equal(first.length, 1)
  assert.equal(first[0].contact, fixtures.headers.to[0])
  assert.deepEqual(run([]), first)
  assert.deepEqual(run(first), first)
  const completed = [{ ...first[0], done: true }]
  assert.deepEqual(run(completed), completed)
  assert.throws(() => run(first, fixtures.committed))
})

for (const revoke of [false, true]) {
  test(revoke ? 'revoked Work receipts stay discarded across restart and reapproval'
    : 'reconciled Work receipt survives a service restart before acknowledgment',
  t => restartWithReceipt(t, revoke))
}

async function restartWithReceipt(t, revoke) {
  const options = profile(t)
  delete options.env.PLUNDER_DISPOSABLE_SAMPLE
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  const start = async paused => {
    const env = { ...options.env }
    if (paused) env.PLUNDER_SAFE_MODE = '1'
    const child = spawn(server, ['--password-stdin'], { ...options, env })
    t.after(() => child.kill())
    const ready = once(child.stdout, 'data')
    const done = once(child, 'exit')
    child.stdin.end('synthetic worker recovery only\n')
    await ready
    return async () => {
      call('shutdown')
      assert.equal((await done)[0], 0)
    }
  }
  const stop = await start(false)
  call('follow-ups', 'enable', 'work')
  await stop()

  // Safe mode keeps the worker stopped while the outbox records acceptance.
  const stopPaused = await start(true)
  const { operation } = call('outbox', 'queue', 'work:12', 'lost-reply')
  assert.equal(call('outbox', 'now', operation).state, 'uncertain')
  assert.equal(call('follow-ups').pending, 0)
  assert.equal(call('outbox', 'check', operation).state, 'accepted')
  const pending = call('follow-ups')
  assert.equal(pending.paused, true)
  assert.equal(pending.pending, 1)
  if (revoke) {
    assert.equal(call('follow-ups', 'disable', 'work').enabled, false)
    assert.throws(() => call('follow-ups', 'enable', 'work'), /safe mode/)
  }
  await stopPaused()

  const stopResumed = await start(false)
  if (revoke) {
    assert.equal(call('follow-ups').enabled, false)
    const replacement = call('follow-ups', 'enable', 'work')
    assert.equal(replacement.pending, 0)
    assert.equal(replacement.active, 0)
  }
  for (let i = 0; i < 100 && call('follow-ups').pending; i++) await sleep(20)
  assert.equal(call('follow-ups').pending, 0)
  assert.equal(call('outbox', 'check', operation).attempts, 1)
  assert.equal(call('follow-ups').pending, 0)
  assert.deepEqual(call('outbox'), [])
  await stopResumed()
}

test('Draft Tools previews, edits and queues one reviewed sample draft', async t => {
  const options = profile(t)
  const child = spawn(server, [], options)
  const done = once(child, 'exit')
  t.after(() => child.kill())
  await once(child.stdout, 'data')
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  writeFileSync(join(options.cwd, 'note.txt'), 'Agenda')
  const draft = JSON.parse(execFileSync(cli, ['--json', 'compose', 'work', 'note.txt'], {
    ...options, input: JSON.stringify({ to: 'test@example.invalid', subject: 'Meeting',
      body: '{{subject}} for {{recipient}}\n{{file}}', envelope: { format: 'plain', cc: ['cc@example.invalid'] } })
  }))
  const review = (...args) => call('draft-review', 'work:' + draft.id, ...args)
  const unresolved = review()
  assert.match(unresolved.body, /{{file}}/)
  assert.throws(() => review('--queue', unresolved.token), /Resolve the review/)
  const preview = review('--file', 'note.txt')
  assert.deepEqual(preview.cc, ['cc@example.invalid'])
  assert.equal(preview.body, 'Meeting for test@example.invalid\nAgenda')
  assert.equal(review('--file', 'note.txt', '--apply', preview.token).applied, true)
  assert.throws(() => review('--file', 'note.txt', '--apply', preview.token), /Draft changed/)
  const saved = review()
  assert.equal(saved.changed, false)
  assert.equal(saved.body, preview.body)
  const queued = review('--queue', saved.token)
  assert.equal(queued.outbox.state, 'queued')
  call('outbox', 'cancel', queued.outbox.operation)
  call('shutdown')
  await done
})

test('Draft Tools native preview reloads edited fixture text without a service', async t => {
  const options = profile(t)
  const preview = ['plugin', 'preview', 'draft-tools']
  const sample = JSON.parse(execFileSync(dev, [...preview, '--example'], options))
  assert.equal(sample.body, 'Planning for team@example.invalid\nDiscuss the next release.')
  const save = body => writeFileSync(join(options.cwd, 'draft.json'),
    JSON.stringify({ subject: 'Agenda', recipient: 'a@example.invalid', body }))
  save('{{file}}')
  const child = spawn(dev, [...preview, '--fixture', 'draft.json', '--watch'], options)
  t.after(() => child.kill())
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
  assert.deepEqual(JSON.parse((await lines.next()).value).issues, ['Select a text attachment'])
  save('Re: {{subject}}')
  assert.equal(JSON.parse((await lines.next()).value).body, 'Re: Agenda')
})

test('directory preview reloads the scaffold without running its code', async t => {
  const options = profile(t)
  setupPluginWorkspace(options)
  execFileSync(dev, ['plugin', 'create', 'example.reviewer'], options)
  const dir = 'plugins/reviewer'
  const child = spawn(dev, ['plugin', 'preview', dir, '--watch'], options)
  t.after(() => child.kill())
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
  const first = JSON.parse((await lines.next()).value)
  writeFileSync(join(options.cwd, dir, 'index.mts'), 'throw Error("static preview only")')
  const next = JSON.parse((await lines.next()).value)
  assert.notEqual(first.sha256, next.sha256)
  assert.deepEqual(first.views, next.views)
})

test('executable plugin packages survive installation and removal independently of source', t => {
  const options = profile(t)
  setupPluginWorkspace(options)
  const run = (...args) => JSON.parse(execFileSync(dev, ['plugin', ...args], options))
  const id = 'example.local'
  const dir = 'plugins/local'
  execFileSync(dev, ['plugin', 'create', id], options)
  const source = run('check', dir)
  const build = () => run('package', dir, '--executable', '--sha256', source.sha256)
  const pkg = build()
  assert.equal(pkg.sourceSha256, source.sha256)
  assert.equal(run('inspect', pkg.path).sha256, pkg.sha256)
  assert.throws(() => run('install', pkg.path, '--sha256', source.sha256), /reviewed SHA-256/)
  assert.deepEqual(run('list'), [])
  const install = () => run('install', pkg.path, '--sha256', pkg.sha256)
  const installed = install()
  assert.throws(install, /EEXIST/)
  rmSync(join(options.cwd, pkg.path))
  assert.deepEqual(run('list').map(item => item.id), [id])
  assert.equal(build().sha256, pkg.sha256)
  assert.equal(run('remove', id).removed, id)
  assert.deepEqual(run('list'), [])
  assert.throws(() => statSync(installed.path), /ENOENT/)
  assert.equal(run('inspect', pkg.path).id, id)
})

test('native authored preview reloads a send hook and matches its installed package', async t => {
  const options = profile(t)
  setupPluginWorkspace(options)
  const run = (...args) => JSON.parse(execFileSync(dev, ['plugin', ...args], options))
  const id = 'example.guard'
  const dir = 'plugins/guard'
  execFileSync(dev, ['plugin', 'create', id], options)
  const manifest = join(options.cwd, dir, 'manifest.json')
  const fields = { events: ['beforeSend'], permissions: ['mail.headers', 'send.cancel'] }
  writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest)), ...fields }))
  const entry = join(options.cwd, dir, 'index.mts')
  const source = readFileSync(entry, 'utf8').replace('permissions: []', "permissions: ['mail.headers', 'send.cancel']")
    .replace('events: []', "events: ['beforeSend']")
  const save = reason => writeFileSync(entry, source.replace('return {}',
    `return { hooks: { async beforeSend(mail) { if (!mail.subject) return { cancel: '${reason}' } } } }`))
  save('Missing')
  const fixture = ['--fixture', 'empty.json']
  writeFileSync(join(options.cwd, 'empty.json'), JSON.stringify({ event: 'beforeSend', message: { subject: '' } }))
  const child = spawn(dev, ['plugin', 'preview', '--native', dir, ...fixture, '--watch'], options)
  t.after(() => child.kill())
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
  assert.equal(JSON.parse((await lines.next()).value).decision.cancel, 'Missing')
  save('Add a subject')
  const updated = JSON.parse((await lines.next()).value)
  assert.equal(updated.decision.cancel, 'Add a subject')
  const pkg = run('package', dir, '--executable')
  run('install', pkg.path, '--sha256', pkg.sha256)
  assert.deepEqual(run('preview', '--installed', id, ...fixture), updated)
  run('remove', id)
  assert.throws(() => run('preview', '--installed', id), /ENOENT/)
})

test('native authored preview renders action results with fresh storage', t => {
  const options = profile(t)
  const dir = fileURLToPath(new URL('../plugins/follow-ups/', import.meta.url))
  const run = (...args) => JSON.parse(execFileSync(dev, ['plugin', 'preview', '--native', dir, ...args], options))
  writeFileSync(join(options.cwd, 'remind.json'), JSON.stringify({ action: 'remind' }))
  const today = result => result.views.find(view => view.id === 'today').rows
  assert.equal(today(run('--fixture', 'remind.json'))[0].title, 'Planning')
  assert.deepEqual(today(run()), [])
})

test('Qt plugin capture exports each active surface for desktop and tiled previews', t => {
  const options = profile(t)
  const dir = fileURLToPath(new URL('../plugins/follow-ups/', import.meta.url))
  writeFileSync(join(options.cwd, 'action.json'), JSON.stringify({ action: 'remind' }))
  const { captures } = JSON.parse(execFileSync(dev, ['plugin', 'preview', '--native', dir,
    '--fixture', 'action.json', '--capture', 'shots'], options))
  const surfaces = ['access-1', 'preferences-1', 'view-1', 'view-2', 'view-3', 'action-1']
  assert.equal(captures.length, 2 * surfaces.length)
  for (const surface of surfaces) {
    for (const layout of ['desktop', 'tiled']) {
      const path = join('shots', surface + '-' + layout + '.png')
      assert.ok(captures.includes(path), path)
      const png = readFileSync(join(options.cwd, path))
      assert.equal(png.toString('ascii', 1, 4), 'PNG')
      const desktopSize = { 'access-1': [800, 720], 'preferences-1': [1100, 800] }[surface] ?? [1440, 1024]
      assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], layout === 'tiled' ? [800, 1000] : desktopSize)
    }
  }
  assert.notDeepEqual(readFileSync(join(options.cwd, 'shots/view-1-desktop.png')),
    readFileSync(join(options.cwd, 'shots/view-2-desktop.png')))
})

test('concurrent draft checks isolate Work and Personal worker results', async t => {
  const options = profile(t)
  const service = spawn(server, [], options)
  t.after(() => service.kill())
  await once(service.stdout, 'data')
  const compose = (account, subject) => {
    const input = JSON.stringify({ to: account + '@example.invalid', subject, body: 'To {{recipient}}' })
    const draft = JSON.parse(execFileSync(cli, ['--json', 'compose', account], { ...options, input }))
    return account + ':' + draft.id
  }
  const check = async key => {
    const child = spawn(cli, ['--json', 'draft-review', key, '--check'], options)
    let output = ''
    child.stdout.on('data', part => { output += part })
    const [code] = await once(child, 'close')
    assert.equal(code, 0)
    return JSON.parse(output)
  }
  const work = compose('work', 'Agenda')
  const personal = compose('personal', '')
  const [first, second] = await Promise.all([check(work), check(personal)])
  assert.equal(first.subjectCheck, 'allow')
  assert.equal(first.body, 'To work@example.invalid')
  assert.equal(second.subjectCheck, 'cancel')
  assert.equal(second.body, 'To personal@example.invalid')
  assert.notEqual(first.token, second.token)
  assert.throws(() => execFileSync(cli, ['draft-review', personal, '--apply', first.token], options), /Draft changed/)
  assert.equal((await check(personal)).token, second.token)
  const done = once(service, 'exit')
  execFileSync(cli, ['shutdown'], options)
  await done
})

test('upgrade an installed plugin only after compatible access review', t => {
  const options = profile(t)
  setupPluginWorkspace(options)
  const run = (...args) => JSON.parse(execFileSync(dev, ['plugin', ...args], options))
  const id = 'example.revisions'
  const dir = 'plugins/revisions'
  execFileSync(dev, ['plugin', 'create', id], options)
  const first = run('package', dir, '--executable')
  run('install', first.path, '--sha256', first.sha256)
  const archive = JSON.parse(readFileSync(join(options.cwd, first.path)))
  function release(version, permissions, events, minimumHost = '0.1.0') {
    const manifest = { ...archive.manifest, version, permissions, events, minimumHost }
    const bundle = archive.bundle.replace('0.1.0', version)
      .replace('permissions: []', 'permissions: ' + JSON.stringify(permissions))
      .replace('events: []', 'events: ' + JSON.stringify(events))
    writeFileSync(join(options.cwd, 'next.plunder-plugin'), JSON.stringify({ ...archive, manifest, bundle }))
  }
  const upgrade = (...args) => run('upgrade', 'next.plunder-plugin', ...args)
  release('0.2.0', ['mail.headers'], ['afterReceive'])
  const review = upgrade()
  assert.equal(review.upgraded, false)
  assert.deepEqual(review.changes.permissions.added, ['mail.headers'])
  assert.deepEqual(review.changes.events.added, ['afterReceive'])
  const pins = ['--sha256', review.sha256, '--from', first.sha256]
  assert.throws(() => upgrade(...pins), /approve-access/)
  assert.equal(run('list')[0].sha256, first.sha256)
  assert.equal(upgrade(...pins, '--approve-access').upgraded, true)
  release('0.3.0', [], [], '99.0.0')
  assert.throws(() => upgrade(), /minimumHost/)
  assert.deepEqual(run('preview', '--installed', id).permissions, ['mail.headers'])
  release('0.3.0', [], [])
  const reduced = upgrade()
  assert.deepEqual(reduced.changes.permissions.removed, ['mail.headers'])
  assert.throws(() => upgrade('--sha256', reduced.sha256, '--from', first.sha256), /SHA-256/)
  assert.equal(upgrade('--sha256', reduced.sha256, '--from', review.sha256).upgraded, true)
  assert.deepEqual(run('preview', '--installed', id).permissions, [])
})

test('Follow-ups isolates matching thread IDs, default times and accepted sample sends', async t => {
  const options = profile(t)
  const child = spawn(server, [], options)
  const done = once(child, 'exit')
  t.after(() => child.kill())
  await once(child.stdout, 'data')
  const call = (...args) => JSON.parse(execFileSync(cli, ['--json', ...args], options))
  const plugin = (...args) => call('follow-ups', ...args)
  const drained = async account => {
    for (let i = 0; i < 100; i++) {
      const state = plugin('status', account)
      assert.equal(state.paused, false)
      if (!state.pending) return state
      await sleep(20)
    }
    assert.fail('Reminder queue did not drain for ' + account)
  }
  plugin('enable', 'personal')
  assert.equal(plugin().enabled, false)
  plugin('set', 'personal', 'time', '11:30')
  plugin('set', 'personal', 'automatic', 'true')
  plugin('enable', 'work')
  for (const key of ['personal:3', 'work:3']) plugin('remind', key)
  const work = await drained('work')
  const personal = await drained('personal')
  assert.equal(work.options.automatic, false)
  assert.deepEqual(work.reminders, [{ thread: '3', time: Date.UTC(2026, 11, 29, 9), done: false }])
  assert.deepEqual(personal.reminders, [{ thread: '3', time: Date.UTC(2026, 11, 29, 11, 30), done: false }])
  const { operation } = call('outbox', 'queue', 'personal:12', 'lost-reply')
  assert.equal(call('outbox', 'now', operation).state, 'uncertain')
  assert.equal((await drained('personal')).active, 1)
  for (let i = 0; i < 2; i++) assert.equal(call('outbox', 'check', operation).state, 'accepted')
  const sent = await drained('personal')
  assert.equal(sent.active, 2)
  assert.ok(sent.reminders.some(row => row.thread === 'sent:12' && row.time === personal.reminders[0].time))
  plugin('disable', 'personal')
  assert.deepEqual(await drained('work'), work)
  assert.equal(plugin('enable', 'personal').active, 0)
  call('shutdown')
  assert.equal((await done)[0], 0)
})
