import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import "controls"

Sheet {
    id: sheet
    required property var mailbox
    signal finished(string message, bool failed)
    property var row: null
    property string revision: ""
    property string operation: ""
    property string original: ""
    property string originalTask: ""
    readonly property var states: ["", "open", "done"]
    readonly property bool dirty: note.text !== original || states[task.currentIndex] !== originalTask
    width: Math.min(560, parent.width - 32)
    closePolicy: dirty || operation ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside

    function begin() {
        if (!mailbox.canLabel || mailbox.service.busy || mailbox.app.locked) return
        row = mailbox.current
        open()
        request("open-note")
    }
    function request(action) {
        operation = action
        const args = {action, generation: row.generation, id: row.id}
        if (action === "save-note") {
            args.note = note.text
            args.task = states[task.currentIndex]
            args.revision = revision
        }
        mailbox.service.manage(row.account, args)
    }
    onClosed: {
        feedback.reset()
        row = null
        revision = operation = original = ""
        originalTask = ""
        task.currentIndex = 0
        note.clear()
    }
    Connections {
        target: sheet.mailbox.app
        function onLockedChanged() { if (sheet.mailbox.app.locked && !sheet.dirty) sheet.close() }
    }
    Connections {
        target: sheet.mailbox.service
        function onMailReady(action, name, arg, result, error) {
            if (!sheet.visible || !sheet.operation || action !== "manage" ||
                arg !== sheet.operation || name !== sheet.row?.account) return
            sheet.operation = ""
            if (error || result.id !== sheet.row.id) {
                if (arg === "save-note") {
                    feedback.post(qsTr("Couldn’t save. Copy your changes before reopening this note."), true)
                } else {
                    sheet.close()
                    sheet.finished(qsTr("Couldn’t open the private note."), true)
                }
            } else if (arg === "open-note") {
                sheet.revision = result.revision
                sheet.originalTask = result.task ?? ""
                task.currentIndex = sheet.states.indexOf(sheet.originalTask)
                sheet.original = note.text = result.note
                note.forceActiveFocus(Qt.TabFocusReason)
            } else {
                const removed = !note.text.trim()
                sheet.close()
                sheet.finished(removed ? qsTr("Private note removed") : qsTr("Private note saved"), false)
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: 12
        Ink { styleName: "heading"; text: qsTr("Private note") }
        Ink { Layout.fillWidth: true; text: sheet.row?.subject || qsTr("No subject") }
        Ink {
            Layout.fillWidth: true
            muted: true
            wrapMode: Text.Wrap
            text: qsTr("Saved locally with this message. Excluded from replies and forwards. Clear and save to remove.")
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(60, Math.min(280, sheet.parent.height - 330))
            TextArea {
                id: note
                objectName: "privateNoteText"
                Accessible.name: qsTr("Private note")
                placeholderText: qsTr("Write a note in Markdown…")
                readOnly: !!sheet.operation
                wrapMode: TextEdit.Wrap
                textFormat: TextEdit.PlainText
                padding: 12
                color: theme.colors["text-primary"]
                placeholderTextColor: theme.colors["text-muted"]
                background: Rectangle {
                    color: "transparent"
                    border.color: theme.colors[note.activeFocus ? "focus" : "control-border"]
                    radius: theme.assets.sizes["radius-md"]
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Ink { text: qsTr("Task"); Layout.fillWidth: true }
            Select {
                id: task
                objectName: "privateNoteTask"
                Accessible.name: qsTr("Linked task")
                model: [qsTr("No task"), qsTr("Open task"), qsTr("Completed task")]
                currentIndex: 0
                enabled: !sheet.operation && !!note.text.trim()
            }
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            Tool {
                text: sheet.dirty ? qsTr("Discard changes") : qsTr("Close")
                enabled: !sheet.operation
                onClicked: sheet.close()
            }
            Tool {
                objectName: "savePrivateNote"
                text: note.text.trim() ? qsTr("Save note") : qsTr("Remove note")
                enabled: sheet.dirty && !sheet.operation && !sheet.mailbox.service.busy && !sheet.mailbox.app.locked
                primary: true
                onClicked: sheet.request("save-note")
            }
        }
    }
    FeedbackToast {
        id: feedback
        parent: sheet.contentItem.parent
        undoName: "dismissPrivateNoteFeedback"
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: 52
        width: Math.min(implicitWidth, parent.width - 16)
    }
}
