// Deterministic fixture clock. The caller owns the checkpoint and configuration.
export type Profile = {
  id: string
  alerts: boolean
  accounts: string[]
  plugins: Record<string, { enabled: boolean; settings: Record<string, boolean | string> }>
}
type Switch = { id: string; at: number; profile: string }
type Checkpoint = { active: string; completed: string[] }

export function advance(profiles: Profile[], schedule: Switch[], previous: Checkpoint, now: number) {
  if (!Number.isSafeInteger(now)) throw Error('Invalid clock')
  const byId = new Map(profiles.map(profile => [profile.id, profile]))
  if (byId.size !== profiles.length || profiles.some(p => !p.id?.trim())) throw Error('Invalid profile')
  const jobs = new Set<string>()
  for (const job of schedule) {
    if (!job.id?.trim() || jobs.has(job.id) || !Number.isSafeInteger(job.at)) throw Error('Invalid schedule')
    jobs.add(job.id)
  }
  const checkpoint = structuredClone(previous)
  const get = (id: string) => {
    const profile = byId.get(id)
    if (!profile) throw Error('Unknown profile')
    return structuredClone(profile)
  }
  let current = get(checkpoint.active)
  for (const job of [...schedule].sort((a, b) => a.at - b.at)) {
    if (job.at > now || checkpoint.completed.includes(job.id)) continue
    checkpoint.completed.push(job.id)
    if (!current.plugins.automation?.enabled) continue
    current = get(job.profile)
    checkpoint.active = current.id
  }
  return { checkpoint, current }
}

export function inFocus(profile: Profile, account: string, sender?: string, label?: string) {
  const focus = profile.plugins.focus
  if (!focus?.enabled || focus.settings.paused === true) return true
  const rule = focus.settings
  if (rule.account && rule.account !== account) return false
  if (rule.label && rule.label !== label) return false
  return !rule.contact || (typeof rule.contact === 'string' && rule.contact.toLowerCase() === sender?.toLowerCase())
}

export function notify(profile: Profile, account: string, sender?: string, label?: string) {
  if (!profile.alerts || !profile.accounts.includes(account)) return false
  if (!inFocus(profile, account, sender, label)) return false
  const rule = profile.plugins.automation
  const muted = rule?.enabled && rule.settings.mutedSender
  return !muted || (!!sender && muted !== sender)
}

export type Condition = { plugin: string; field: string; value: string }
export function evaluate(profile: Profile, condition: Condition, fields: Record<string, string>) {
  if (!Object.hasOwn(profile.plugins, condition.plugin) || !profile.plugins[condition.plugin].enabled ||
      !Object.hasOwn(fields, condition.field)) return 'unavailable'
  return fields[condition.field] === condition.value ? 'match' : 'miss'
}

// Outgoing quotes are projections. Never serialize the whole annotation record.
export function quote(kind: 'reply' | 'forward', source: { subject: string; body: string; privateNote?: string }) {
  return { subject: (kind === 'reply' ? 'Re: ' : 'Fwd: ') + source.subject,
    body: source.body.split('\n').map(line => '> ' + line).join('\n') }
}
