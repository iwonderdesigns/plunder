import test from 'node:test'
import assert from 'node:assert/strict'
import { advance, notify } from './automation.mts'

const profiles = [
  { id: 'office', alerts: true, accounts: ['work'], plugins: {
    automation: { enabled: true, settings: { mutedSender: 'robot@example.invalid' } },
    reminders: { enabled: true, settings: { time: '09:00' } }
  } },
  { id: 'weekend', alerts: false, accounts: ['home'], plugins: {
    automation: { enabled: true, settings: {} },
    reminders: { enabled: false, settings: { time: '11:00' } }
  } }
]
test('scheduled switches keep preferences and plugin settings separate across wake and replay', () => {
  const schedule = [{ id: 'mon', at: 200, profile: 'office' }, { id: 'sat', at: 100, profile: 'weekend' }]
  const start = { active: 'office', completed: [] }
  const sat = advance(profiles, schedule, start, 150)
  assert.equal(sat.current.plugins.reminders.enabled, false)
  assert.equal(notify(sat.current, 'home', 'friend@example.invalid'), false)
  sat.current.plugins.reminders.settings.time = '20:00'
  assert.equal(profiles[1].plugins.reminders.settings.time, '11:00')
  const mon = advance(profiles, schedule, JSON.parse(JSON.stringify(sat.checkpoint)), 220)
  assert.equal(mon.current.plugins.reminders.settings.time, '09:00')
  assert.equal(notify(mon.current, 'work', 'robot@example.invalid'), false)
  assert.equal(notify(mon.current, 'work', 'friend@example.invalid'), true)
  assert.equal(notify(mon.current, 'home', 'friend@example.invalid'), false)
  assert.deepEqual(advance(profiles, schedule, start, 220), mon)
  assert.deepEqual(advance(profiles, schedule, mon.checkpoint, 220), mon)
  const disabled = structuredClone(profiles)
  disabled[0].plugins.automation.enabled = false
  assert.equal(advance(disabled, schedule, start, 150).current.id, 'office')
})

import { evaluate, quote } from './automation.mts'
test('Focus restores the prior rule, unavailable conditions persist and notes stay private', () => {
  const p = structuredClone(profiles[0])
  p.plugins.focus = { enabled: true, settings: { contact: 'friend@example.invalid' } }
  assert.equal(notify(p, 'work', 'other@example.invalid'), false)
  assert.equal(notify(p, 'work', 'friend@example.invalid'), true)
  const saved = Object.freeze({ plugin: 'focus', field: 'group', value: 'team' })
  const fields = { group: 'team' }
  assert.equal(evaluate(p, saved, fields), 'match')
  p.plugins.focus.enabled = false
  assert.equal(evaluate(p, saved, fields), 'unavailable')
  assert.equal(notify(p, 'work', 'other@example.invalid'), true)
  assert.equal(notify(p, 'work', 'robot@example.invalid'), false)
  p.plugins.focus.enabled = true
  assert.equal(evaluate(p, saved, fields), 'match')
  for (const kind of ['reply','forward']) {
    const source = { subject: 'Sample', body: 'Original' }
    assert.deepEqual(quote(kind, { ...source, privateNote: 'private' }), quote(kind, source))
  }
})

import { preview, arrivals } from './search.mts'
test('smart folder preview is inert, skips missing operators and suppresses replay', () => {
  const profile = structuredClone(profiles[0])
  const folder = { id: 'due', account: 'work', condition: { plugin: 'reminders', field: 'due', value: 'today' } }
  const hit = { id: '1', sender: 'friend@example.invalid', account: 'work', source: 'new', fields: { due: 'today' } }
  const batch = [hit, hit, { ...hit, account: 'home' }, { ...hit, id: '2', source: 'history' },
    { ...hit, id: '3', source: 'echo' }, { ...hit, id: '4', fields: {} }]
  assert.deepEqual(preview(profile, folder, batch).map(row => row.result),
    ['match','match','match','match','unavailable'])
  const first = arrivals(profile, folder, batch, [])
  assert.deepEqual(first.alerts, ['1'])
  assert.deepEqual(arrivals(profile, folder, batch, JSON.parse(JSON.stringify(first.completed))).alerts, [])
  profile.plugins.reminders.enabled = false
  assert.ok(preview(profile, folder, batch).every(r => r.result === 'unavailable'))
  assert.deepEqual(arrivals(profile, folder, batch, []).alerts, [])
})

test('invalid clocks and ambiguous schedules cannot switch profiles or consume jobs', () => {
  const start = { active: 'office', completed: [] }
  const job = { id: 'sat', at: 100, profile: 'weekend' }
  for (const now of [NaN, Infinity, undefined, 100.5])
    assert.throws(() => advance(profiles, [job], start, now), /clock/)
  for (const other of [{ ...job, at: 101 }, { ...job, id: '' }, { ...job, id: 'other', at: NaN }])
    assert.throws(() => advance(profiles, [job, other], start, 200), /schedule/)
  assert.throws(() => advance([...profiles, profiles[0]], [job], start, 100), /profile/)
  assert.deepEqual(start, { active: 'office', completed: [] })
})

test('smart folder alerts respect Focus, sender mutes and global suppression across replay', () => {
  const profile = structuredClone(profiles[0])
  const folder = { id: 'due', account: 'work', condition: { plugin: 'reminders', field: 'due', value: 'today' } }
  const hit = { account: 'work', source: 'new', fields: { due: 'today' } }
  const batch = ['friend@example.invalid', 'robot@example.invalid', 'other@example.invalid', undefined]
    .map((sender, i) => ({ ...hit, sender, id: String(i) }))
  profile.plugins.focus = { enabled: true, settings: { contact: 'friend@example.invalid' } }
  const first = arrivals(profile, folder, batch, [])
  assert.deepEqual(first.alerts, ['0'])
  profile.plugins.focus.enabled = false
  assert.deepEqual(arrivals(profile, folder, batch, first.completed).alerts, [])
  assert.deepEqual(arrivals(profile, folder, batch, []).alerts, ['0', '2'])
  profile.alerts = false
  const muted = arrivals(profile, folder, batch, [])
  assert.deepEqual(muted.alerts, [])
  profile.alerts = true
  assert.deepEqual(arrivals(profile, folder, batch, muted.completed).alerts, [])
})

test('Focus combines contact and label and keeps paused notifications subject to mutes', () => {
  const p = structuredClone(profiles[0])
  const settings = { account: 'work', contact: 'Maya@example.invalid', label: 'Studio', paused: false }
  p.plugins.focus = { enabled: true, settings }
  const folder = { id: 'studio', account: 'work', condition: { plugin: 'reminders', field: 'due', value: 'today' } }
  const mail = { account: 'work', sender: 'maya@example.invalid', source: 'new', fields: { due: 'today', label: 'Studio' } }
  const messages = [{ ...mail, id: 'match' }, { ...mail, id: 'other', fields: { due: 'today' } }]
  const first = arrivals(p, folder, messages, [])
  assert.deepEqual(first.alerts, ['match'])
  settings.paused = true
  assert.deepEqual(arrivals(p, folder, messages, first.completed).alerts, [])
  assert.equal(notify(p, 'work', 'other@example.invalid'), true)
  assert.equal(notify(p, 'work', 'robot@example.invalid'), false)
  settings.paused = false
  assert.equal(notify(p, 'work', 'maya@example.invalid'), false)
})
