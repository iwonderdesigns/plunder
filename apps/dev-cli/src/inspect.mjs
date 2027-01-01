// The validator is embedded by Rust. Never import code from the inspected folder.
import { stripTypeScriptTypes } from 'node:module'
import { isDeepStrictEqual } from 'node:util'
import { isUtf8 } from 'node:buffer'
import { openSync, closeSync, readSync, writeFileSync, fstatSync, constants } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { homedir } from 'node:os'
import { mkdtempSync, renameSync, rmSync, mkdirSync, existsSync, readdirSync, unlinkSync } from 'node:fs'
import { join } from 'node:path'
import { createHash } from 'node:crypto'

const [validator, host, command, target, ...options] = process.argv.slice(1)
const source = stripTypeScriptTypes(validator)
const { parseManifest } = await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'))
function read(path, limit) {
  const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
  try {
    const stat = fstatSync(fd)
    if (!stat.isFile() || stat.size > limit) throw Error('Expected bounded regular file')
    // Detect growth without reading an unbounded stream after the stat.
    const bytes = Buffer.alloc(stat.size + 1)
    let size = 0
    while (size < bytes.length) {
      const count = readSync(fd, bytes, size, bytes.length - size)
      if (!count) break
      size += count
    }
    if (size !== stat.size) throw Error('File size changed during inspection')
    const source = bytes.subarray(0, size)
    if (!isUtf8(source)) throw Error('Invalid UTF-8')
    return source.toString('utf8')
  } finally { closeSync(fd) }
}
const hash = bytes => createHash('sha256').update(bytes).digest('hex')
function versionChange(next, previous) {
  const before = previous.split('.').map(BigInt)
  for (const [i, value] of next.split('.').map(BigInt).entries()) {
    if (value > before[i]) return 'upgrade'
    if (value < before[i]) return 'downgrade'
  }
  return 'same'
}

// JSON and TypeScript diagnostics may quote untrusted source text.
function parse(label, operation) {
  try { return operation() } catch { throw Error('Cannot parse ' + label) }
}

function exactFields(value, names) {
  return value !== null && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === names.length && names.every(name => Object.hasOwn(value, name))
}

