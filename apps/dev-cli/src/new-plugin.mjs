// Run with Node.js 24+ from the Plunder repository root.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'

const [slug, id, ...extra] = process.argv.slice(2)
if (extra.length || !slug || !id || !/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/.test(slug) ||
    !/^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/.test(id)) {
  console.error('Usage: node new-plugin.mjs subject-check example.subject-check')
  process.exit(2)
}
for (const file of ['sdk/index.mts', 'sdk/simulator.mts']) {
  readFileSync(file) // Fail before creating anything outside the expected workspace.
}
const dir = 'plugins/' + slug
const name = slug[0].toUpperCase() + slug.slice(1).replaceAll('-', ' ')
// Exclusive creation keeps a pre-existing directory and its files untouched.
mkdirSync(dir)
const manifest = {
  apiVersion: 1, id, name, version: '0.1.0', minimumHost: '0.1.0', author: 'Local developer',
  entry: 'bundle.js', permissions: [], events: [], preferences: {}, messageActions: [],
  views: [], strings: { en: { name } }, resources: []
}
writeFileSync(dir + '/manifest.json', JSON.stringify(manifest, null, 2) + '\n', { flag: 'wx' })
writeFileSync(dir + '/README.md', 'Review manifest.json and run plunder-dev plugin check plugins/' +
  slug + '. See ../../sdk/README.md for synthetic tests and migration.\n', { flag: 'wx' })
writeFileSync(dir + '/index.mts', `import { definePlugin } from '../../sdk/index.mts'

export default definePlugin({
  apiVersion: 1, id: '${id}', name: '${name}', version: '0.1.0',
  permissions: [],
  events: [],
  preferences: {},
  activate() {
    return {}
  }
})
`, { flag: 'wx' })

writeFileSync(dir + '/test.mjs', `import assert from 'node:assert/strict'
import test from 'node:test'
import { simulate } from '../../sdk/simulator.mts'
import plugin from './index.mts'

test('${name} starts and stops cleanly', async () => {
  const app = simulate(plugin)
  await app.start()
  await app.shutdown()
  assert.deepEqual(app.errors, [])
  assert.deepEqual(app.trace, [
    'beforeStartup', 'afterStartup', 'beforeShutdown', 'servicesClosed', 'afterShutdown'
  ])
})
`, { flag: 'wx' })
console.log('Created ' + dir + '. Run node --test ' + dir + '/test.mjs')
