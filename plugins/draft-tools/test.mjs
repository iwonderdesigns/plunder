import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
const action = runInNewContext(readFileSync(new URL('./bundle.js', import.meta.url), 'utf8'))
const review = fields => JSON.parse(action(JSON.stringify({
  subject: 'Trip', recipient: 'reader@example.invalid', body: '{{subject}} for {{recipient}}', ...fields
})))
test('template values are literal and do not expand recursively', () => {
  assert.deepEqual(review({}), { body: 'Trip for reader@example.invalid', issues: [] })
  assert.equal(review({ body: '{{file}}', file: '$& {{subject}}' }).body, '$& {{subject}}')
})
test('review lists missing fields and keeps an unfilled attachment marker', () => {
  assert.deepEqual(review({ subject: '', body: '{{file}}' }), {
    body: '{{file}}', issues: ['Add a subject', 'Select a text attachment']
  })
})
