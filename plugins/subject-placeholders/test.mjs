import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { simulate } from '../../sdk/simulator.mts'
import { parseManifest, bindManifest } from '../../sdk/manifest.mts'
import fixtures from '../../sdk/conformance.json' with { type: 'json' }
import plugin from './index.mts'

test('placeholder check is independent of the blank subject requirement', async () => {
  const manifest = parseManifest(readFileSync(new URL('manifest.json', import.meta.url), 'utf8'), fixtures.hostVersion)
  for (const enabled of [true, false]) {
    const app = simulate(bindManifest(manifest, plugin), { enabled })
    await app.start()
    for (const subject of ['', 'Meeting', 'Meeting {{date}}']) {
      let calls = 0
      const result = await app.send({ ...fixtures.headers, subject }, async () => { calls++ })
      assert.equal(result.sent, !enabled || subject !== 'Meeting {{date}}')
      assert.equal(calls, Number(result.sent))
    }
    await app.shutdown()
    assert.deepEqual(app.errors, [])
  }
})
