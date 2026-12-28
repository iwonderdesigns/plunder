import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: editor
    required property var app
    property bool saving: false
    property bool saveFailed: false
    property int draftId: 0
    // The saved draft as it was opened, and whether the service was lost since.
    property var saved: null
    property bool reconnected: false
    readonly property bool dirty: visible && original !== contents()
    // Close the window, too, once the changes are discarded.
    property bool leaving: false
    property string heading
    property string original
    width: Math.min(800, parent.width - 48)
    height: Math.min(640, parent.height - 48)
    padding: 1
    closePolicy: Popup.NoAutoClose
    component HeaderLine: RowLayout {
        id: line
        property string label
        Layout.fillWidth: true
        Layout.preferredHeight: 44
        Layout.leftMargin: 16
        Layout.rightMargin: 16
        spacing: 12
        Ink { Layout.preferredWidth: 56; muted: true; text: line.label }
    }
    function contents() {
        return JSON.stringify([identity.currentIndex, recipient.text, subject.text, body.text])
    }
    function cancel(leave = false) {
        leaving = leave
        if (dirty) confirmDiscard.open()
        else close()
    }
    // A restarted service forgets saved drafts and may give their IDs to others.
    function savedTarget(accountId) {
        // Changing From creates a separate draft in the destination account.
        if (!draftId || saved.accountId !== accountId) return null
        const draft = app.state.messages.find(m => m.accountId === accountId && m.id === draftId && m.folder === "drafts")
        if (!draft) return null
        const same = ["address", "subject", "account", "body"].every(key => draft[key] === saved[key])
        return reconnected && !same ? null : app.target(saved)
    }
    onClosed: confirmDiscard.close()
    // Edits a saved draft, replies to any other message, or starts empty.
    function edit(m, account) {
        draftId = m?.folder === "drafts" ? m.id : 0
        saved = m
        reconnected = false
        heading = draftId ? qsTr("Edit draft") : m ? qsTr("Reply") : qsTr("New message")
        identity.currentIndex = app.accounts.findIndex(item => m ? item.accountId === m.accountId : item.name === account)
        recipient.text = m?.address ?? ""
        subject.text = !m ? "" : draftId || /^re:/i.test(m.subject) ? m.subject : "Re: " + m.subject
        body.text = draftId ? m.body : ""
        saveFailed = false
        original = contents()
        open()
        if (m) body.forceActiveFocus()
        else recipient.forceActiveFocus()
    }
    function save() {
        if (app.disconnected) {
            app.reconnect()
            return
        }
        saveFailed = false
        const account = app.accounts[identity.currentIndex].accountId
        if (!saving && app.ready && app.sendCommand({action: "save", account, target: savedTarget(account),
            recipient: recipient.text, subject: subject.text, body: body.text})) {
            saving = true
        }
    }
    contentItem: ColumnLayout {
        enabled: !editor.saving
        spacing: 0
        Keys.onEscapePressed: editor.cancel()
        Shortcut { sequence: "Ctrl+S"; enabled: editor.visible && !confirmDiscard.visible; onActivated: editor.save() }
        Ink {
            Layout.preferredHeight: 55
            Layout.leftMargin: 16
            styleName: "heading"
            text: editor.heading
        }
        Divider {}
        HeaderLine {
            label: qsTr("From")
            Select {
                id: identity
                objectName: "draftAccount"
                model: editor.app.accounts
                textRole: "name"
                hue: editor.app.hueOf(currentText)
                Accessible.name: qsTr("From")
            }
            Item { Layout.fillWidth: true }
        }
        Divider {}
        HeaderLine {
            label: qsTr("To")
            Field { id: recipient; bare: true; Layout.fillWidth: true; Accessible.name: qsTr("To") }
        }
        Divider {}
        HeaderLine {
            label: qsTr("Subject")
            Field { id: subject; bare: true; Layout.fillWidth: true; Accessible.name: qsTr("Subject") }
        }
        Divider {}
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            TextArea {
                id: body
                objectName: "draftBody"
                padding: 16
                leftPadding: 16
                wrapMode: TextEdit.Wrap
                textFormat: TextEdit.PlainText
                placeholderText: qsTr("Write a message…")
                Accessible.name: qsTr("Message")
                font.pixelSize: theme.assets.type.reading.size
                color: theme.colors["text-primary"]
                placeholderTextColor: theme.colors["text-muted"]
                // Tab moves between controls, as everywhere else.
                KeyNavigation.priority: KeyNavigation.BeforeItem
                KeyNavigation.tab: cancelButton
                KeyNavigation.backtab: subject
            }
        }
        Divider {}
        RowLayout {
            Layout.margins: 12
            Layout.leftMargin: 16
            spacing: 8
            Ink {
                Layout.fillWidth: true
                styleName: "small"
                muted: true
                wrapMode: Text.Wrap
                text: editor.app.disconnected ? qsTr("Disconnected. Keep this draft open and reconnect.")
                    : editor.saveFailed ? qsTr("Couldn’t save. Your draft is still open.")
                    : editor.saving ? qsTr("Saving…") : qsTr("Drafts last until the service stops. No mail will be sent.")
            }
            Tool { id: cancelButton; framed: true; text: qsTr("Cancel"); onClicked: editor.cancel() }
            Tool {
                objectName: "saveDraft"
                primary: true
                text: editor.app.disconnected ? qsTr("Reconnect") : qsTr("Save draft")
                enabled: editor.app.ready || editor.app.disconnected
                onClicked: editor.save()
            }
        }
    }
    Sheet {
        id: confirmDiscard
        objectName: "confirmDiscard"
        onOpened: keep.forceActiveFocus()
        onClosed: editor.leaving = false
        contentItem: ColumnLayout {
            spacing: 16
            Ink { Layout.fillWidth: true; text: qsTr("Discard changes to this draft?"); styleName: "heading" }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 8
                Tool {
                    objectName: "discardDraft"
                    framed: true
                    ink: theme.colors["status-danger"]
                    text: qsTr("Discard changes")
                    onClicked: {
                        const leave = editor.leaving
                        editor.close()
                        if (leave) editor.app.close()
                    }
                }
                Tool { id: keep; primary: true; text: qsTr("Keep editing"); onClicked: confirmDiscard.close() }
            }
        }
    }
}
