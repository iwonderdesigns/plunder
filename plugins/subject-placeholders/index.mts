import { definePlugin } from '../../sdk/index.mts'

export default definePlugin({
  apiVersion: 1, id: 'plunder.subject-placeholders', name: 'Subject placeholders', version: '1.0.0',
  permissions: ['mail.headers', 'send.cancel'],
  events: ['beforeSend'],
  preferences: { enabled: { type: 'toggle', label: 'Stop unfilled subject placeholders', default: true } },
  activate({ settings }) {
    return { hooks: {
      beforeSend({ subject }) {
        const start = subject.indexOf('{{')
        if (settings.enabled && start >= 0 && subject.includes('}}', start + 2))
          return { cancel: 'Fill in the subject placeholders before sending.' }
      }
    } }
  }
})
