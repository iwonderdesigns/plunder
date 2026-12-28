// This expression is the only invocation surface in a fresh QuickJS context.
// No loaders, native callbacks, Node globals or OS modules are installed.
;(input => {
  if (plugin.id !== 'plunder.follow-ups' || plugin.apiVersion !== 1 ||
      plugin.permissions.join(',') !== 'mail.headers,storage' ||
      !plugin.events.includes('afterReceive')) throw Error('Unexpected manifest')
  const { mail, items, received } = JSON.parse(input)
  let stored = items
  const ui = plugin.activate({
    settings: Object.fromEntries(Object.entries(plugin.preferences).map(([k, f]) => [k, f.default])),
    storage: {
      get(key) {
        if (key !== 'items') throw Error('Unknown key')
        return JSON.parse(JSON.stringify(stored))
      },
      set(key, value) {
        if (key !== 'items') throw Error('Unknown key')
        stored = value
      }
    }
  })
  // The reviewed fixture uses synchronous hooks and a fixed next-day reminder.
  const result = received ? ui.hooks.afterReceive(mail)
    : ui.messageActions.remind.run(mail, { time: mail.timestamp + 86400000, checked: true })
  if (result !== undefined) throw Error('Unsupported callback result')
  return JSON.stringify(stored)
})
