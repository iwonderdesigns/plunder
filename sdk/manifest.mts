// Parse static JSON before importing any plugin module. No plugin code runs here.
import type { Event, Plugin, Settings } from './index.mts'

type Prototype = Plugin<Settings>
export type Manifest = Omit<Prototype, 'activate'> & {
  author: string
  minimumHost: string
  entry: string
  messageActions: string[]
  macros?: Record<string, string[]>
  views: string[]
  strings: Record<string, Record<string, string>>
  resources: string[]
}

const events = ['beforeStartup', 'afterStartup', 'beforeSend', 'afterSend',
  'beforeReceive', 'afterReceive', 'beforeShutdown', 'afterShutdown'] satisfies Event[]
const permissions = ['mail.headers', 'storage', 'send.cancel'] satisfies Prototype['permissions']
const groups = [
  ['studio', 'travel', 'receipts', 'clearLabel'], ['snoozeDay', 'snoozeWeek'],
  ['read', 'unread'], ['star', 'unstar'], ['archive']
]
const identifier = /^[a-z][a-zA-Z0-9_-]*$/
const version = /^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/
const path = /^(?:[a-zA-Z0-9_-]+\/)*[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*$/

function check(ok: unknown, field: string): asserts ok {
  if (!ok) throw Error('Invalid manifest field: ' + field)
}
function record(value: unknown, field: string): asserts value is Record<string, unknown> {
  check(value && typeof value === 'object' && !Array.isArray(value), field)
}
function label(value: unknown): value is string {
  return typeof value === 'string' && !!value.trim()
}
function list(value: unknown, field: string, valid: (s: string) => boolean): asserts value is string[] {
  check(Array.isArray(value) && value.every(s => label(s) && valid(s)) &&
    new Set(value).size === value.length, field)
}
function parts(value: unknown, field: string) {
  check(label(value) && version.test(value), field)
  return value.split('.').map(n => BigInt(n))
}

export function parseManifest(json: string, hostVersion: string): Manifest {
  const m = JSON.parse(json)
  record(m, 'root')
  const fields = ['apiVersion', 'id', 'name', 'version', 'author', 'minimumHost', 'entry',
    'permissions', 'events', 'preferences', 'messageActions', 'views', 'strings', 'resources']
  if (Object.hasOwn(m, 'macros')) fields.push('macros')
  check(Object.keys(m).length === fields.length && fields.every(k => Object.hasOwn(m, k)), 'keys')
  check(m.apiVersion === 1, 'apiVersion')
  check(label(m.id) && /^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/.test(m.id), 'id')
  check(label(m.name) && label(m.author), 'name or author')
  parts(m.version, 'version')
  const host = parts(hostVersion, 'hostVersion')
  const minimum = parts(m.minimumHost, 'minimumHost')
  const diff = host.findIndex((n, i) => n !== minimum[i])
  check(diff === -1 || host[diff] > minimum[diff], 'minimumHost')
  check(label(m.entry) && path.test(m.entry) && m.entry.endsWith('.js'), 'entry')
  list(m.resources, 'resources', s => path.test(s) && s !== m.entry)
  list(m.messageActions, 'messageActions', s => identifier.test(s))
  if (m.macros !== undefined) {
    record(m.macros, 'macros')
    check(Object.keys(m.macros).length <= 16, 'macros')
    for (const [id, steps] of Object.entries(m.macros)) {
      check(id.length <= 60 && m.messageActions.includes(id), 'macros')
      list(steps, 'macros', s => groups.some(g => g.includes(s)))
      const kinds = steps.map(s => groups.findIndex(g => g.includes(s)))
      check(steps.length && new Set(kinds).size === steps.length &&
        (!steps.includes('archive') || (steps.at(-1) === 'archive' && !kinds.includes(1))), 'macros')
    }
  }
  list(m.views, 'views', s => identifier.test(s))
  list(m.events, 'events', s => events.some(e => e === s))
  list(m.permissions, 'permissions', s => permissions.some(p => p === s))
  if (m.messageActions.length || m.events.some(e => /Send|Receive/.test(e)))
    check(m.permissions.includes('mail.headers'), 'mail.headers')
  if (m.permissions.includes('send.cancel')) check(m.events.includes('beforeSend'), 'send.cancel')
  record(m.preferences, 'preferences')
  for (const [key, f] of Object.entries(m.preferences)) {
    record(f, key)
    check(identifier.test(key) && Object.keys(f).length === 3 && label(f.label) &&
      ((f.type === 'toggle' && typeof f.default === 'boolean') ||
       (f.type === 'time' && label(f.default) && /^([01]\d|2[0-3]):[0-5]\d$/.test(f.default))), key)
  }
  record(m.strings, 'strings')
  for (const [locale, strings] of Object.entries(m.strings)) {
    record(strings, locale)
    check(/^[a-z]{2,3}(-[A-Za-z0-9]+)*$/.test(locale) &&
      Object.entries(strings).every(([key, value]) => identifier.test(key) && label(value)), 'strings')
  }
  return m as Manifest
}

// Trusted simulator adapter. Only enable contributions declared in the static file.
export function bindManifest<S extends Settings>(m: Manifest, plugin: Plugin<S>): Plugin<S> {
  for (const key of ['apiVersion', 'id', 'name', 'version'] as const)
    check(m[key] === plugin[key], key)
  for (const key of ['permissions', 'events'] as const)
    check(JSON.stringify([...m[key]].sort()) === JSON.stringify([...plugin[key]].sort()), key)
  check(Object.keys(m.preferences).length === Object.keys(plugin.preferences).length &&
    Object.entries(m.preferences).every(([key, f]) => {
      const p = plugin.preferences[key]
      return p?.type === f.type && p.label === f.label && p.default === f.default
    }), 'preferences')
  return { ...plugin, activate(ctx) {
    const ui = plugin.activate(ctx)
    check(Object.keys(ui.messageActions ?? {}).every(k => m.messageActions.includes(k)), 'messageActions')
    check(Object.keys(ui.sidebar?.views ?? {}).every(k => m.views.includes(k)), 'views')
    return ui
  } }
}

// Structural schema for editors. parseManifest also enforces host compatibility
// and cross-field rules such as mail.headers on actions and mail events.
const text = { type: 'string', pattern: '\\S' }
const strings = (items: object) => ({ type: 'array', uniqueItems: true, items })
const ids = strings({ type: 'string', pattern: identifier.source })
const release = { type: 'string', pattern: version.source }
const closed = (properties: Record<string, unknown>) => ({
  type: 'object', additionalProperties: false, required: Object.keys(properties), properties
})
const base = closed({
    apiVersion: { const: 1 }, id: { type: 'string', pattern: '^[a-z][a-z0-9-]*(\\.[a-z][a-z0-9-]*)+$' },
    name: text, author: text, version: release, minimumHost: release,
    entry: { type: 'string', allOf: [{ pattern: path.source }, { pattern: '\\.js$' }] },
    events: strings({ enum: events }), permissions: strings({ enum: permissions }),
    resources: strings({ type: 'string', pattern: path.source }),
    messageActions: ids, views: ids,
    strings: { type: 'object', propertyNames: { pattern: '^[a-z]{2,3}(-[A-Za-z0-9]+)*$' },
      additionalProperties: { type: 'object', propertyNames: { pattern: identifier.source }, additionalProperties: text } },
    preferences: { type: 'object', propertyNames: { pattern: identifier.source }, additionalProperties: {
      oneOf: [
        closed({ type: { const: 'toggle' }, label: text, default: { type: 'boolean' } }),
        closed({ type: { const: 'time' }, label: text, default: { type: 'string', pattern: '^([01]\\d|2[0-3]):[0-5]\\d$' } })
      ]
    } }
  } satisfies Record<Exclude<keyof Manifest, 'macros'>, unknown>)
export const manifestSchema = {
  $schema: 'https://json-schema.org/draft/2020-12/schema',
  ...base,
  properties: { ...base.properties, macros: {
    type: 'object', maxProperties: 16, propertyNames: { pattern: identifier.source, maxLength: 60 },
    additionalProperties: { ...strings({ enum: groups.flat() }), minItems: 1, maxItems: 4 }
  } }
}
