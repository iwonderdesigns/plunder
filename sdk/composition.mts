import type { Scenario, Scope } from './scenario.mts'

export type Part = {
  id: string; account: string; name: string; local: boolean; decrypted: boolean
}

export function browse(host: Scenario, scope: Scope, parts: Part[]) {
  const grant = host.check(scope)
  if (!grant.attachments) throw Error('Attachment access denied')
  return parts.filter(p => p.account === scope.account && (!p.decrypted || grant.decrypted))
    .map(({ id, name, local }) => ({ id, name, local }))
}

export function uploadPlan(host: Scenario, scope: Scope, parts: Part[], id: string, hops: string[]) {
  if (!host.check(scope).upload || !browse(host, scope, parts).some(p => p.id === id && p.local))
    throw Error('Upload denied')
  return { id, destination: host.destination(scope, hops) }
}

export function snippet(template: string, values: Record<string, string>) {
  return template.replace(/\{\{([a-z]+)\}\}/g, (_, key) => {
    if (!Object.hasOwn(values, key)) throw Error('Missing snippet field')
    return values[key]
  })
}

// Fixture ledger. Persist each returned checkpoint before simulating the next
// step. An unresolved transport requires reconciliation, never automatic retry.
export type Occurrence = Scope & { series: string; at: number; revision: number; action: string }
type Phase = 'approved' | 'uncertain' | 'accepted' | 'done'
export type Ledger = Record<string, { phase: Phase; token: string }>
export async function advanceSend(ledger: Ledger, occurrence: Occurrence,
  step: 'approve' | 'submit' | 'confirm' | 'finish', recheck: ReturnType<Scenario['queue']>) {
  const { account, plugin, series, at, revision, action } = occurrence
  if (!Number.isSafeInteger(at) || !Number.isSafeInteger(revision) || revision < 0 ||
      [series, action, account, plugin].some(s => typeof s !== 'string' || !s.trim()))
    throw Error('Review occurrence')
  const id = JSON.stringify([account, plugin, series, at])
  const token = JSON.stringify([id, revision, action, await recheck.fingerprint])
  const prior = ledger[id]
  recheck({ account, plugin })
  let phase: Phase
  if (step === 'approve' && (!prior || prior.phase === 'approved')) phase = 'approved'
  else if (prior?.token !== token) throw Error('Review occurrence')
  else if (step === 'submit' && prior.phase === 'approved') phase = 'uncertain'
  else if (step === 'confirm' && prior.phase === 'uncertain') phase = 'accepted'
  else if (step === 'finish' && prior.phase === 'accepted') phase = 'done'
  else throw Error('Review occurrence or reconcile previous submission')
  return { ...ledger, [id]: { token, phase } }
}
