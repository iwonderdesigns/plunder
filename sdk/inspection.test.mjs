import test from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const read = path => readFileSync(new URL(path, import.meta.url), 'utf8')
const inspect = read('../apps/dev-cli/src/inspect.mjs')
const validator = read('manifest.mts')

test('source archives check test syntax without executing either module', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'plunder-review-'))
  t.after(() => rmSync(cwd, { recursive: true, force: true }))
  const run = (command, path, ...args) => spawnSync(process.execPath,
    ['--input-type=module', '-e', inspect, '--', validator, '0.1.0', command, path, ...args],
    { cwd, encoding: 'utf8' })
  writeFileSync(join(cwd, 'manifest.json'), read('../plugins/follow-ups/manifest.json'))
  writeFileSync(join(cwd, 'index.mts'), 'throw Error("entry executed")')
  writeFileSync(join(cwd, 'test.mjs'), 'throw Error("test executed")')
  const reviewed = JSON.parse(run('check', '.').stdout).sha256
  writeFileSync(join(cwd, 'test.mjs'), 'throw Error("changed after review")')
  const stale = run('package', '.', '--sha256', reviewed)
  assert.notEqual(stale.status, 0)
  assert.match(stale.stderr, /reviewed SHA-256/)
  assert.equal(stale.stdout, '')
  writeFileSync(join(cwd, 'test.mjs'), 'throw Error("test executed")')
  const result = run('package', '.', '--sha256', reviewed)
  assert.equal(result.status, 0, result.stderr)
  const { path, sha256, fileSha256 } = JSON.parse(result.stdout)
  const digests = Object.fromEntries(['index.mts', 'manifest.json', 'test.mjs'].map(name =>
    [name, createHash('sha256').update(readFileSync(join(cwd, name))).digest('hex')]))
  assert.deepEqual(fileSha256, digests)
  // Parser exceptions can quote the supplied text, even on failure.
  writeFileSync(join(cwd, 'broken'), 'private-archive-fragment')
  const broken = run('inspect', 'broken')
  assert.notEqual(broken.status, 0)
  assert.match(broken.stderr, /Cannot parse source archive/)
  assert.doesNotMatch(broken.stderr, /private-/)
  for (const files of ['null', '[]', '{"index.mts,manifest.json,test.mjs":"combined"}',
    '['.repeat(12000) + '0' + ']'.repeat(12000)]) {
    writeFileSync(join(cwd, 'broken'), '{"format":"plunder-source-1","files":' + files + ',"sha256":"invalid"}')
    const malformed = run('inspect', 'broken')
    assert.notEqual(malformed.status, 0)
    assert.equal(malformed.stdout, '')
    assert.match(malformed.stderr, /Invalid source files/)
  }
  const invalid = JSON.parse(readFileSync(join(cwd, path), 'utf8'))
  for (const [name, value] of [['manifest.json', 'private-manifest-fragment'],
    ['index.mts', 'const hidden = ; // private-source-fragment']]) {
    const files = { ...invalid.files, [name]: value }
    const digest = createHash('sha256').update(JSON.stringify(files)).digest('hex')
    writeFileSync(join(cwd, 'broken'), JSON.stringify({ ...invalid, files, sha256: digest }))
    const failed = run('inspect', 'broken')
    assert.notEqual(failed.status, 0)
    assert.equal(failed.stdout, '')
    assert.ok(failed.stderr.includes('Cannot parse ' + name))
    assert.doesNotMatch(failed.stderr, /private-|const hidden/)
  }
  const checked = run('inspect', path)
  assert.equal(checked.status, 0, checked.stderr)
  assert.equal(JSON.parse(checked.stdout).sha256, sha256)
  assert.deepEqual(JSON.parse(checked.stdout).fileSha256, digests)
  const preview = run('inspect', path, '--preview', '--sha256', sha256)
  assert.equal(preview.status, 0, preview.stderr)
  assert.deepEqual(JSON.parse(preview.stdout), JSON.parse(run('preview', '.').stdout))
  assert.ok(!('preferences' in JSON.parse(checked.stdout)))
  assert.deepEqual(JSON.parse(preview.stdout).translationKeys, { en: ['name'] })
  assert.ok(!('translationKeys' in JSON.parse(checked.stdout)))
  const mismatch = run('inspect', path, '--preview', '--sha256', '0'.repeat(64))
  assert.notEqual(mismatch.status, 0)
  assert.equal(mismatch.stdout, '')
  const manifest = JSON.parse(read('../plugins/follow-ups/manifest.json'))
  manifest.version = '1.1.0'
  manifest.author = 'Another synthetic author'
  manifest.minimumHost = '0.0.9'
  manifest.name = 'Updated label'
  manifest.strings.en.name = 'Updated translation'
  manifest.strings.fr = { name: 'Suivis' }
  manifest.permissions = ['mail.headers', 'send.cancel']
  manifest.events = ['beforeSend']
  manifest.messageActions = ['review']
  manifest.views = ['today', 'upcoming', 'later']
  manifest.preferences.time.default = '15:00'
  manifest.preferences.time.label = 'Private setting label'
  manifest.preferences.confirm = { type: 'toggle', label: 'Confirm', default: true }
  delete manifest.preferences.cancel
  const pack = () => {
    writeFileSync(join(cwd, 'manifest.json'), JSON.stringify(manifest))
    const result = run('package', '.')
    assert.equal(result.status, 0, result.stderr)
    return JSON.parse(result.stdout).path
  }
  const update = pack()
  const translated = run('inspect', update, '--preview')
  assert.deepEqual(JSON.parse(translated.stdout).translationKeys, { en: ['name'], fr: ['name'] })
  assert.doesNotMatch(translated.stdout, /Updated translation|Suivis/)
  assert.match(run('inspect', update, '--sha256', sha256).stderr, /reviewed SHA-256/)
  const diff = run('inspect', update, '--compare-to', path)
  assert.equal(diff.status, 0, diff.stderr)
  const local = run('preview', '.', '--compare-to', path, '--baseline-sha256', sha256)
  assert.equal(local.status, 0, local.stderr)
  assert.deepEqual(JSON.parse(local.stdout).changes, JSON.parse(diff.stdout).changes)
  assert.deepEqual(JSON.parse(diff.stdout).changes, {
    fromVersion: '1.0.0', fromSha256: sha256, version: 'upgrade', files: ['manifest.json'],
    metadata: ['author', 'minimumHost', 'name', 'strings'],
    translationKeys: {
      en: { added: [], removed: [], changed: ['name'] },
      fr: { added: ['name'], removed: [], changed: [] }
    },
    reordered: [],
    locales: { added: ['fr'], removed: [], changed: ['en'] },
    permissions: { added: ['send.cancel'], removed: ['storage'] },
    events: { added: ['beforeSend'], removed: ['afterReceive', 'afterSend'] },
    actions: { added: ['review'], removed: ['remind'] },
    views: { added: ['later'], removed: ['completed'] },
    preferenceFields: { time: ['default', 'label'] },
    preferences: { added: ['confirm'], removed: ['cancel'], changed: ['time'] }
  })
  // A repack can change executable source without bumping the manifest version.
  const repack = JSON.parse(readFileSync(join(cwd, path), 'utf8'))
  repack.files['index.mts'] += '\nthrow Error("never import")'
  repack.sha256 = createHash('sha256').update(JSON.stringify(repack.files)).digest('hex')
  writeFileSync(join(cwd, 'repack'), JSON.stringify(repack))
  const pinned = run('inspect', update, '--compare-to', path, '--baseline-sha256', sha256)
  assert.equal(pinned.status, 0, pinned.stderr)
  assert.deepEqual(JSON.parse(pinned.stdout), JSON.parse(diff.stdout))
  const candidate = JSON.parse(diff.stdout).sha256
  const both = run('inspect', update, '--sha256', candidate, '--compare-to', path, '--baseline-sha256', sha256)
  assert.equal(both.status, 0, both.stderr)
  assert.deepEqual(JSON.parse(both.stdout), JSON.parse(diff.stdout))
  const wrong = run('inspect', 'repack', '--sha256', candidate, '--compare-to', path, '--baseline-sha256', sha256)
  assert.match(wrong.stderr, /reviewed SHA-256/)
  assert.equal(wrong.stdout, '')
  const substituted = run('inspect', update, '--compare-to', 'repack', '--baseline-sha256', sha256)
  assert.match(substituted.stderr, /reviewed SHA-256/)
  assert.equal(substituted.stdout, '')
  const sameVersion = run('inspect', 'repack', '--compare-to', path)
  assert.equal(sameVersion.status, 0, sameVersion.stderr)
  const changed = JSON.parse(sameVersion.stdout).fileSha256
  assert.notEqual(changed['index.mts'], digests['index.mts'])
  assert.deepEqual(changed, { ...digests, 'index.mts': changed['index.mts'] })
  assert.deepEqual(JSON.parse(sameVersion.stdout).changes.metadata, [])
  assert.deepEqual(JSON.parse(sameVersion.stdout).changes.preferenceFields, {})
  assert.doesNotMatch(diff.stdout, /Private setting label|Another synthetic author|Updated label|Updated translation|Suivis/)
  assert.equal(JSON.parse(sameVersion.stdout).changes.version, 'same')
  const downgrade = run('inspect', path, '--compare-to', update)
  assert.equal(JSON.parse(downgrade.stdout).changes.version, 'downgrade')
  assert.deepEqual(JSON.parse(downgrade.stdout).changes.locales,
    { added: [], removed: ['fr'], changed: ['en'] })
  assert.deepEqual(JSON.parse(downgrade.stdout).changes.translationKeys.fr,
    { added: [], removed: ['name'], changed: [] })
  assert.deepEqual(JSON.parse(sameVersion.stdout).changes.translationKeys, {})
  assert.deepEqual(JSON.parse(sameVersion.stdout).changes.files, ['index.mts'])
  assert.doesNotMatch(sameVersion.stdout, /never import/)
  manifest.views.reverse()
  writeFileSync(join(cwd, 'manifest.json'), JSON.stringify(manifest))
  const reordered = run('check', '.', '--compare-to', update)
  assert.deepEqual(JSON.parse(reordered.stdout).changes.reordered, ['views'])
  assert.deepEqual(JSON.parse(reordered.stdout).changes.views, { added: [], removed: [] })
  manifest.id = 'example.other'
  assert.match(run('inspect', pack(), '--compare-to', path).stderr, /different plugin IDs/)
  // Invalid bytes inside comments would otherwise silently become replacement characters.
  writeFileSync(join(cwd, 'test.mjs'), Buffer.from([47, 47, 255]))
  assert.match(run('check', '.').stderr, /Invalid UTF-8/)
  const archive = JSON.parse(readFileSync(join(cwd, path), 'utf8'))
  archive.files['test.mjs'] = '// \ud800'
  archive.sha256 = createHash('sha256').update(JSON.stringify(archive.files)).digest('hex')
  writeFileSync(join(cwd, path), JSON.stringify(archive))
  assert.match(run('inspect', path).stderr, /Invalid source files/)
  writeFileSync(join(cwd, 'test.mjs'), 'const broken = ;')
  assert.notEqual(run('check', '.').status, 0)
})

