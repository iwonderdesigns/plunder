// Trusted synthetic host only. Keep activation and storage separate per account.
import type { Headers, Plugin, Settings } from './index.mts'
import { bindManifest, parseManifest } from './manifest.mts'
import { simulate, publicHeaders } from './simulator.mts'

type Session = {
  id: string
  account: string
  guard: boolean
  shortcut: string
  app: ReturnType<typeof simulate>
  tail: Promise<void>
}
const key = (id: string, account: string) => JSON.stringify([id, account])

export class Broker {
  #sessions = new Map<string, Session>()

  async enable(json: string, plugin: Plugin<Settings>, account: string, approved: string[], shortcut = '') {
    const manifest = parseManifest(json, '0.1.0')
    if (!account || manifest.permissions.some(p => !approved.includes(p))) throw Error('Review grants')
    const id = manifest.id
    const slot = key(id, account)
    if (this.#sessions.has(slot)) throw Error('Disable previous version first')
    const app = simulate(bindManifest(manifest, plugin))
    const guard = manifest.events.includes('beforeSend')
    if (guard && !app.ui.hooks?.beforeSend) throw Error('Missing send check')
    const session = { id, account, shortcut, app, guard, tail: app.start() }
    this.#sessions.set(slot, session)
    await session.tail
  }

  async revoke(id: string, account: string) {
    const slot = key(id, account)
    const session = this.#sessions.get(slot)
    if (!session) return
    this.#sessions.delete(slot)
    await session.tail
    await session.app.shutdown()
  }

  #for(account: string) {
    return [...this.#sessions.values()].filter(s => s.account === account)
      .sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0)
  }

  shortcut(account: string, chord: string) {
    const matches = this.#for(account).filter(s => chord && s.shortcut === chord)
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
    const sessions = this.#for(mail.account)
    if (required.some(id => !sessions.some(s => s.id === id && s.guard)))
      throw Error('Required send check unavailable')
    const current = (s: Session) => this.#sessions.get(key(s.id, mail.account)) === s
    for (const s of sessions) {
      if (!s.guard) continue
      const result = s.tail.then(() => {
        if (!current(s)) throw Error('Send grants changed')
        return s.app.preflight(mail)
      })
      // A failed check holds this send without poisoning receipt of later mail.
      s.tail = result.then(() => {}, () => {})
      const reason = await result
      if (reason) return { sent: false, reason }
    }
    if (this.#for(mail.account).length !== sessions.length || !sessions.every(current))
      throw Error('Send grants changed')
    await transport()
    await Promise.all(sessions.map(s => {
      s.tail = s.tail.then(async () => {
        if (current(s)) await s.app.accepted(mail)
      })
      return s.tail
    }))
    return { sent: true }
  }

  async receive(headers: Headers) {
    const mail = publicHeaders(headers)
    await Promise.all(this.#for(mail.account).map(s => {
      s.tail = s.tail.then(async () => {
        if (this.#sessions.get(key(s.id, mail.account)) === s) await s.app.receive(mail)
      })
      return s.tail
    }))
  }
}
