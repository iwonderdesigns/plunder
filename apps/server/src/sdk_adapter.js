// Only compiled-in manifests and SDK entries reach this adapter. Each call
// gets a fresh context. The host supplies the projection and storage adapter.
function activateReviewed(settings, storage) {
  if (reviewed.apiVersion !== 1 || plugin.apiVersion !== reviewed.apiVersion ||
      plugin.id !== reviewed.id || plugin.version !== reviewed.version ||
      JSON.stringify(plugin.permissions) !== JSON.stringify(reviewed.permissions) ||
      JSON.stringify(plugin.events) !== JSON.stringify(reviewed.events))
    throw Error('Unexpected manifest')
  const defaults = Object.fromEntries(Object.entries(reviewed.preferences).map(([key, field]) => [key, field.default]))
  const ui = plugin.activate({ settings: Object.freeze({ ...defaults, ...settings }), storage })
  return {
    ui,
    emit(kind, headers, event) {
      if (!reviewed.events.includes(kind)) throw Error('Undeclared callback')
      return ui.hooks[kind](Object.freeze(headers), event)
    }
  }
}
