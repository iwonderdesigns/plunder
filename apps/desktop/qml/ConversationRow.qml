import QtQuick
import QtQuick.Layouts
import "controls"

// All layouts share the unread gutter, account identity and trailing actions.
Rectangle {
    id: row
    required property var app
    property string layoutName: app.listLayout
    readonly property bool compact: layoutName === "Compact"
    readonly property bool dense: layoutName === "Dense"
    readonly property bool columns: layoutName === "Traditional"
    readonly property bool singleLine: dense || columns
    readonly property bool swap: layoutName === "Custom" && app.subjectFirst
    readonly property int lines: compact || singleLine || !message.preview ? 0 : app.previewLines
    readonly property string sender: message.sender || qsTr("No recipient")
    readonly property string subject: message.subject || qsTr("No subject")
    required property var message
    required property bool selected
    required property bool listFocused
    required property string accountHue
    property bool selecting: false
    signal activated(int modifiers)
    // Checkboxes need contrast, so multi-selection keeps the quiet fill and
    // shows the keyboard position as an outline, even on an unchecked row.
    readonly property bool strong: selected && listFocused && !selecting
    readonly property bool outlined: listFocused && (selected || selecting)
    readonly property color normal: theme.colors[strong ? "selection-on-strong" : "text-primary"]
    readonly property color quiet: strong ? normal : theme.colors["text-muted"]
    height: dense ? 32 : columns ? 40 : compact ? 56 : 60 + 18 * lines
    radius: theme.assets.sizes["radius-md"]
    color: strong ? theme.colors["selection-strong"] : selected ? theme.colors["selection-quiet"]
           : hover.hovered ? Qt.alpha(theme.colors["selection-quiet"], 0.5) : "transparent"
    border.width: outlined ? 2 : 0
    border.color: theme.colors[selecting ? "focus" : "selection-outline"]
    Accessible.role: Accessible.ListItem
    Accessible.name: [message.sender, message.subject, message.time,
                      message.unread ? qsTr("Unread") : "", message.starred ? qsTr("Starred") : "",
                      message.attachment ? qsTr("Attachment") : ""].filter(Boolean).join(", ")
    Accessible.selected: selected
    Accessible.onPressAction: row.activated(0)
    HoverHandler { id: hover }
    TapHandler { id: tap; onTapped: row.activated(tap.point.modifiers) }
    Rectangle {
        visible: row.selecting
        anchors.left: parent.left
        anchors.leftMargin: 3
        anchors.verticalCenter: parent.verticalCenter
        width: 18; height: 18; radius: theme.assets.sizes["radius-sm"]
        color: theme.colors[row.selected ? "accent-fill" : "surface-window"]
        border.width: 1.5
        border.color: theme.colors[row.selected ? "accent-fill" : "control-border"]
        Glyph { anchors.centerIn: parent; visible: row.selected; name: "check"; size: 14; ink: theme.colors["accent-on-fill"] }
    }
    Rectangle {
        visible: !row.selecting && !!row.message.unread
        anchors.left: parent.left
        anchors.leftMargin: 8
        y: row.singleLine ? (row.height - 8) / 2 : row.compact ? 14 : 16
        width: 8; height: 8; radius: 4
        color: row.strong ? row.normal : theme.colors["accent-text"]
    }
    Avatar {
        id: avatar
        visible: row.app.senderPhotos
        name: row.message.sender ?? ""
        anchors.left: parent.left
        anchors.leftMargin: 24
        y: row.singleLine ? 4 : 8
        width: row.singleLine ? row.height - 8 : 40
        height: width
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: 24 + (avatar.visible ? avatar.width + 8 : 0)
        anchors.rightMargin: 12
        anchors.topMargin: row.singleLine ? 0 : row.compact ? 8 : 10
        anchors.bottomMargin: anchors.topMargin
        spacing: 0
        RowLayout {
            spacing: 8
            Ink {
                Layout.fillWidth: !row.singleLine
                Layout.preferredWidth: row.singleLine ? Math.min(104, row.width * 0.19) : -1
                Layout.minimumWidth: 0
                text: row.swap ? row.subject : row.sender
                color: row.normal
                styleName: !row.swap && row.message.unread ? "ui-strong" : "ui"
            }
            Ink {
                visible: row.singleLine
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: row.subject
                color: row.dense ? row.quiet : row.normal
            }
            AccountMark {
                visible: row.singleLine
                Layout.fillWidth: false
                Layout.preferredWidth: Math.min(120, row.width * 0.17)
                name: row.message.account ?? ""
                hue: row.accountHue
                onStrong: row.strong
            }
            RowLayout {
                spacing: 8
                Layout.fillWidth: false
                Layout.preferredWidth: row.columns ? 100 : -1
                Item { visible: row.columns; Layout.fillWidth: true }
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
        }
        RowLayout {
            visible: !row.singleLine
            spacing: 8
            Ink {
                Layout.fillWidth: true
                styleName: row.swap && row.message.unread ? "ui-strong" : "ui"
                text: row.swap ? row.sender : row.subject
                color: row.normal
            }
            AccountMark {
                Layout.fillWidth: false
                Layout.maximumWidth: row.width * 0.4
                name: row.message.account ?? ""
                hue: row.accountHue
                onStrong: row.strong
            }
        }
        Ink {
            Layout.fillWidth: true
            visible: row.lines > 0
            Layout.preferredHeight: 18 * row.lines
            styleName: "small"
            text: (row.message.preview || "").replace(/\s+/g, " ")
            color: row.quiet
            wrapMode: Text.Wrap
            maximumLineCount: Math.max(1, row.lines)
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
