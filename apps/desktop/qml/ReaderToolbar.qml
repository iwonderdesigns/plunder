import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

RowLayout {
    id: bar
    required property var app
    required property var mail
    readonly property var commands: app.commands
    readonly property bool draft: commands.draft
    readonly property bool trash: mail.folder === "trash"
    readonly property bool popupOpen: labels.visible || more.visible
    readonly property bool roomy: width >= 640
    readonly property bool compact: app.unified && app.narrow && width < 600
    spacing: 4
    component MailAction: Tool {
        iconOnly: true
    }
    SidebarToggle {
        objectName: "readerToggle"
        app: bar.app
        visible: bar.app.narrow && !bar.app.wide
    }
    Tool {
        visible: bar.app.narrow
        plain: true
        Layout.minimumWidth: bar.app.unified ? 64 : -1
        Layout.maximumWidth: bar.compact ? 128 : 200
        horizontalPadding: bar.compact ? 6 : 12
        Accessible.name: qsTr("Back to %1").arg(text)
        text: bar.app.viewTitle
        glyph: "chevron-left"
        glyphSize: 18
        action: bar.commands.back
        showKeys: bar.roomy
    }
    MailAction {
        objectName: "archive"
        visible: !bar.draft
        action: bar.commands.archive
        glyph: bar.commands.restorable ? "inbox" : "archive"
    }
    MailAction {
        visible: !bar.trash && !bar.draft
        action: bar.commands.trash
        glyph: "trash-2"
    }
    MailAction {
        visible: !bar.draft && !bar.compact
        action: bar.commands.read
        glyph: bar.mail.unread ? "mail-open" : "mail"
    }
    MailAction {
        objectName: "label"
        visible: !bar.draft
        enabled: bar.commands.label.enabled
        text: bar.commands.label.text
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
                    action: bar.commands.label
                }
            }
            ActionItem { action: bar.commands.removeLabel }
        }
    }
    MailAction {
        objectName: "reply"
        action: bar.commands.reply
        glyph: bar.draft ? "square-pen" : "reply"
    }
    Tool {
        objectName: "draftSimulate"
        visible: bar.draft
        enabled: bar.app.loaded
        text: qsTr("Simulate send…")
        onClicked: bar.app.pendingMail(bar.mail)
    }
    Tool {
        iconOnly: true
        objectName: "more"
        text: qsTr("More")
        glyph: "ellipsis"
        onClicked: more.open()
        ActionMenu {
            id: more
            objectName: "moreMenu"
            width: 304
            ActionItem {
                visible: bar.compact && !bar.draft
                height: visible ? implicitHeight : 0
                action: bar.commands.read
                glyph: bar.mail.unread ? "mail-open" : "mail"
            }
            ActionItem { objectName: "menuCompose"; action: bar.commands.compose; glyph: "square-pen" }
            ActionItem { objectName: "menuUndo"; action: bar.commands.undo }
            ActionItem { text: qsTr("Pending mail…"); onTriggered: bar.app.pendingMail() }
            MenuSeparator {
                padding: 8
                contentItem: Divider {}
            }
            ActionItem { objectName: "menuHelp"; action: bar.commands.help; glyph: "keyboard" }
            ActionItem { action: bar.commands.preferences; glyph: "settings" }
            ActionItem {
                objectName: "moreApplicationMenu"
                visible: !bar.app.nativeMenus
                action: bar.commands.menu
                glyph: "menu"
            }
        }
    }
    MailAction {
        visible: bar.app.unified && bar.app.narrow
        action: bar.commands.compose
        glyph: "square-pen"
    }
    Item { Layout.fillWidth: true }
    Ink {
        visible: bar.app.unified && !bar.app.sidebarShown
        text: qsTr("Sample")
        styleName: "small"
        muted: true
    }
    Tool {
        objectName: "readerSearch"
        readonly property bool field: bar.width >= (bar.app.narrow ? (bar.app.unified ? 800 : 700)
            : bar.app.unified && !bar.app.wide ? 568 : 520)
        Layout.preferredWidth: field ? 240 : 36
        iconOnly: !field
        framed: field
        muted: field
        action: bar.commands.search
        glyph: "search"
        glyphSize: field ? 18 : 20
    }
}
