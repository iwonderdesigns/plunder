import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: pending
    required property var app
    required property var service
    property var rows: []
    property var draft: null
    property string operation: ""
    property string message: ""
    property bool awaitingResult: false
    property double now: Date.now()
    width: Math.min(860, parent.width - 48)
    height: Math.min(520, parent.height - 48)
    objectName: "pendingMail"
    function begin(mail) {
        if (app.locked || app.masked || app.disconnected) return
        draft = mail
        message = ""
        open()
        request("list")
    }
    function request(action) {
        if (operation || !visible || app.disconnected || app.locked || app.masked) return
        now = Date.now()
        operation = typeof action === "string" ? action : Object.keys(action)[0]
        if (!service.outbox(JSON.stringify(action))) {
            operation = ""
            message = qsTr("Mailbox busy. Try again.")
        }
    }
    function status(row) {
        switch (row.state) {
        case "queued": return qsTr("Simulating in %1 seconds").arg(Math.max(0, Math.ceil((row.dueMs - now) / 1000)))
        case "rejected": return qsTr("Not sent · rejected")
        case "held": return row.guardHeld ? qsTr("Not sent · plugin check") : qsTr("Not sent · held for review")
        case "dispatching": return qsTr("Sending")
        default: return qsTr("May have been sent")
        }
    }
    onOpened: done.forceActiveFocus(Qt.TabFocusReason)
    onClosed: {
        draft = null
        awaitingResult = false
        rows = []
        if (app.visible && !app.locked) app.restoreMailFocus()
    }
    Timer {
        interval: 1000
        running: pending.visible && !pending.app.masked
        repeat: true
        onTriggered: {
            pending.now = Date.now()
            if (!pending.operation) pending.request("list")
        }
    }
    Connections {
        target: pending.service
        function onDisconnectedChanged() {
            if (pending.service.disconnected) {
                pending.operation = ""
                pending.close()
            }
        }
        function onPending_result(payload) {
            const action = pending.operation
            pending.operation = ""
            if (!pending.visible) return
            pending.now = Date.now()
            const result = JSON.parse(payload)
            if (!result) {
                pending.message = action === "queue"
                    ? qsTr("Couldn’t queue the draft. Check recipients, attachments and pending mail.")
                    : qsTr("Couldn’t update pending mail. Check the current state.")
            } else if (action === "list") {
                if (pending.awaitingResult && !result.length && pending.rows.length)
                    pending.message = qsTr("No pending operations. Check Sent for completed simulations.")
                pending.awaitingResult = result.some(row => row.state === "queued")
                if (JSON.stringify(pending.rows) !== payload) pending.rows = result
            } else {
                pending.awaitingResult = false
                if (action === "queue") pending.draft = null
                pending.message = result.state === "accepted" ? qsTr("Accepted by the sample service.")
                    : result.state === "canceled" ? qsTr("Canceled. The draft is available to edit.")
                    : result.state === "uncertain" ? qsTr("No confirmation yet. Check again before taking action.") : ""
                pending.request("list")
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: 12
        Ink { text: qsTr("Pending mail · All accounts"); styleName: "heading" }
        Ink { text: qsTr("Simulation only. No email leaves this computer."); muted: true }
        RowLayout {
            visible: !!pending.draft
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                maximumLineCount: 3
                text: qsTr("%1 · To %2").arg(pending.draft?.account ?? "").arg(pending.draft?.address ?? "")
                    + (pending.draft?.envelope?.cc?.length ? qsTr(" · Cc %1").arg(pending.draft.envelope.cc.join(", ")) : "")
                    + (pending.draft?.attachment ? qsTr(" · %1 file(s)").arg(pending.draft.envelope?.files?.length ?? 1) : "")
            }
            Tool {
                objectName: "queueSimulation"
                primary: true
                enabled: !pending.operation && !!pending.draft
                text: qsTr("Queue simulation")
                onClicked: pending.request({queue: {target: pending.app.target(pending.draft),
                    revision: pending.draft.contentRevision, simulation: "accept"}})
            }
        }
        Divider {}
        ListView {
            id: list
            objectName: "pendingRows"
            Layout.fillWidth: true
            Layout.fillHeight: true
            model: pending.rows
            clip: true
            ScrollBar.vertical: ScrollBar {}
            delegate: RowLayout {
                id: line
                required property var modelData
                width: list.width
                height: 72
                spacing: 8
                ColumnLayout {
                    Layout.fillWidth: true
                    Ink { Layout.fillWidth: true; text: line.modelData.accountId + " · " + line.modelData.recipient }
                    Ink { Layout.fillWidth: true; text: pending.status(line.modelData); muted: true }
                }
                Tool {
                    objectName: "simulateNow"
                    text: qsTr("Send now")
                    visible: line.modelData.state === "queued"
                    enabled: !pending.operation
                    onClicked: pending.request({now: line.modelData.operation})
                }
                Tool {
                    objectName: "undoSimulation"
                    visible: ["queued", "held", "rejected"].includes(line.modelData.state)
                    enabled: !pending.operation
                    framed: true
                    text: line.modelData.state === "queued" ? qsTr("Undo") : qsTr("Cancel")
                    onClicked: pending.request({cancel: line.modelData.operation})
                }
                Tool {
                    visible: line.modelData.state === "uncertain"
                    enabled: !pending.operation
                    text: qsTr("Check again")
                    onClicked: pending.request({check: line.modelData.operation})
                }
            }
            Ink {
                anchors.centerIn: parent
                visible: !list.count
                muted: true
                text: pending.operation ? qsTr("Checking…") : qsTr("No pending mail")
            }
        }
        RowLayout {
            Ink { Layout.fillWidth: true; text: pending.message; wrapMode: Text.Wrap }
            Tool { id: done; text: qsTr("Done"); framed: true; onClicked: pending.close() }
        }
    }
}
