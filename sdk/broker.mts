// Trusted synthetic host only. Keep activation and storage separate per account.
import type { Headers, Plugin, Settings } from './index.mts'
import { bindManifest, parseManifest } from './manifest.mts'
import { simulate } from './simulator.mts'

type Session = {
  id: string
  account: string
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
    const session = { id, account, shortcut, app, tail: app.start() }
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

  async receive(headers: Headers) {
    const mail = structuredClone(headers)
    await Promise.all(this.#for(mail.account).map(s => {
      s.tail = s.tail.then(async () => {
        if (this.#sessions.get(key(s.id, mail.account)) === s) await s.app.receive(mail)
      })
      return s.tail
    }))
  }
}
