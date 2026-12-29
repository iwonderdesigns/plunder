import type { Scenario, Scope } from './scenario.mts'

export type Identity = { account: string; address: string; enabled: boolean }
export type Finding = { account: string; id: string; kind: 'tracker' | 'remote' | 'suspicious' }

// Fixture protection runs even when there is no dashboard subscription.
export function protect(account: string, id: string, remoteImages: number, trackers: number) {
  const findings: Finding[] = []
  if (remoteImages > 0) findings.push({ account, id, kind: 'remote' })
  if (trackers > 0) findings.push({ account, id, kind: 'tracker' })
  return { blocked: remoteImages + trackers, findings }
}

export function dashboard(host: Scenario, scope: Scope, events: Finding[]) {
  const grant = host.check(scope)
  if (!grant.reporting) throw Error('Reporting disabled')
  const seen = new Set<string>()
  const counts = { remote: 0, tracker: 0, suspicious: 0 }
  for (const { account, id, kind } of events) {
    if (account !== grant.account || (kind === 'suspicious' && !grant.securityFindings)) continue
    const key = JSON.stringify([id, kind])
    if (!seen.has(key)) counts[kind]++
    seen.add(key)
  }
  return counts
}

export function selectAlias(host: Scenario, scope: Scope, address: string, identities: Identity[]) {
  const { account, aliases } = host.check(scope)
  if (!aliases?.includes(address) ||
      !identities.some(i => i.account === account && i.address === address && i.enabled))
    throw Error('Alias unavailable')
  return address
}
