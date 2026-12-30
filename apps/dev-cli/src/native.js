(async (plugin, metadata) => {
  const manifest = JSON.parse(metadata)
  for (const key of ['id', 'version', 'apiVersion', 'permissions', 'events']) {
    if (JSON.stringify(plugin[key]) !== JSON.stringify(manifest[key])) throw Error(key)
  }
  const settings = Object.fromEntries(Object.entries(manifest.preferences).map(([key, field]) => [key, field.default]))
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
  const actions = manifest.messageActions.filter(id => messageActions[id])
    .map(id => ({ id, label: messageActions[id].label, popover: messageActions[id].popover }))
  const views = manifest.views.filter(id => sidebar?.views[id])
    .map(id => ({ id, title: sidebar.views[id].title }))
  await lifecycle('beforeShutdown')
  await lifecycle('afterShutdown')
  return JSON.stringify({ id: manifest.id, version: manifest.version, actions, views, trace, settings })
})