test('packaging, installing and removing declarative commands never activates the plugin', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'plunder-macro-'))
  t.after(() => rmSync(cwd, { recursive: true, force: true }))
  const run = (command, path, ...args) => {
    const result = spawnSync(process.execPath,
      ['--input-type=module', '-e', inspect, '--', validator, '0.4.0', command, path, ...args],
      { cwd, env: { ...process.env, HOME: cwd }, encoding: 'utf8' })
    assert.equal(result.status, 0, result.stderr)
    return JSON.parse(result.stdout)
  }
  const macros = { sortTrip: ['travel', 'read', 'archive'] }
  const manifest = { ...JSON.parse(read('../plugins/follow-ups/manifest.json')),
    id: 'example.trips', entry: 'bundle.js', messageActions: ['sortTrip'], macros }
  writeFileSync(join(cwd, 'manifest.json'), JSON.stringify(manifest))
  writeFileSync(join(cwd, 'index.mts'), "throw Error('executed')\nexport default definePlugin({})")
  writeFileSync(join(cwd, 'test.mjs'), "throw Error('executed')")
  const pkg = run('package', '.', '--executable')
  assert.deepEqual(pkg.macros, macros)
  assert.deepEqual(run('install', pkg.path, '--sha256', pkg.sha256).macros, macros)
  assert.deepEqual(run('list', '')[0].macros, macros)
  run('remove', manifest.id)
  assert.deepEqual(run('list', ''), [])
})
