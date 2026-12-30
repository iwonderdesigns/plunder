// Only run trusted local code. This fixture is not a plugin sandbox.
import type { Settings, Plugin, Context, Headers, Event, Events, Contributions, CommittedEvent } from './index.mts'

export function publicHeaders({ account, thread, id, from, to, subject, timestamp }: Headers): Headers {
  if (![account, thread, id, from, subject].every(v => typeof v === 'string') ||
      !account || !id || !Array.isArray(to) || !to.every(v => typeof v === 'string') || !Number.isFinite(timestamp))
    throw Error('Invalid headers')
  return { account, thread, id, from, to: [...to], subject, timestamp }
}

export function simulate<S extends Settings>(plugin: Plugin<S>, overrides: Partial<Context<S>['settings']> = {}, grant?: AbortSignal) {
  if (plugin.apiVersion !== 1) throw Error('Incompatible API')
  // Capture the reviewed declarations before calling any plugin code.
  const grants = new Set(plugin.permissions)
  const events = new Set(plugin.events)
  const values = new Map<string, unknown>()
  const settings = Object.fromEntries(Object.entries(plugin.preferences).map(([k, f]) => [k, f.default]))
  const requireAccess = (permission: Plugin<S>['permissions'][number]) => {
    if (grant?.aborted) throw Error('Grant revoked')
    if (!grants.has(permission)) throw Error('Missing permission: ' + permission)
  }
  const ui: Contributions = plugin.activate({
    settings: Object.assign(settings, overrides) as Context<S>['settings'],
    storage: {
      get<T>(key: string) { requireAccess('storage'); return structuredClone(values.get(key)) as T | undefined },
      set(key, value) { requireAccess('storage'); values.set(key, structuredClone(value)) }
    }
  })
  if (ui.messageActions) requireAccess('mail.headers')
  const hooks: NonNullable<Contributions['hooks']> = Object.freeze({ ...ui.hooks })
  for (const key of Object.keys(hooks) as Event[]) {
    if (!events.has(key)) throw Error('Undeclared event: ' + key)
    if (typeof hooks[key] !== 'function') throw Error('Invalid hook: ' + key)
    if (/Send|Receive/.test(key)) requireAccess('mail.headers')
  }
  const trace: string[] = []
  const errors: unknown[] = []
  let phase: 'cold' | 'starting' | 'ready' | 'closing' | 'closed' = 'cold'
  function committed(kind: CommittedEvent['kind'], mail: Headers, occurrence: string) {
    if (!mail.account || typeof occurrence !== 'string' || !occurrence) throw Error('Invalid event identity')
    const id = JSON.stringify([kind, mail.account, occurrence])
    return emit(kind, mail, Object.freeze({ apiVersion: 1, kind, account: mail.account, id }))
  }
  async function emit<K extends Event>(key: K, data: Events[K], event?: CommittedEvent) {
    if (grant?.aborted && key !== 'beforeShutdown' && key !== 'afterShutdown') {
      if (key === 'beforeSend') throw Error('Grant revoked')
      return
    }
    trace.push(key)
    if (!Object.hasOwn(hooks, key)) return
    try {
      const result = await hooks[key]?.(structuredClone(data), event)
      if (key === 'beforeSend' && result !== undefined) {
        if (!result || typeof result.cancel !== 'string') throw Error('Invalid send decision')
        requireAccess('send.cancel')
        if (!result.cancel?.trim()) throw Error('Cancellation needs a reason')
        return result.cancel
      }
      if (key === 'afterSend') return !grant?.aborted
    } catch (error) {
      if (key === 'beforeSend') throw error
      errors.push(error)
    }
  }
  function check(expected: string) {
    if (phase !== expected) throw Error('Host is ' + phase)
  }
  const received = new Set<string>()
  return {
    ui: { ...ui, hooks }, trace, errors,
    async start() {
      check('cold')
      phase = 'starting'
      await emit('beforeStartup', null)
      phase = 'ready'
      await emit('afterStartup', null)
    },
    async preflight(mail: Headers) {
      check('ready')
      return emit('beforeSend', publicHeaders(mail))
    },
    async accepted(mail: Headers, receipt: string = crypto.randomUUID()) {
      check('ready')
      return (await committed('afterSend', publicHeaders(mail), receipt)) === true
    },
    async send(mail: Headers, transport: () => Promise<void> = async () => {}) {
      check('ready')
      mail = publicHeaders(mail)
      const reason = await emit('beforeSend', mail)
      if (reason) return { sent: false, reason }
      await transport()
      await committed('afterSend', mail, crypto.randomUUID())
      return { sent: true }
    },
    async receive(mail: Headers) {
      check('ready')
      mail = publicHeaders(mail)
      const key = JSON.stringify([mail.account, mail.id])
      if (received.has(key)) return
      received.add(key)
      await emit('beforeReceive', mail)
      trace.push('stored')
      await committed('afterReceive', mail, mail.id)
    },
    async shutdown() {
      check('ready')
      phase = 'closing'
      await emit('beforeShutdown', null)
      phase = 'closed'
      trace.push('servicesClosed')
      await emit('afterShutdown', null)
    }
  }
}
