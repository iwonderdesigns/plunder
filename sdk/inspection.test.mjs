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
  const run = (command, path) => spawnSync(process.execPath,
    ['--input-type=module', '-e', inspect, '--', validator, '0.1.0', command, path],
    { cwd, encoding: 'utf8' })
  writeFileSync(join(cwd, 'manifest.json'), read('../plugins/follow-ups/manifest.json'))
  writeFileSync(join(cwd, 'index.mts'), 'throw Error("entry executed")')
  writeFileSync(join(cwd, 'test.mjs'), 'throw Error("test executed")')
  const result = run('package', '.')
  assert.equal(result.status, 0, result.stderr)
  const { path, sha256 } = JSON.parse(result.stdout)
  const checked = run('inspect', path)
  assert.equal(checked.status, 0, checked.stderr)
  assert.equal(JSON.parse(checked.stdout).sha256, sha256)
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
