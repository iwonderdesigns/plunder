// Replay the M5.3 tasks with only the public SDK and installed programs.
// Each exercise keeps its own disposable source, package and capture evidence.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'

const dev = resolve(process.argv[2] ?? 'build/plunder-dev')
async function exercise(slug, fields, activate, tests, fixture, verify) {
  const cwd = mkdtempSync(join(tmpdir(), 'plunder-author-'))
  const options = { cwd, env: { ...process.env, HOME: cwd }, encoding: 'utf8', timeout: 20000 }
  const cli = (...args) => execFileSync(dev, ['plugin', ...args], options)
  const run = (...args) => JSON.parse(cli(...args))
  mkdirSync(join(cwd, 'plugins'))
  mkdirSync(join(cwd, 'sdk'))
  for (const file of ['index.mts', 'simulator.mts', 'README.md'])
    copyFileSync(new URL('../sdk/' + file, import.meta.url), join(cwd, 'sdk', file))
  const id = 'exercise.' + slug
  const dir = 'plugins/' + slug
  cli('create', id)
  const path = file => join(cwd, dir, file)
  const manifest = JSON.parse(readFileSync(path('manifest.json')))
  Object.assign(manifest, fields)
  writeFileSync(path('manifest.json'), JSON.stringify(manifest, null, 2))
  const { apiVersion, name, version, permissions, events, preferences } = manifest
  const declaration = JSON.stringify({ apiVersion, name, version, id, permissions, events, preferences })
  writeFileSync(path('index.mts'), `import { definePlugin } from '../../sdk/index.mts'
export default definePlugin({
  ${declaration.slice(1, -1)},
  ${activate}
})
`)
  writeFileSync(path('test.mjs'), readFileSync(path('test.mjs'), 'utf8') + '\n' + tests)
  cli('test', dir)
  const checked = run('check', dir)
  assert.deepEqual(checked.permissions, permissions)
  const save = settings => writeFileSync(path('fixture.json'), JSON.stringify({ ...fixture, settings }))
  save({ enabled: true })
  const args = ['--fixture', dir + '/fixture.json', '--capture', 'shots']
  const child = spawn(dev, ['plugin', 'preview', '--native', dir, ...args, '--watch'],
    { ...options, stdio: ['ignore', 'pipe', 'inherit'] })
  try {
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
    for (const enabled of [true, false]) {
      if (!enabled) save({ enabled })
      const result = JSON.parse((await lines.next()).value)
      assert.deepEqual(result.permissions, permissions)
      assert.ok(result.captures.includes('shots/access-1-desktop.png'))
      verify(result, enabled)
    }
  } finally {
    child.kill()
  }
  const pkg = run('package', dir, '--executable', '--sha256', checked.sha256)
  run('install', pkg.path, '--sha256', pkg.sha256)
  save({ enabled: true })
  verify(run('preview', '--installed', id, ...args), true)
  run('remove', id)
  console.log(id, 'passed', cwd)
}

await exercise('subject-rule', {
  permissions: ['mail.headers', 'send.cancel'], events: ['beforeSend'],
  preferences: { enabled: { type: 'toggle', label: 'Check for a subject', default: true } }
}, `activate({ settings }) {
    return { hooks: { beforeSend(mail) {
      if (settings.enabled && !mail.subject.trim()) return { cancel: 'Enter a subject.' }
    } } }
  }`, `test('only block a missing subject when enabled', async () => {
  for (const enabled of [false, true]) {
    const app = simulate(plugin, { enabled })
    await app.start()
    const mail = { id: '1', account: 'work', thread: 't', from: 'a@example.invalid',
      to: ['b@example.invalid'], timestamp: 1, subject: ' ' }
    let calls = 0
    assert.equal((await app.send(mail, async () => { calls++ })).sent, !enabled)
    assert.equal(calls, enabled ? 0 : 1)
    assert.equal((await app.send({ ...mail, subject: 'Agenda' })).sent, true)
    await app.shutdown()
  }
})`, { event: 'beforeSend', message: { subject: '' } }, (report, enabled) => {
  assert.deepEqual(report.decision, enabled ? { cancel: 'Enter a subject.' } : null)
})

await exercise('latest-mail', {
  permissions: ['mail.headers'], events: ['afterReceive'], views: ['latest'],
  preferences: { enabled: { type: 'toggle', label: 'Show latest arrival', default: true } }
}, `activate({ settings }) {
    let latest: import('../../sdk/index.mts').Headers | undefined
    return {
      hooks: { afterReceive(mail) { if (settings.enabled) latest = mail } },
      sidebar: { title: 'Arrivals', icon: 'inbox', views: {
        latest: { title: 'Latest arrival', actions: {}, rows() {
          if (!latest) return []
          const { id, account, thread, timestamp, subject, from } = latest
          return [{ id, account, thread, time: timestamp, title: subject, subtitle: from }]
        } }
      } }
    }
  }`, `test('latest arrival replaces the previous header only when enabled', async () => {
  for (const enabled of [true, false]) {
    const app = simulate(plugin, { enabled })
    await app.start()
    const rows = () => app.ui.sidebar.views.latest.rows(0)
    assert.deepEqual(rows(), [])
    for (const id of ['1', '2']) {
      await app.receive({ id, account: 'work', thread: 't', from: 'a@example.invalid',
        to: ['b@example.invalid'], timestamp: 1, subject: 'Agenda ' + id })
      assert.deepEqual(rows().map(row => row.id), enabled ? [id] : [])
    }
    await app.shutdown()
    assert.deepEqual(app.errors, [])
  }
})`, { event: 'afterReceive', message: { subject: 'Agenda' } }, (report, enabled) => {
  assert.deepEqual(report.views[0].rows.map(row => row.title), enabled ? ['Agenda'] : [])
  assert.ok(report.captures.includes('shots/view-1-tiled.png'))
})
