// This expression is the only invocation surface in a fresh QuickJS context.
// No loaders, native callbacks, Node globals or OS modules are installed.
;(input => {
  if (plugin.id !== 'plunder.follow-ups' || plugin.apiVersion !== 1 ||
      plugin.permissions.join(',') !== 'mail.headers,storage' ||
      !plugin.events.includes('afterSend') || !plugin.events.includes('afterReceive')) throw Error('Unexpected manifest')
  const { mail, items, received, sent, reminder, edit, settings, event } = JSON.parse(input)
  if (!Array.isArray(items) || items.some(row => row?.account !== 'work' || typeof row.done !== 'boolean'))
    throw Error('Invalid storage scope')
  const fields = ['account', 'thread', 'id', 'from', 'subject']
  if (edit ? mail !== undefined : (
    mail?.account !== 'work' || Object.keys(mail).length !== fields.length + 2 ||
    fields.some(key => typeof mail[key] !== 'string') || !mail.id || !mail.thread ||
    !Number.isSafeInteger(mail.timestamp) || !Array.isArray(mail.to) ||
    mail.to.some(address => typeof address !== 'string')
  )) throw Error('Invalid header projection')
  let committed
  if (sent || received) {
    const kind = sent ? 'afterSend' : 'afterReceive'
    if (edit || (sent && received) || mail?.account !== 'work' ||
        typeof mail.id !== 'string' || !mail.id || event?.apiVersion !== 1 ||
        event.kind !== kind || event.account !== mail.account ||
        event.id !== JSON.stringify([kind, mail.account, mail.id])) throw Error('Invalid receipt')
    committed = Object.freeze({ apiVersion: 1, kind, account: mail.account, id: event.id })
  } else if (event != null) throw Error('Unexpected receipt')
  let stored = items
  const ui = plugin.activate({
    settings: settings ?? Object.fromEntries(Object.entries(plugin.preferences).map(([k, f]) => [k, f.default])),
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
  // The reviewed fixture uses synchronous hooks.
  let result
  if (edit) {
    // Locate the public row in its actual view without inspecting private storage.
    const now = Date.now()
    const match = Object.values(ui.sidebar.views).flatMap(view =>
      view.rows(now).filter(r => r.account === 'work' && r.thread === '1')
        .map(row => ({ row, actions: view.actions })))
    if (match.length !== 1) throw Error('Ambiguous or missing reminder')
    const { row, actions } = match[0]
    result = edit.time === null ? actions.complete(row.id) : actions.reschedule(row.id, edit.time)
  } else {
    if (sent) {
      result = ui.hooks.afterSend(mail, committed)
    } else if (received) {
      result = ui.hooks.afterReceive(mail, committed)
    } else {
      const [hour, minute] = (settings?.time ?? '09:00').split(':').map(Number)
      const tomorrow = new Date(mail.timestamp).setUTCHours(24 + hour, minute, 0, 0)
      result = ui.messageActions.remind.run(mail, reminder ?? { time: tomorrow, checked: settings?.cancel ?? true })
    }
  }
  if (result !== undefined) throw Error('Unsupported callback result')
  return JSON.stringify(stored)
})
