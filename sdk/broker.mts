// Trusted synthetic host only. Keep activation and storage separate per account.
import type { Headers, Plugin, Settings } from './index.mts'
import { bindManifest, parseManifest } from './manifest.mts'
import { simulate, publicHeaders } from './simulator.mts'

type Session = {
  id: string
  account: string
  grant: AbortController
  guard: boolean
  shortcut: string
  app: ReturnType<typeof simulate>
  tail: Promise<void>
  issued: number
  acknowledged: number
}
const key = (id: string, account: string) => JSON.stringify([id, account])

// Only async waits can be bounded in this trusted, single-threaded simulator.
// The native host uses a separate process to stop synchronous code.
class DeadlineExceeded extends Error {}

async function bounded<T>(work: Promise<T>, ms: number, signal?: AbortSignal): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined
  let abort: () => void = () => {}
  const deadline = new Promise<never>((_, reject) => {
    abort = () => reject(Error('Grant revoked'))
    if (signal?.aborted) return abort()
    signal?.addEventListener('abort', abort, { once: true })
    timer = setTimeout(() => reject(new DeadlineExceeded('Plugin callback timed out')), ms)
  })
  try {
    return await Promise.race([work, deadline])
  } finally {
    clearTimeout(timer)
    signal?.removeEventListener('abort', abort)
  }
}

export class Broker {
  readonly #timeout: number
  constructor(timeoutMs = 2000) {
    if (!Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 2000)
      throw Error('Invalid callback timeout')
    this.#timeout = timeoutMs
  }

  #starting = new Map<string, { account: string, grant: AbortController }>()
  #sessions = new Map<string, Session>()

