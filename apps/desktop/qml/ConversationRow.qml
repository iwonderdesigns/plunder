import QtQuick
import QtQuick.Layouts
import "controls"

// The default SingleStream row, 96 high.
Rectangle {
    id: row
    required property var message
    required property bool selected
    required property bool listFocused
    required property string accountHue
    signal activated()
    readonly property bool strong: selected && listFocused
    readonly property color normal: theme.colors[strong ? "selection-on-strong" : "text-primary"]
    readonly property color quiet: strong ? normal : theme.colors["text-muted"]
    height: 96
    radius: theme.assets.sizes["radius-md"]
    color: strong ? theme.colors["selection-strong"] : selected ? theme.colors["selection-quiet"]
           : hover.hovered ? theme.colors.divider : "transparent"
    border.width: strong ? 2 : 0
    border.color: theme.colors["selection-outline"]
    Accessible.role: Accessible.ListItem
    Accessible.name: [message.sender, message.subject, message.time,
                      message.unread ? qsTr("Unread") : "", message.starred ? qsTr("Starred") : "",
                      message.attachment ? qsTr("Attachment") : ""].filter(Boolean).join(", ")
    Accessible.selected: selected
    Accessible.onPressAction: row.activated()
    HoverHandler { id: hover }
    TapHandler { onTapped: row.activated() }
    Rectangle {
        visible: !!row.message.unread
        anchors.left: parent.left
        anchors.leftMargin: 8
        y: 16
        width: 8; height: 8; radius: 4
        color: row.strong ? row.normal : theme.colors["accent-text"]
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: 24
        anchors.rightMargin: 12
        anchors.topMargin: 10
        anchors.bottomMargin: 10
        spacing: 0
        RowLayout {
            spacing: 8
            Ink {
                Layout.fillWidth: true
                text: row.message.sender || qsTr("No recipient")
                color: row.normal
                styleName: row.message.unread ? "ui-strong" : "ui"
            }
            Glyph { name: "paperclip"; visible: !!row.message.attachment; size: 14; ink: row.quiet }
            Glyph {
                name: "star"
                visible: !!row.message.starred
                size: 14
                filled: true
                ink: row.strong ? row.normal : theme.colors["status-warning"]
            }
            Ink { text: row.message.time ?? ""; styleName: "key"; font.weight: Font.Normal; color: row.quiet }
        }
        RowLayout {
            spacing: 8
            Ink {
                Layout.fillWidth: true
                text: row.message.subject || qsTr("No subject")
                color: row.normal
            }
            AccountMark { name: row.message.account ?? ""; hue: row.accountHue; onStrong: row.strong }
        }
        Ink {
            Layout.fillWidth: true
            Layout.preferredHeight: 36
            styleName: "small"
            text: (row.message.preview || row.message.body || "").replace(/\s+/g, " ")
            color: row.quiet
            wrapMode: Text.Wrap
            maximumLineCount: 2
            verticalAlignment: Text.AlignTop
        }
    }
    Divider {
        visible: !row.selected
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: 24
        anchors.rightMargin: 12
    }
}
