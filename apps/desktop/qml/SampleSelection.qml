import QtQuick

// Keep selection local to one view and revision. The service rejects stale
// batches atomically, including changes made through another window.
QtObject {
    id: selection
    required property var app
    required property var service
    required property var feedback
    property bool active: false
    property var picked: []
    property int anchor: -1
    property double base: 0
    property bool busy: false
    property bool moving: false
    property var receipt: null
    readonly property int count: picked.length
    readonly property bool available: app.ready && !busy && !app.pendingCount &&
        !app.changingView && !app.connected && !app.inAgenda && app.rowCount > 0 && app.view !== "drafts"
    readonly property bool canArchive: available && count > 0 &&
        picked.every(m => m.folder !== "archive" && m.folder !== "trash")
    readonly property string scope: JSON.stringify([app.activeView, app.query, app.onlyUnread])
    readonly property double revision: app.committed.revision ?? 0
    readonly property bool allLoaded: active && app.rows.length > 0 && app.rows.every(m => contains(m))
    onScopeChanged: clear()
    onRevisionChanged: {
        if (active && revision !== base) {
            clear()
            if (!busy && !app.locked) feedback.show(qsTr("Mailbox changed. Select conversations again."), false)
        }
        reconcile()
    }
    function contains(m) { return picked.some(item => app.messageKey(item) === app.messageKey(m)) }
    function clear() {
        active = false
        picked = []
        anchor = -1
    }
    function done() {
        clear()
        app.restoreMailFocus()
    }
    function begin() {
        if (!available) return
        base = revision
        anchor = app.position
        active = true
        app.reading = false
        app.rowView.forceActiveFocus(Qt.TabFocusReason)
    }
    function replace(items) {
        if (items.length > 100) {
            feedback.show(qsTr("Select up to 100 conversations."), false)
            return
        }
        picked = items
    }
    function selectPage(checked = true) {
        if (!available) return
        if (!active) begin()
        const rest = picked.filter(item => !app.rows.some(m => app.messageKey(m) === app.messageKey(item)))
        replace(checked ? rest.concat(app.rows) : rest)
        app.rowView.forceActiveFocus(Qt.TabFocusReason)
    }
    function select(index, range) {
        if (!available || index < 0 || index >= app.rowCount) return
        const m = app.rowAt(index)
        if (!m) return
        if (!active) {
            begin()
            const current = app.rowAt(anchor)
            if (!range && current && index !== anchor) picked = [current]
        }
        if (range) {
            const first = Math.min(anchor,index)
            const last = Math.max(anchor,index)
            const start = app.windowed ? app.state.start : 0
            if (first < start || last >= start + app.rows.length) {
                feedback.show(qsTr("Select a range within the loaded conversations."), false)
                return
            }
            replace(app.rows.slice(first - start, last - start + 1))
        } else {
            anchor = index
            replace(contains(m) ? picked.filter(item => app.messageKey(item) !== app.messageKey(m)) : picked.concat(m))
        }
        app.position = index
        app.rowView.forceActiveFocus(Qt.TabFocusReason)
        app.rowView.showCurrent()
    }
    function apply(action) {
        if (!active || !available || !count || base !== revision) return
        const targets = picked.map(m => app.target(m))
        if (!service.bulk(JSON.stringify({bulk: {base, targets, action}}))) {
            feedback.show(qsTr("Mailbox busy. Try again."), false)
            return
        }
        busy = true
        moving = action === "archive" || action === "trash"
        feedback.hide()
        done()
    }
    function finish(accepted, changed, revision) {
        if (!busy) return
        if (!accepted) {
            busy = false
            if (!app.locked) feedback.show(qsTr("Couldn’t update the selection. Refresh and try again."), false)
            return
        }
        receipt = {changed, revision}
        reconcile()
    }
    function reconcile() {
        if (!receipt || revision < receipt.revision) return
        const result = receipt
        receipt = null
        busy = false
        if (app.locked || app.connected) return
        // Only a matching committed snapshot identifies this batch's Undo.
        const undo = moving && result.changed > 0 && revision === result.revision && !!app.committed.undo
        feedback.revision = undo ? app.committed.moveRevision : 0
        feedback.show(qsTr("Conversations updated: %1").arg(result.changed), undo)
    }
    function reset() {
        clear()
        busy = false
        receipt = null
    }
}
