import QtQuick

// Only presentation is speculative. Always replay outstanding intents over
// the newest service headers, including when a different client writes.
QtObject {
    required property var app
    required property var service
    required property var feedback
    property int serial: 0
    property var pending: []
    readonly property var move: pending.filter(e => e.change.move).pop()

    function enqueue(action, args) {
        const m = app.current
        let change, patch
        if (action === "star") change = patch = {starred: !m.starred}
        else if (action === "read") change = patch = {unread: !m.unread}
        else if (action === "label") {
            change = {label: {from: m.label, to: args.label}}
            patch = {label: args.label}
        } else {
            const stored = m.folder === "archive" || m.folder === "trash"
            const to = action === "restore" ? m.origin ?? "inbox" : action
            change = {move: {from: m.folder, to}}
            patch = {folder: to, origin: stored ? m.origin : m.folder}
        }
        const request = {token: ++serial, target: app.target(m), change,
            base: app.committed.revision, contentRevision: m.contentRevision}
        if (!service.edit(JSON.stringify(request))) {
            feedback.show(qsTr("Mailbox busy. Try again."), false)
            return
        }
        if (change.move) feedback.hide()
        const edit = {token: serial, content: app.contentKey(m), action, change, patch,
            view: app.view, query: app.query, unread: app.onlyUnread}
        pending = pending.concat(edit)
        if (app.windowed) {
            app.position = Math.max(0, Math.min(app.position, app.rowCount - 1))
            app.selectedKey = app.messageKey(app.rowAt(app.position))
        }
        edit.neighbor = app.selectedKey
    }

    function project(raw) {
        if (!pending.length) return raw
        const page = Object.assign({}, raw)
        if (raw.counts) page.counts = Object.assign({}, raw.counts)
        function apply(m) {
            let row = m
            for (const e of pending) {
                if (app.contentKey(m) === e.content && (e.revision === undefined || e.revision > raw.revision))
                    row = Object.assign({}, row, e.patch)
            }
            return row
        }
        function count(m, key) {
            return Number((key === "drafts" || m.unread) && app.matches(m, key))
        }
        function visible(m) {
            return app.matches(m, app.view) && (!app.onlyUnread || m.unread)
        }
        page.messages = []
        for (const m of raw.messages) {
            const row = apply(m)
            if (row !== m) {
                page.unread += count(row, "inbox") - count(m, "inbox")
                if (page.counts) {
                    for (const key of Object.keys(page.counts))
                        page.counts[key] += count(row, key) - count(m, key)
                    if (!visible(row)) {
                        --page.total
                        continue
                    }
                }
            }
            page.messages.push(row)
        }
        if (raw.selected) {
            const selected = apply(raw.selected)
            page.selected = visible(selected) ? selected : null
        }
        return page
    }

    function receipt(token, accepted, revision, movement) {
        const edit = pending.find(e => e.token === token)
        if (!edit) return
        if (accepted) {
            edit.revision = revision
            edit.movement = movement
            reconcile()
            return
        }
        const restore = app.selectedKey === edit.neighbor && app.view === edit.view
            && app.query === edit.query && app.onlyUnread === edit.unread
        pending = pending.filter(e => e !== edit)
        if (restore) {
            const index = app.rows.findIndex(m => app.contentKey(m) === edit.content)
            if (index >= 0) {
                app.position = index + (app.state.start ?? 0)
                app.selectedKey = app.messageKey(app.rows[index])
            }
        }
        if (app.windowed) app.requestWindow()
        if (!app.locked) feedback.show(qsTr("Couldn’t update this mailbox."), false)
    }

    // The watch and request streams are independent. Wait for both before
    // exposing Undo, and bind it to the revision of this exact move.
    function reconcile() {
        const raw = app.committed
        const latest = move
        const remaining = pending.filter(e => (e.revision === undefined || e.revision > raw.revision))
        if (remaining.length === pending.length) return
        pending = remaining
        if (!latest || latest.revision === undefined || latest.revision > raw.revision
            || !raw.undo || latest.movement !== raw.moveRevision) return
        if (latest.undo) app.sendCommand({action: "undo", revision: latest.movement})
        else if (!app.locked) app.reportMove(latest.action, latest.movement)
    }
}
