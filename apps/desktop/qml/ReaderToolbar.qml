import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

RowLayout {
    id: bar
    required property var app
    required property var mail
    readonly property bool draft: mail.folder === "drafts"
    readonly property bool trash: mail.folder === "trash"
    readonly property bool restorable: mail.folder === "archive" || trash
    readonly property bool popupOpen: labels.visible || more.visible
    readonly property bool roomy: width >= 640
    spacing: 4
    component MailAction: Tool {
        iconOnly: true
        enabled: !!bar.mail.id
    }
    Tool {
        visible: bar.app.narrow
        iconOnly: true
        text: qsTr("Open sidebar")
        glyph: "menu"
        onClicked: bar.app.openDrawer()
    }
    Tool {
        visible: bar.app.narrow
        plain: true
        Layout.maximumWidth: 200
        Accessible.name: qsTr("Back to %1").arg(text)
        text: bar.app.viewTitle
        glyph: "chevron-left"
        glyphSize: 18
        hint: "Esc"
        showKeys: bar.roomy
        onClicked: bar.app.back()
    }
    MailAction {
        objectName: "archive"
        visible: !bar.draft
        text: bar.restorable ? (bar.mail.origin ?? "inbox") === "inbox" ? qsTr("Move to inbox") : qsTr("Restore") : qsTr("Archive")
        glyph: bar.restorable ? "inbox" : "archive"
        hint: "E"
        onClicked: bar.app.archive()
    }
    MailAction {
        visible: !bar.trash && !bar.draft
        text: qsTr("Move to trash")
        glyph: "trash-2"
        onClicked: bar.app.perform("trash")
    }
    MailAction {
        visible: !bar.draft
        text: bar.mail.unread ? qsTr("Mark read") : qsTr("Mark unread")
        glyph: bar.mail.unread ? "mail-open" : "mail"
        onClicked: bar.app.perform("read")
    }
    MailAction {
        objectName: "label"
        visible: !bar.draft
        text: qsTr("Label")
        glyph: "tag"
        opensMenu: true
        onClicked: labels.open()
        ActionMenu {
            id: labels
            Repeater {
                model: bar.app.labels
                ActionItem {
                    required property var modelData
                    text: modelData.name
                    glyph: "tag"
                    glyphInk: theme.colors["hue-" + modelData.hue]
                    chosen: bar.mail.label === modelData.name
                    onTriggered: bar.app.perform("label", {label: modelData.name})
                }
            }
            ActionItem {
                text: qsTr("Remove label")
                enabled: !!bar.mail.label
                onTriggered: bar.app.perform("label", {label: ""})
            }
        }
    }
    MailAction {
        text: bar.draft ? qsTr("Edit draft") : qsTr("Reply")
        glyph: bar.draft ? "square-pen" : "reply"
        hint: "Ctrl R"
        onClicked: bar.app.compose(true)
    }
    Tool {
        iconOnly: true
        text: qsTr("More")
        glyph: "ellipsis"
        onClicked: more.open()
        ActionMenu {
            id: more
            ActionItem { text: qsTr("New message"); glyph: "square-pen"; onTriggered: bar.app.compose(false) }
            ActionItem {
                text: qsTr("Undo last move")
                enabled: !!bar.app.state.undo
                onTriggered: bar.app.perform("undo")
            }
            MenuSeparator {
                padding: 8
                contentItem: Divider {}
            }
            ActionItem { text: qsTr("Keyboard shortcuts"); glyph: "keyboard"; onTriggered: bar.app.shortcuts() }
            ActionItem { text: qsTr("Preferences"); glyph: "settings"; onTriggered: bar.app.preferences() }
        }
    }
    Item { Layout.fillWidth: true }
    Tool {
        readonly property bool field: bar.width >= (bar.app.narrow ? 700 : 520)
        Layout.preferredWidth: field ? 240 : 36
        iconOnly: !field
        framed: field
        muted: field
        text: qsTr("Search")
        glyph: "search"
        glyphSize: field ? 18 : 20
        hint: "Ctrl K"
        onClicked: bar.app.openSearch()
    }
}