  async enable(json: string, plugin: Plugin<Settings>, account: string, approved: string[], shortcut = '') {
    const manifest = parseManifest(json, '0.1.0')
    if (!account || manifest.permissions.some(p => !approved.includes(p))) throw Error('Review grants')
    const id = manifest.id
    const slot = key(id, account)
    if (this.#sessions.has(slot) || this.#starting.has(slot)) throw Error('Disable previous version first')
    // Reserve the slot before activation. A hook may revoke its own startup.
    const grant = new AbortController()
    this.#starting.set(slot, { account, grant })
    try {
      const app = simulate(bindManifest(manifest, plugin), {}, grant.signal)
      const guard = manifest.events.includes('beforeSend')
      if (guard && !app.ui.hooks.beforeSend) throw Error('Missing send check')
      if (grant.signal.aborted) throw Error('Activation revoked')
      // Queue incoming mail behind startup, including synchronous startup hooks.
      const started = bounded(Promise.resolve().then(() => app.start()), this.#timeout, grant.signal)
      this.#sessions.set(slot, { id, account, shortcut, app, guard, grant, tail: started, issued: 0, acknowledged: 0 })
      await started
      if (grant.signal.aborted) {
        await bounded(app.shutdown(), this.#timeout)
        throw Error('Activation revoked')
      }
    } catch (error) {
      this.#sessions.delete(slot)
      grant.abort()
      throw error
    } finally {
      this.#starting.delete(slot)
    }
  }

  async revoke(id: string, account: string) {
    const slot = key(id, account)
    const starting = this.#starting.get(slot)
    if (starting) {
      starting.grant.abort()
      this.#sessions.delete(slot)
      return
    }
    const session = this.#sessions.get(slot)
    if (!session) return
    this.#sessions.delete(slot)
    session.grant.abort()
    await session.tail
    await bounded(session.app.shutdown(), this.#timeout)
  }

  #for(account: string) {
    return [...this.#sessions.values()].filter(s => s.account === account)
      .sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0)
  }

  timedOut(id: string, account: string) {
    return this.#sessions.get(key(id, account))?.grant.signal.reason instanceof DeadlineExceeded
  }

  async #observe(session: Session, work: () => Promise<boolean>) {
    const { grant } = session
    if (grant.signal.aborted) return false
    try {
      return await bounded(work(), this.#timeout, grant.signal)
    } catch (error) {
      if (error instanceof DeadlineExceeded) grant.abort(error)
      if (!grant.signal.aborted) throw error
      return false
    }
  }

  shortcut(account: string, chord: string) {
    const matches = this.#for(account).filter(s => !s.grant.signal.aborted && chord && s.shortcut === chord)
    if (matches.length > 1) throw Error('Shortcut conflict')
    return matches[0]?.id
  }

  // A delayed send must keep its original required checks even if the host
  // later changes policy. Re-enabling the same ID creates a new grant.
  prepareSend(headers: Headers, revision: number, required: string[]) {
    const mail = publicHeaders(headers)
    const grants = required.map(id => {
      const session = this.#sessions.get(key(id, mail.account))
      if (!session?.guard) throw Error('Required send check unavailable')
      return session
    })
    let claimed = false
    return async (currentRevision: number, currentRequired: string[], transport: (mail: Headers) => Promise<void>) => {
      if (claimed || revision !== currentRevision) throw Error('Stale submission')
      if (grants.some(s => this.#sessions.get(key(s.id, mail.account)) !== s))
        throw Error('Send grants changed')
      const checks = [...currentRequired, ...grants.map(s => s.id)]
      return this.send(mail, checks, async () => {
        if (claimed) throw Error('Stale submission')
        claimed = true
        await transport(publicHeaders(mail))
      })
    }
  }

  async send(headers: Headers, required: string[], transport: () => Promise<void>) {
    const mail = publicHeaders(headers)
    const activating = () => [...this.#starting.values()].some(s => s.account === mail.account)
    if (activating()) throw Error('Send checks starting')
    const sessions = this.#for(mail.account)
    if (required.some(id => !sessions.some(s => s.id === id && s.guard)))
      throw Error('Required send check unavailable')
    const current = (s: Session) => this.#sessions.get(key(s.id, mail.account)) === s
    const deadline = performance.now() + 5000
    for (const s of sessions) {
      if (!s.guard) continue
      if (s.grant.signal.aborted) throw Error('Send check unavailable')
      const remaining = deadline - performance.now()
      if (remaining <= 0) throw new DeadlineExceeded('Send checks timed out')
      const check = s.tail.then(() => {
        if (!current(s) || s.grant.signal.aborted) throw Error('Send grants changed')
        return s.app.preflight(mail)
      })
      // Include queue time. Leave the expired guard registered so subsequent
      // sends stay held until the host explicitly replaces the failed grant.
      const result = bounded(check, Math.min(remaining, this.#timeout), s.grant.signal)
        .catch(error => {
          if (error instanceof DeadlineExceeded) s.grant.abort(error)
          if (!current(s)) throw Error('Send grants changed')
          throw error
        })
      // A failed check holds this send without poisoning receipt of later mail.
      s.tail = result.then(() => {}, () => {})
      const reason = await result
      if (reason) return { sent: false, reason }
    }
    if (sessions.some(s => s.guard && s.grant.signal.aborted) ||
        activating() || this.#for(mail.account).length !== sessions.length || !sessions.every(current))
      throw Error('Send grants changed')
    const receipt = crypto.randomUUID()
    await transport()
    const observers = sessions.filter(s => current(s) && !s.grant.signal.aborted && s.app.ui.hooks.afterSend)
    const attempts = observers.map(s => this.#delivery(s, mail, receipt))
    const results = await Promise.all(attempts.map(attempt => attempt.retry()))
    const pending = attempts.filter((_, i) => !results[i] && current(observers[i]))
    return pending.length ? { sent: true, pending } : { sent: true }
  }

  // Only the synthetic host owns this handle. It never captures transport.
  #delivery(session: Session, mail: Headers, receipt: string) {
    const { id, account } = session
    const sequence = ++session.issued
    const current = () => this.#sessions.get(key(id, account)) === session
    const retry = () => {
      const attempt = session.tail.then(async () => {
        if (!current()) return false
        if (sequence <= session.acknowledged) return true
        if (sequence !== session.acknowledged + 1) return false
        const done = await this.#observe(session, () => session.app.accepted(mail, receipt))
        if (!done || !current()) return false
        session.acknowledged = sequence
        return true
      })
      session.tail = attempt.then(() => {}, () => {})
      return attempt
    }
    return Object.freeze({ id, account, retry })
  }

  async receive(headers: Headers) {
    const mail = publicHeaders(headers)
    await Promise.all(this.#for(mail.account).map(s => {
      s.tail = s.tail.then(async () => {
        if (this.#sessions.get(key(s.id, mail.account)) !== s) return
        await this.#observe(s, async () => {
          await s.app.receive(mail)
          return true
        })
      })
      return s.tail
    }))
  }
}
