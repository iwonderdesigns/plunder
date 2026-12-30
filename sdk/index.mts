// Experimental Plunder plugin API. Data returned by views is rendered by the host.
export type Headers = {
  account: string; thread: string; id: string; from: string; to: string[]
  subject: string; timestamp: number
}
export type Events = {
  beforeStartup: null; afterStartup: null
  beforeSend: Headers; afterSend: Headers
  beforeReceive: Headers; afterReceive: Headers
  beforeShutdown: null; afterShutdown: null
}
export type Event = keyof Events
export type Decision = { cancel: string }
type Result<T> = T | Promise<T>
export type CommittedEvent = Readonly<{
  apiVersion: 1; kind: 'afterSend' | 'afterReceive'; account: string; id: string
}>
type Hooks = {
  [K in Event]?: (data: Events[K], event?: CommittedEvent) => Result<K extends 'beforeSend' ? void | Decision : void>
}
export type Field =
  | { type: 'toggle'; label: string; default: boolean }
  | { type: 'time'; label: string; default: string }
export type Settings = Record<string, Field>
export type Context<S extends Settings> = {
  settings: { readonly [K in keyof S]: S[K]['default'] extends boolean ? boolean : string }
  storage: { get<T>(key: string): T | undefined; set<T>(key: string, value: T): void }
}
export type Row = { id: string; title: string; subtitle: string; time: number; account: string; thread: string }
export type Contributions = {
  hooks?: Hooks
  messageActions?: Record<string, {
    label: string; icon: string
    run: (message: Headers, input: { time: number; checked?: boolean }) => Result<void>
    popover: { title: string; checkbox: string; checked: boolean }
  }>
  sidebar?: { title: string; icon: string; views: Record<string, {
    title: string; rows: (now: number) => Row[]
    actions: Record<string, (id: string, time?: number) => void>
  }> }
}
export type Plugin<S extends Settings> = {
  apiVersion: 1; id: string; name: string; version: string
  permissions: ('mail.headers' | 'send.cancel' | 'storage')[]
  events: Event[]
  preferences: S
  activate: (context: Context<S>) => Contributions
}
export function definePlugin<S extends Settings>(plugin: Plugin<S>) { return plugin }
