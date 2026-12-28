import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: editor
    required property var app
    readonly property bool canSave: visible && !saving && !confirmDiscard.visible && (app.ready || app.disconnected)
    property bool saving: false
    property bool saveFailed: false
    property string fromId: ""
    property int draftId: 0
    // Keep the original for atomic comparison by the service, even after reconnect.
    property var saved: null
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
        return JSON.stringify([fromId, recipient.text, subject.text, body.text])
    }
    function cancel(leave = false) {
        leaving = leave
        if (dirty) confirmDiscard.open()
        else close()
    }
    onClosed: confirmDiscard.close()
    // Edits a saved draft, replies to any other message, or starts empty.
    function edit(m, account) {
        draftId = m?.folder === "drafts" ? m.id : 0
        saved = m
        heading = draftId ? qsTr("Edit draft") : m ? qsTr("Reply") : qsTr("New message")
        fromId = m?.accountId ?? account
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
        const account = fromId
        // A different From account always gets a new draft.
        const editExisting = draftId && saved.accountId === account
        if (!saving && app.ready && app.sendCommand({action: "save", account,
            target: editExisting ? app.target(saved) : null,
            original: editExisting ? {address: saved.address, subject: saved.subject, body: saved.body} : null,
            recipient: recipient.text, subject: subject.text, body: body.text})) {
            saving = true
        }
    }
    contentItem: ColumnLayout {
        enabled: !editor.saving
        spacing: 0
        Keys.onEscapePressed: editor.cancel()
        Shortcut {
            sequence: editor.app.commands.save.sequence
            enabled: editor.app.commands.save.enabled
            autoRepeat: false
            onActivated: editor.app.commands.save.trigger()
        }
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
                currentIndex: editor.app.accounts.findIndex(a => a.accountId === editor.fromId)
                onActivated: index => editor.fromId = editor.app.accounts[index].accountId
                hue: editor.app.accounts[currentIndex]?.hue ?? ""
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
                action: editor.app.commands.save
                showKeys: false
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
