(async (plugin, metadata, input) => {
  const fixture = JSON.parse(input)
  const now = fixture.now ?? 1798454700000
  const manifest = JSON.parse(metadata)
  for (const key of ['id', 'version', 'apiVersion', 'permissions', 'events']) {
    if (JSON.stringify(plugin[key]) !== JSON.stringify(manifest[key])) throw Error(key)
  }
  const settings = Object.fromEntries(Object.entries(manifest.preferences).map(([key, field]) => [key, fixture.settings?.[key] ?? field.default]))
  const state = new Map()
  function storage() {
    if (!manifest.permissions.includes('storage')) throw Error('storage')
    return state
  }
  const { hooks = {}, messageActions = {}, sidebar } = plugin.activate({
    settings, storage: { get: key => storage().get(key), set: (key, value) => storage().set(key, value) }
  })
  const trace = []
  async function lifecycle(name) {
    if (manifest.events.includes(name) && hooks[name]) {
      await hooks[name](null)
      trace.push(name)
    }
  }
  await lifecycle('beforeStartup')
  await lifecycle('afterStartup')
  const message = { account: 'work', id: 'preview', thread: 'thread',
      from: 'sender@example.invalid', to: ['recipient@example.invalid'],
      subject: 'Planning', timestamp: now, ...fixture.message }
  let decision = null
  const { action, event } = fixture
  if (action || event) {
    if (!manifest.permissions.includes('mail.headers') || (action && event)) throw Error('Expected a mail callback')
    if (action) {
      if (!manifest.messageActions.includes(action)) throw Error('Unknown action')
      await messageActions[action].run(message, fixture.input ?? { time: now })
      trace.push(action)
    } else {
      if (!manifest.events.includes(event) || !/^(before|after)(Send|Receive)$/.test(event)) throw Error('Unknown event')
      const committed = event.startsWith('after')
        ? { apiVersion: 1, kind: event, account: message.account, id: 'preview-event' } : undefined
      const response = await hooks[event](message, committed)
      if (event === 'beforeSend' && manifest.permissions.includes('send.cancel')) decision = response ?? null
      trace.push(event)
    }
  }
  const actions = manifest.messageActions.filter(id => messageActions[id])
    .map(id => ({ id, icon: messageActions[id].icon, label: messageActions[id].label, popover: messageActions[id].popover }))
  const views = manifest.views.filter(id => sidebar?.views[id])
    .map(id => ({ id, title: sidebar.views[id].title, rows: sidebar.views[id].rows(now) }))
  await lifecycle('beforeShutdown')
  await lifecycle('afterShutdown')
  return JSON.stringify({
    id: manifest.id, name: manifest.name, version: manifest.version,
    permissions: manifest.permissions, events: manifest.events,
    preferences: Object.entries(manifest.preferences).map(([key, field]) => ({ ...field, key, value: settings[key] })),
    sidebar: sidebar && { title: sidebar.title, icon: sidebar.icon },
    subject: message.subject, sender: message.from, actions, views, trace, settings, decision
  })
})
