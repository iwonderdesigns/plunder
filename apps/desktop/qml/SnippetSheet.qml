import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    required property var account
    required property var service
    property bool saving: false
    property string owner: ""
    property string generation: ""
    readonly property var items: account?.snippets ?? []
    readonly property var selected: items[picker.currentIndex - 1]
    readonly property bool ready: !saving && !!service && !service.busy &&
        account?.account === owner && account?.generation === generation
    signal insertText(string text)
    signal notice(string message, bool failed)
    width: Math.min(540, parent.width - 32)
    function begin(selection) {
        if (!account) return
        owner = account.account
        generation = account.generation
        name.clear()
        source.text = selection
        picker.currentIndex = selection || !items.length ? 0 : 1
        if (selected) source.text = selected.body
        open()
    }
    function submit() {
        if (!ready) return
        saving = true
        service.manage(owner, {action: "snippet", generation,
            remove: !!selected, name: selected?.name ?? name.text, body: selected?.body ?? source.text})
    }
    onOpened: if (selected) picker.forceActiveFocus(Qt.TabFocusReason)
              else name.forceActiveFocus(Qt.TabFocusReason)
    onClosed: {
        source.clear()
        name.clear()
        feedback.reset()
    }
    Connections {
        target: sheet.service ?? null
        function onMailReady(action, account, arg, result, error) {
            if (!sheet.saving || action !== "manage" || arg !== "snippet" || account !== sheet.owner) return
            sheet.saving = false
            if (error) {
                feedback.post(qsTr("Couldn’t change snippets. Check the name and reopen the draft."), true)
                return
            }
            sheet.notice(sheet.selected ? qsTr("Snippet removed") : qsTr("Snippet saved"), false)
            sheet.close()
        }
    }
    contentItem: ColumnLayout {
        spacing: 10
        Ink { styleName: "heading"; Layout.fillWidth: true; text: qsTr("Snippets · %1").arg(sheet.owner) }
        Select {
            id: picker
            objectName: "snippetPicker"
            Layout.fillWidth: true
            Accessible.name: qsTr("Snippet")
            model: [qsTr("New snippet")].concat(sheet.items.map(s => "/" + s.name))
        }
        Field {
            id: name
            visible: !sheet.selected
            objectName: "snippetName"
            Layout.fillWidth: true
            maximumLength: 32
            placeholderText: qsTr("Name using lowercase letters, numbers or hyphens")
            Accessible.name: qsTr("Snippet name")
        }
        Ink {
            Layout.fillWidth: true
            muted: true
            wrapMode: Text.Wrap
            text: sheet.selected ? qsTr("Type /%1 in the message and press Ctrl+Space to expand.").arg(sheet.selected.name)
                : qsTr("Use {{recipient}}, {{subject}} or {{account}}. Saved only for this account.")
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(220, sheet.parent.height * 0.30)
            TextArea {
                id: source
                objectName: "snippetText"
                Accessible.name: qsTr("Snippet text")
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.Wrap
                padding: 10
                readOnly: !!sheet.selected || sheet.saving
                color: theme.colors["text-primary"]
                background: Rectangle {
                    color: "transparent"
                    border.color: theme.colors[source.activeFocus ? "focus" : "control-border"]
                    radius: theme.assets.sizes["radius-md"]
                }
            }
        }
        RowLayout {
            Tool {
                visible: !!sheet.selected
                enabled: sheet.ready
                text: qsTr("Remove")
                onClicked: sheet.submit()
            }
            Item { Layout.fillWidth: true }
            Tool { text: qsTr("Close"); enabled: !sheet.saving; onClicked: sheet.close() }
            Tool {
                objectName: "useSnippet"
                primary: true
                text: sheet.selected ? qsTr("Insert") : qsTr("Save snippet")
                enabled: sheet.ready && (!!sheet.selected || (sheet.items.length < 32 &&
                    /^[a-z0-9-]+$/.test(name.text) && !sheet.items.some(s => s.name === name.text) && !!source.text.trim()))
                onClicked: {
                    if (!sheet.selected) { sheet.submit(); return }
                    const value = sheet.selected.body
                    sheet.close()
                    sheet.insertText(value)
                }
            }
        }
    }
    onSelectedChanged: if (visible) source.text = selected?.body ?? ""
    FeedbackToast {
        id: feedback
        parent: sheet.contentItem.parent
        undoName: "dismissSnippetFeedback"
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 50
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(implicitWidth, parent.width - 16)
    }
}
