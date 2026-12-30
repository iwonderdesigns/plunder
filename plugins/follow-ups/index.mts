import { definePlugin, type Headers, type Row } from '../../sdk/index.mts'

type Reminder = Row & { contact: string; since: number; cancel: boolean; done: boolean }

export default definePlugin({
  apiVersion: 1, id: 'plunder.follow-ups', name: 'Follow-ups', version: '1.0.0',
  permissions: ['mail.headers', 'storage'],
  events: ['afterSend', 'afterReceive'],
  preferences: {
    time: { type: 'time', label: 'Default time', default: '09:00' },
    cancel: { type: 'toggle', label: 'Cancel when the sender replies', default: true },
    automatic: { type: 'toggle', label: 'Remind me after sending', default: false },
    action: { type: 'toggle', label: 'Show message action', default: true },
    sidebar: { type: 'toggle', label: 'Show sidebar section', default: true }
  },
  activate({ settings, storage }) {
    const read = () => storage.get<Reminder[]>('items') ?? []
    const save = (rows: Reminder[]) => storage.set('items', rows)
    function schedule(mail: Headers, contact: string, time: number, cancel = settings.cancel, automatic = false) {
      const id = JSON.stringify([mail.account, mail.thread, contact])
      const rows = read()
      const prior = rows.find(r => r.id === id)
      if (automatic && prior) {
        if (prior.since >= mail.timestamp) return
        if (!prior.done) {
          // Keep the chosen deadline and cancellation rule, but only accept
          // replies newer than the most recent outgoing request.
          save(rows.map(r => r.id === id ? { ...r, since: mail.timestamp } : r))
          return
        }
      }
      save([...rows.filter(r => r.id !== id), {
        id, title: mail.subject, subtitle: contact, account: mail.account, thread: mail.thread,
        contact, since: mail.timestamp, time, cancel, done: false
      }])
    }
    const actions = {
      complete(id: string) { save(read().map(r => r.id === id ? { ...r, done: true } : r)) },
      reschedule(id: string, time?: number) {
        if (time === undefined || !Number.isFinite(time)) throw Error('Choose a date and time')
        save(read().map(r => r.id === id ? { ...r, done: false, time } : r))
      }
    }
    function view(title: string, matches: (row: Reminder, tomorrow: number) => boolean) {
      return { title, actions, rows(now: number) {
        const tomorrow = new Date(now).setHours(24, 0, 0, 0)
        return read().filter(r => matches(r, tomorrow)).sort((a,b) => a.time - b.time)
      } }
    }
    return {
      messageActions: settings.action ? {
        remind: {
          label: 'Follow up', icon: 'clock',
          popover: { title: 'Remind me', checkbox: 'Cancel if sender replies', checked: settings.cancel },
          run(mail, input) { schedule(mail, mail.from, input.time, input.checked) }
        }
      } : undefined,
      sidebar: settings.sidebar ? {
        title: 'Follow-ups', icon: 'clock',
        views: {
          today: view('Due today', (r, tomorrow) => !r.done && r.time < tomorrow),
          upcoming: view('Upcoming', (r, tomorrow) => !r.done && r.time >= tomorrow),
          completed: view('Completed', r => r.done)
        }
      } : undefined,
      hooks: {
        afterSend(mail) {
          if (!settings.automatic) return
          const [hour, minute] = settings.time.split(':').map(Number)
          const due = new Date(mail.timestamp).setHours(24 + hour, minute, 0, 0)
          for (const contact of mail.to) schedule(mail, contact, due, settings.cancel, true)
        },
        afterReceive(mail) {
          save(read().map(r => r.cancel && r.account === mail.account && r.thread === mail.thread &&
            r.contact === mail.from && mail.timestamp > r.since ? { ...r, done: true } : r))
        }
      }
    }
  }
})
