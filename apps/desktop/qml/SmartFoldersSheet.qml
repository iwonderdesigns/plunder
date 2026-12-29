import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import "controls"

Sheet {
    id: sheet
    required property var mailbox
    signal applyFilter(string query, bool unread)
    property string owner: ""
    property string version: ""
    property string problem: ""
    property bool writing: false
    property var removing: null
    readonly property var folders: mailbox.service?.accounts.find(a => a.account === owner)?.smartFolders ?? []
    readonly property bool ready: !writing && !mailbox.busy && !mailbox.service?.busy
        && owner === mailbox.account && version === mailbox.generation
    function begin(text, unread) {
        owner = mailbox.account
        version = mailbox.generation
        name.clear()
        search.text = text
        onlyUnread.checked = unread
        problem = ""
        removing = null
        open()
    }
    function submit(entry, remove) {
        if (!ready) return
        problem = ""
        writing = true
        mailbox.service.manage(owner, {action: "smart-folder", generation: version, remove,
            name: entry.name.trim(), query: entry.query.trim(), unread: entry.unread})
    }
    onOpened: name.forceActiveFocus(Qt.TabFocusReason)
    onClosed: {
        name.clear()
        search.clear()
        removing = null
        owner = ""
    }
    Connections {
        target: sheet.mailbox.service
        function onMailReady(operation, account, action, result, error) {
            if (!sheet.writing || operation !== "manage" || action !== "smart-folder") return
            sheet.writing = false
            if (account !== sheet.owner) return
            if (error) sheet.problem = qsTr("Couldn’t update folders. Check the name and reopen the mailbox.")
            else sheet.close()
        }
    }
    Connections {
        target: sheet.mailbox.app
        function onLockedChanged() { if (sheet.mailbox.app.locked) sheet.close() }
    }
    width: Math.min(640, parent.width - 32)
    contentItem: ColumnLayout {
        spacing: 12
        Ink { styleName: "heading"; text: qsTr("Smart folders") }
        Ink { Layout.fillWidth: true; muted: true; text: qsTr("Downloaded mail in %1").arg(sheet.owner) }
        ScrollView {
            visible: sheet.folders.length > 0
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(144, saved.height)
            clip: true
            contentWidth: availableWidth
            Column {
                id: saved
                width: parent.width
                Repeater {
                    model: sheet.folders
                    RowLayout {
                        id: row
                        required property var modelData
                        required property int index
                        width: parent.width
                        Tool {
                            Layout.fillWidth: true
                            objectName: "openSmart-" + row.index
                            text: row.modelData.name
                            glyph: "folder"
                            enabled: sheet.ready
                            onClicked: {
                                const entry = row.modelData
                                sheet.applyFilter(entry.query, entry.unread)
                                sheet.close()
                            }
                        }
                        Tool {
                            text: sheet.removing === row.modelData.name ? qsTr("Confirm removal") : qsTr("Remove")
                            Accessible.name: text + " " + row.modelData.name
                            glyph: "trash"
                            enabled: sheet.ready
                            onClicked: {
                                if (sheet.removing === row.modelData.name) sheet.submit(row.modelData, true)
                                else sheet.removing = row.modelData.name
                            }
                        }
                    }
                }
            }
        }
        Divider {}
        Ink { styleName: "ui-strong"; text: qsTr("New smart folder") }
        RowLayout {
            Ink { text: qsTr("Name"); Layout.preferredWidth: 116 }
            Field {
                id: name
                objectName: "smartName"
                Accessible.name: qsTr("Folder name")
                Layout.fillWidth: true
                maximumLength: 48
                onAccepted: if (create.enabled) create.clicked()
            }
        }
        RowLayout {
            Ink { text: qsTr("Contains"); Layout.preferredWidth: 116 }
            Field {
                id: search
                objectName: "smartSearch"
                Layout.fillWidth: true
                placeholderText: qsTr("Sender, subject or body")
                Accessible.name: placeholderText
            }
        }
        RowLayout {
            Ink { text: qsTr("Unread only"); Layout.preferredWidth: 116 }
            SettingSwitch {
                id: onlyUnread
                Accessible.name: qsTr("Unread only")
                Layout.preferredWidth: 48
            }
        }
        Ink {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            muted: true
            text: sheet.problem || (sheet.folders.length >= 32 ? qsTr("Remove a folder to add another.") :
                sheet.mailbox.query === search.text.trim() && onlyUnread.checked === sheet.mailbox.onlyUnread
                ? (sheet.mailbox.total === 1 ? qsTr("Matches 1 message now") : qsTr("Matches %1 messages now").arg(sheet.mailbox.total))
                : qsTr("Match all conditions"))
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            Tool { text: qsTr("Cancel"); framed: true; onClicked: sheet.close() }
            Tool {
                id: create
                text: qsTr("Create folder")
                primary: true
                enabled: sheet.ready && sheet.folders.length < 32 && !!name.text.trim()
                    && (!!search.text.trim() || onlyUnread.checked)
                    && !sheet.folders.some(f => f.name.toLowerCase() === name.text.trim().toLowerCase())
                onClicked: sheet.submit({name: name.text, query: search.text, unread: onlyUnread.checked}, false)
            }
        }
    }
}
