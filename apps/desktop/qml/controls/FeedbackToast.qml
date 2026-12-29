import QtQuick

// Keep one notice on screen. A burst can add at most two more turns.
// Duplicates update their count without extending the current timeout.
Toast {
    id: feedback
    property var notices: []
    property int overflow: 0
    multiline: true
    undoText: qsTr("Dismiss")
    undoName: "dismissFeedback"
    onUndo: advance()
    onExpired: advance()
    onPausedChanged: if (!paused && notices.length) display()

    function caption() {
        const first = notices[0]
        const line = first.count > 1 ? qsTr("%1 (×%2)").arg(first.message).arg(first.count) : first.message
        return overflow ? qsTr("%1 · %2 more").arg(line).arg(overflow) : line
    }
    function display() {
        if (!notices.length) {
            hide()
            text = ""
            return
        }
        warning = notices[0].error
        show(caption(), true)
    }
    function reset() {
        notices = []
        overflow = 0
        display()
    }
    function advance() {
        notices = notices.slice(1)
        overflow = 0
        display()
    }
    function post(message, error) {
        if (!message) return
        const index = notices.findIndex(n => n.message === message && n.error === error)
        if (index >= 0) {
            notices[index].count++
            text = caption()
            return
        }
        const entry = {message, error, count: 1}
        if (!notices.length || (error && !notices[0].error)) {
            notices = [entry]
            overflow = 0
            display()
            return
        }
        const next = notices.slice()
        const success = next.findIndex(n => !n.error)
        if (error && success >= 0) next.splice(success, 0, entry)
        else next.push(entry)
        if (next.length > 3) {
            next.pop()
            overflow++
            text = caption()
        }
        notices = next
    }
}
