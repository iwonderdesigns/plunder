import { browse, type Part } from './composition.mts'
import { evaluate, type Condition, type Profile } from './automation.mts'
import type { Scenario, Scope } from './scenario.mts'

export function ocrPlan(host: Scenario, scope: Scope, parts: Part[]) {
  if (!host.check(scope).ocr) throw Error('OCR disabled')
  return browse(host, scope, parts).filter(p => p.local).map(p => p.id)
}

type Arrival = { id: string; account: string; source: 'new' | 'history' | 'echo'; fields: Record<string, string> }
type Folder = { id: string; account: string; condition: Condition }

export function preview(profile: Profile, folder: Folder, messages: Arrival[]) {
  if (!profile.accounts.includes(folder.account)) throw Error('Account unavailable')
  return messages.filter(m => m.account === folder.account).map(m => ({
    id: m.id, source: m.source, result: evaluate(profile, folder.condition, m.fields)
  }))
}

export function arrivals(profile: Profile, folder: Folder, messages: Arrival[], completed: string[]) {
  const seen = new Set(completed)
  const alerts: string[] = []
  for (const { id, source, result } of preview(profile, folder, messages)) {
    const key = JSON.stringify([profile.id, folder.account, folder.id, id])
    if (source !== 'new' || result !== 'match' || seen.has(key)) continue
    seen.add(key)
    alerts.push(id)
  }
  return { alerts, completed: [...seen] }
}
