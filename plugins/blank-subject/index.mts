import { definePlugin } from '../../sdk/index.mts'

export default definePlugin({
  apiVersion: 1, id: 'plunder.blank-subject', name: 'Subject check', version: '1.0.0',
  permissions: ['mail.headers', 'send.cancel'],
  events: ['beforeSend'],
  preferences: { enabled: { type: 'toggle', label: 'Require a subject', default: true } },
  activate({ settings }) {
    return { hooks: {
      beforeSend(mail) {
        if (settings.enabled && !mail.subject.trim()) return { cancel: 'Add a subject before sending.' }
      }
    } }
  }
})
