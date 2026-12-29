import test from 'node:test'
import assert from 'node:assert/strict'
import { simulate } from '../../sdk/simulator.mts'
import { parseManifest, bindManifest } from '../../sdk/manifest.mts'
import { readFileSync } from 'node:fs'
import fixtures from '../../sdk/conformance.json' with { type: 'json' }
import plugin from './index.mts'

test('blank-subject guard can hold, allow or propagate a transport failure', async () => {
  const manifest = parseManifest(readFileSync(new URL('manifest.json', import.meta.url), 'utf8'), fixtures.hostVersion)
  for (const enabled of [true, false]) {
    const app = simulate(bindManifest(manifest, plugin), { enabled })
    await app.start()
    let attempts = 0
    const result = await app.send({ ...fixtures.headers, subject: '  ' }, async () => { attempts++ })
    assert.equal(result.sent, !enabled)
    assert.equal(attempts, enabled ? 0 : 1)
    await assert.rejects(app.send(fixtures.headers, async () => { throw Error('offline') }), /offline/)
    assert.equal((await app.send(fixtures.headers)).sent, true)
    await app.shutdown()
    assert.deepEqual(app.errors, [])
  }
})
