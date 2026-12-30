// The validator is embedded by Rust. Never import code from the inspected folder.
import { stripTypeScriptTypes } from 'node:module'
import { isUtf8 } from 'node:buffer'
import { openSync, closeSync, readSync, writeFileSync, fstatSync, constants } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { join } from 'node:path'
import { createHash } from 'node:crypto'

const [validator, host, command, target, option, expected] = process.argv.slice(1)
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
try {
  const archive = command === 'inspect' ? JSON.parse(read(target, 8 * 1024 * 1024)) : undefined
  if (command === 'inspect' && (archive?.format !== 'plunder-source-1' ||
      Object.keys(archive).sort().join() !== 'files,format,sha256' ||
      hash(JSON.stringify(archive.files)) !== archive.sha256)) throw Error('Invalid source archive')
  if (option === '--sha256' && (!/^[0-9a-f]{64}$/.test(expected) || archive.sha256 !== expected))
    throw Error('Archive does not match the reviewed SHA-256')
  const files = archive ? archive.files : {
    'manifest.json': read(join(target, 'manifest.json'), 65536),
    'index.mts': read(join(target, 'index.mts'), 524288),
    'test.mjs': read(join(target, 'test.mjs'), 524288)
  }
  if (Object.keys(files).sort().join() !== 'index.mts,manifest.json,test.mjs' ||
      Object.values(files).some(value => typeof value !== 'string' || !value.isWellFormed() || !value.trim() ||
        Buffer.byteLength(value) > 524288) || Buffer.byteLength(files['manifest.json']) > 65536)
    throw Error('Invalid source files')
  const m = parseManifest(files['manifest.json'], host)
  if (m.resources.length) throw Error('Source preview does not package resources')
  for (const name of ['index.mts', 'test.mjs']) {
    const input = name === 'index.mts' ? stripTypeScriptTypes(files[name]) : files[name]
    const check = spawnSync(process.execPath, ['--check', '--input-type=module'], {
      input, stdio: ['pipe', 'ignore', 'ignore'], timeout: 10000
    })
    if (check.status !== 0) throw Error('Cannot parse ' + name)
  }
  const result = { id: m.id, version: m.version, permissions: m.permissions, events: m.events,
    sha256: hash(JSON.stringify(files)) }
  if (command === 'package') {
    result.path = m.id + '-' + m.version + '.plunder-source'
    writeFileSync(result.path, JSON.stringify({ format: 'plunder-source-1', files, sha256: result.sha256 }),
      { flag: 'wx', mode: 0o600 })
  }
  if (command === 'preview') Object.assign(result, { actions: m.messageActions, views: m.views, preferences: m.preferences })
  console.log(JSON.stringify(result))
} catch (error) {
  console.error('Plugin inspection failed:', JSON.stringify(error.message.slice(0, 180)))
  process.exitCode = 1
}
