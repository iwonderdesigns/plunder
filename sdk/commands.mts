import type { Scenario, Scope } from './scenario.mts'

type Draft = { account: string; id: string; revision: number; body: string }
type Step = { kind: 'archive' | 'markRead' } | { kind: 'script'; executable: string; args: string[] }

export function editor(host: Scenario, scope: Scope, draft: Draft, executable: string, args: string[]) {
  const original = structuredClone(draft)
  const owner = structuredClone(scope)
  let applied = false
  const command = host.command(owner, executable, args)
  if (original.account !== owner.account || !host.check(owner).draftRead) throw Error('Draft access denied')
  return {
    command: structuredClone(command), text: original.body,
    apply(current: Draft, text: string) {
      host.command(owner, command.executable, command.args)
      if (!host.check(owner).draftWrite) throw Error('Edit denied')
      if (applied || !Number.isSafeInteger(original.revision + 1) || original.revision < 0 ||
          current.account !== original.account || current.id !== original.id ||
          current.revision !== original.revision || current.body !== original.body) throw Error('Stale draft')
      applied = true
      return { ...original, body: text, revision: original.revision + 1 }
    }
  }
}

export class Commands {
  #macros = new Map<string, Step[]>()
  #host: Scenario
  #scope: Scope
  constructor(host: Scenario, scope: Scope) {
    this.#host = host
    this.#scope = structuredClone(scope)
  }
  register(id: string, steps: Step[]) {
    this.#host.check(this.#scope)
    if (this.#macros.has(id) || !steps.length) throw Error('Invalid macro')
    this.#macros.set(id, steps.map(step => {
      if (step.kind === 'script') return { kind: 'script', ...this.#host.command(this.#scope, step.executable, step.args) }
      if (step.kind !== 'archive' && step.kind !== 'markRead') throw Error('Unsupported step')
      return { kind: step.kind }
    }))
  }
  disable() {
    this.#macros.clear()
    this.#host.revoke()
  }
  preview(id: string, account: string, provider: string[]) {
    const steps = this.#macros.get(id)
    if (!steps) throw Error('Missing command')
    const scope = { ...this.#scope, account }
    const grant = this.#host.check(scope)
    for (const step of steps) {
      if (step.kind === 'script') this.#host.command(scope, step.executable, step.args)
      else if (!grant.mailActions?.includes(step.kind)) throw Error('Action denied')
    }
    const remote = steps.every(s => s.kind !== 'script' && provider.includes(s.kind))
    return { route: remote ? 'provider' : 'local', steps: steps.map(s => s.kind) }
  }
}