// Produce a self-contained factory from the scaffold SDK import. Check it as
// script code so unsupported module dependencies fail before publication.
function compile(files, manifest) {
  if (manifest.entry !== 'bundle.js') throw Error('Expected bundle.js entry')
  const js = stripTypeScriptTypes(files['index.mts'])
    .replace(/^\s*import\s*\{\s*definePlugin\s*,?\s*\}\s*from\s*['"]\.\.\/\.\.\/sdk\/index\.mts['"];?/m, '')
  if (!/^\s*export\s+default\s+definePlugin\s*\(/m.test(js))
    throw Error('Expected export default definePlugin(...)')
  const bundle = '(() => {\n"use strict"\nconst definePlugin = value => value;\n' +
    js.replace(/^\s*export\s+default\s+definePlugin\s*\(/m, '\nconst plugin = definePlugin(') +
    '\nreturn plugin\n})()'
  const check = spawnSync(process.execPath, ['--check', '--input-type=commonjs'], {
    input: bundle, stdio: ['pipe', 'ignore', 'ignore'], timeout: 10000
  })
  if (check.status !== 0) throw Error('Expected a self-contained SDK entry point')
  return JSON.stringify({ format: 'plunder-plugin-1', manifest, bundle })
}

function executableArchive(path, pin) {
  const payload = read(path, 8 * 1024 * 1024)
  const sha256 = hash(payload)
  if (pin !== undefined && sha256 !== pin) throw Error('Package does not match the reviewed SHA-256')
  const archive = parse('executable archive', () => JSON.parse(payload))
  if (!exactFields(archive, ['format', 'manifest', 'bundle']) || archive.format !== 'plunder-plugin-1' ||
      typeof archive.bundle !== 'string' || !archive.bundle.trim())
    throw Error('Invalid executable archive')
  const manifest = parseManifest(JSON.stringify(archive.manifest), host)
  if (manifest.entry !== 'bundle.js' || manifest.resources.length) throw Error('Unsupported package contents')
  const { id, version, permissions, events, messageActions: actions, views, preferences } = manifest
  return { payload, result: { id, version, permissions, events, actions, views, preferences, ...(manifest.macros && { macros: manifest.macros }),
    sha256, bundleSha256: hash(archive.bundle) } }
}

function inspect(target, pin, isArchive) {
  const source = isArchive ? read(target, 8 * 1024 * 1024) : undefined
  const archive = source === undefined ? undefined : parse('source archive', () => JSON.parse(source))
  if (isArchive && (archive?.format !== 'plunder-source-1' ||
      !exactFields(archive, ['files', 'format', 'sha256']) || typeof archive.sha256 !== 'string'))
    throw Error('Invalid source archive')
  const files = archive ? archive.files : {
    'manifest.json': read(join(target, 'manifest.json'), 65536),
    'index.mts': read(join(target, 'index.mts'), 524288),
    'test.mjs': read(join(target, 'test.mjs'), 524288)
  }
  if (!exactFields(files, ['index.mts', 'manifest.json', 'test.mjs']) ||
      Object.values(files).some(value => typeof value !== 'string' || !value.isWellFormed() || !value.trim() ||
        Buffer.byteLength(value) > 524288) || Buffer.byteLength(files['manifest.json']) > 65536)
    throw Error('Invalid source files')
  // Serialize only the three bounded strings, never arbitrary nested input.
  const sha256 = hash(JSON.stringify(files))
  if (archive && sha256 !== archive.sha256) throw Error('Invalid source archive')
  if (pin !== undefined && (!/^[0-9a-f]{64}$/.test(pin) || sha256 !== pin))
    throw Error('Source does not match the reviewed SHA-256')
  const m = parse('manifest.json', () => parseManifest(files['manifest.json'], host))
  if (m.resources.length) throw Error('Source preview does not package resources')
  for (const name of ['index.mts', 'test.mjs']) {
    const input = name === 'index.mts' ? parse(name, () => stripTypeScriptTypes(files[name])) : files[name]
    const check = spawnSync(process.execPath, ['--check', '--input-type=module'], {
      input, stdio: ['pipe', 'ignore', 'ignore'], timeout: 10000
    })
    if (check.status !== 0) throw Error('Cannot parse ' + name)
  }
  const result = { id: m.id, version: m.version, permissions: m.permissions, events: m.events,
    ...(m.macros && { macros: m.macros }),
    sha256,
    fileSha256: Object.fromEntries(Object.keys(files).sort().map(name => [name, hash(files[name])])) }
  if (command === 'package' && executable) {
    const payload = compile(files, m)
    result.sourceSha256 = result.sha256
    result.sha256 = hash(payload)
    result.path = m.id + '-' + m.version + '.plunder-plugin'
    writeFileSync(result.path, payload, { flag: 'wx', mode: 0o600 })
  } else if (command === 'package') {
    result.path = m.id + '-' + m.version + '.plunder-source'
    writeFileSync(result.path, JSON.stringify({ format: 'plunder-source-1', files, sha256: result.sha256 }),
      { flag: 'wx', mode: 0o600 })
  }
  return { result, files, manifest: m }
}

const executable = command === 'package' && options[0] === '--executable'
if (executable) options.shift()
const library = join(homedir(), '.plunder-dev', 'plugins')
function installedPath(id) {
  if (!/^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/.test(id)) throw Error('Invalid plugin ID')
  return join(library, id + '.plunder-plugin')
}

function delta(next, old) {
  return {
    added: next.filter(name => !old.includes(name)).sort(),
    removed: old.filter(name => !next.includes(name)).sort()
  }
}

// Review by default. Bind replacement to both reviewed artifacts.
function upgrade(target, pin, from, approve) {
  const { result, payload } = executableArchive(target, pin)
  const path = installedPath(result.id)
  const previous = executableArchive(path, from).result
  if (previous.id !== result.id || versionChange(result.version, previous.version) !== 'upgrade')
    throw Error('Expected a newer version of the installed plugin')
  const permissions = delta(result.permissions, previous.permissions)
  const events = delta(result.events, previous.events)
  const review = { ...result, fromSha256: previous.sha256, fromVersion: previous.version,
    changes: { permissions, events }, requiresApproval: !!(permissions.added.length || events.added.length),
    upgraded: false }
  if (!pin && !from && !approve) return review
  if (!pin || !from) throw Error('Upgrade requires --sha256 NEW --from INSTALLED')
  if (review.requiresApproval && !approve) throw Error('Review new access before using --approve-access')
  const staging = mkdtempSync(join(library, '.upgrade-'))
  try {
    const next = join(staging, 'next')
    writeFileSync(next, payload, { flag: 'wx', mode: 0o600 })
    renameSync(next, path)
  } finally {
    rmSync(staging, { recursive: true, force: true })
  }
  return { ...review, upgraded: true }
}

function run() {
  if (command === "native") {
    const { files, manifest } = inspect(target, undefined, false)
    return JSON.parse(compile(files, manifest))
  }
  if (command === "installed") {
    const { result, payload } = executableArchive(installedPath(target))
    if (result.id !== target) throw Error("Installed plugin ID mismatch")
    return JSON.parse(payload)
  }
  if (command === 'list') {
    if (!existsSync(library)) return []
    return readdirSync(library).filter(name => name.endsWith('.plunder-plugin')).sort()
      .map(name => executableArchive(join(library, name)).result)
  }
  if (command === 'remove') {
    const path = installedPath(target)
    const { result } = executableArchive(path)
    if (result.id !== target) throw Error('Installed plugin ID mismatch')
    unlinkSync(path)
    return { removed: target, sha256: result.sha256 }
  }
  function take(flag) {
    if (options[0] !== flag) return
    options.shift()
    if (!options.length) throw Error('Missing value for ' + flag)
    return options.shift()
  }
  const preview = command === 'inspect' && options[0] === '--preview'
  if (preview) options.shift()
  const pin = take('--sha256')
  if (command === 'upgrade') {
    const from = take('--from')
    const approve = options[0] === '--approve-access'
    if (approve) options.shift()
    if (options.length) throw Error('Unexpected upgrade option')
    return upgrade(target, pin, from, approve)
  }
  const baselinePath = take('--compare-to')
  const baselinePin = baselinePath === undefined ? undefined : take('--baseline-sha256')
  if (options.length) throw Error('Unexpected inspection option')
  if (command === 'install') {
    if (!pin || baselinePath !== undefined) throw Error('Install requires --sha256 DIGEST')
    const { payload, result } = executableArchive(target, pin)
    mkdirSync(library, { recursive: true, mode: 0o700 })
    result.path = installedPath(result.id)
    writeFileSync(result.path, payload, { flag: 'wx', mode: 0o600 })
    return result
  }
  if (command === 'inspect' && target.endsWith('.plunder-plugin')) {
    if (baselinePath !== undefined) throw Error('Comparison requires source archives')
    return executableArchive(target, pin).result
  }
  const { result, files, manifest } = inspect(target, pin, command === 'inspect')
  if (command === 'preview' || preview) {
    result.translationKeys = Object.fromEntries(Object.keys(manifest.strings).sort()
      .map(locale => [locale, Object.keys(manifest.strings[locale]).sort()]))
    Object.assign(result, { actions: manifest.messageActions, views: manifest.views, preferences: manifest.preferences })
  }
  if (baselinePath !== undefined) {
    const { result: baseline, files: previous, manifest: prior } = inspect(baselinePath, baselinePin, true)
    if (result.id !== baseline.id) throw Error('Cannot compare different plugin IDs')
    const fields = (next, old) => ({
      ...delta(Object.keys(next), Object.keys(old)),
      changed: Object.keys(next).filter(key => Object.hasOwn(old, key) &&
        !isDeepStrictEqual(next[key], old[key])).sort()
    })
    // Compare the relative order of retained declarations. An insertion
    // or deletion alone should not count as a reorder.
    const reordered = ['permissions', 'events', 'messageActions', 'views'].filter(key => {
      const next = manifest[key]
      const old = prior[key]
      return !isDeepStrictEqual(next.filter(x => old.includes(x)), old.filter(x => next.includes(x)))
    })
    const preferences = fields(manifest.preferences, prior.preferences)
    const locales = fields(manifest.strings, prior.strings)
    const affected = [...locales.added, ...locales.removed, ...locales.changed].sort()
    result.changes = {
      fromVersion: baseline.version, fromSha256: baseline.sha256,
      version: versionChange(result.version, baseline.version),
      metadata: ['author', 'entry', 'minimumHost', 'name', 'strings']
        .filter(key => !isDeepStrictEqual(manifest[key], prior[key])),
      files: Object.keys(files).filter(key => files[key] !== previous[key]).sort(),
      permissions: delta(manifest.permissions, prior.permissions),
      events: delta(manifest.events, prior.events),
      actions: delta(manifest.messageActions, prior.messageActions),
      views: delta(manifest.views, prior.views),
      reordered,
      locales,
      translationKeys: Object.fromEntries(affected.map(locale => [locale,
        fields(manifest.strings[locale] ?? {}, prior.strings[locale] ?? {})])),
      preferences,
      preferenceFields: Object.fromEntries(preferences.changed.map(key => [key,
        fields(manifest.preferences[key], prior.preferences[key]).changed]))
    }
  }
  return result
}

try {
  console.log(JSON.stringify(run()))
} catch (error) {
  console.error('Plugin inspection failed:', JSON.stringify(error.message.slice(0, 180)))
  process.exitCode = 1
}
