import { selectAlias, type Identity } from './privacy.mts'

// Policy exercises for trusted synthetic fixtures. No OS, network or mail transport.
export type Scope = { plugin: string; account: string }
export type Approval = Scope & {
  reporting?: boolean; securityFindings?: boolean; aliases?: string[]
  attachments?: boolean; upload?: boolean; ocr?: boolean; decrypted?: boolean
  draftRead?: boolean; draftWrite?: boolean; mailActions?: string[]
  domains?: string[]
  commands?: { executable: string; args: string[] }[]
  recipients?: string[]
}
type Submission = {
  alias?: string
  to: string[]; cc: string[]; bcc: string[]; generatedBy: string[]
}
export class Scenario {
  #grant: Approval | undefined
  #identities: Identity[] = []
  updateIdentities(identities: Identity[]) { this.#identities = structuredClone(identities) }
  constructor(approval: Approval) { this.#grant = structuredClone(approval) }
  revoke() { this.#grant = undefined }
  check(scope: Scope) {
    if (!this.#grant || this.#grant.account !== scope.account || this.#grant.plugin !== scope.plugin)
      throw Error('Scope denied')
    return structuredClone(this.#grant)
  }
  destination(scope: Scope, chain: string[]) {
    const { domains } = this.check(scope)
    if (!chain.length) throw Error('Missing destination')
    let url: URL | undefined
    for (const hop of chain) {
      url = new URL(hop, url)
      if (url.protocol !== 'https:' || url.username || url.password || url.port ||
          !domains?.includes(url.hostname)) throw Error('Destination denied')
    }
    return url!.href
  }
  command(scope: Scope, executable: string, args: string[]) {
    if (!this.check(scope).commands?.some(c => c.executable === executable &&
      c.args.length === args.length && c.args.every((arg, i) => arg === args[i])))
      throw Error('Command denied')
    return { executable, args: [...args] }
  }
  queue(scope: Scope, mail: Submission) {
    const request = structuredClone({ scope, mail })
    const review = () => {
      const { recipients } = this.check(request.scope)
      const { to, cc, bcc, generatedBy, alias } = request.mail
      if (alias !== undefined) selectAlias(this, request.scope, alias, this.#identities)
      if (![to, cc, bcc].every(Array.isArray)) throw Error('Recipient denied')
      const all = [...to, ...cc, ...bcc]
      if (!all.length || all.length > 100 ||
          all.some(r => typeof r !== 'string' || !r.trim() || !recipients?.includes(r)) ||
          new Set(all.map(r => r.toLowerCase())).size !== all.length) throw Error('Recipient denied')
      if (!Array.isArray(generatedBy) || generatedBy.length >= 4 ||
          new Set(generatedBy).size !== generatedBy.length ||
          [...generatedBy].some(id => typeof id !== 'string' || !id.trim() || id === request.scope.plugin))
        throw Error('Mail loop')
    }
    review()
    const dispatch = (caller: Scope = request.scope) => {
      this.check(caller)
      review()
      return [...request.mail.generatedBy, request.scope.plugin]
    }
    // Keep private recipients out of the serialized fixture ledger.
    const { to, cc, bcc, generatedBy } = request.mail
    const bytes = new TextEncoder().encode(JSON.stringify([request.mail.alias, to, cc, bcc, generatedBy]))
    const fingerprint = crypto.subtle.digest('SHA-256', bytes)
      .then(hash => Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, '0')).join(''))
    return Object.freeze(Object.assign(dispatch, { fingerprint }))
  }
}
