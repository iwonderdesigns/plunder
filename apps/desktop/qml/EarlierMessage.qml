import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

// A collapsed earlier message. Activating it shows the full text.
ColumnLayout {
    id: earlier
    required property var message
    property bool expanded: false
    spacing: 0
    AbstractButton {
        id: summary
        Layout.fillWidth: true
        implicitHeight: 36
        horizontalPadding: 12
        focusPolicy: Qt.StrongFocus
        Accessible.name: [earlier.message?.sender, earlier.message?.time].join(", ")
        Accessible.description: earlier.expanded ? qsTr("Expanded") : qsTr("Collapsed")
        onClicked: earlier.expanded = !earlier.expanded
        background: Rectangle {
            radius: theme.assets.sizes["radius-md"]
            color: summary.hovered ? theme.colors["selection-quiet"] : "transparent"
            border.width: summary.visualFocus ? 2 : 0
            border.color: theme.colors.focus
        }
        contentItem: RowLayout {
            spacing: 12
            Glyph { name: earlier.expanded ? "chevron-down" : "chevron-right"; size: 18; ink: theme.colors["text-muted"] }
            Ink { text: earlier.message?.sender ?? ""; styleName: "ui-strong" }
            Ink { Layout.fillWidth: true; muted: true; text: earlier.expanded ? "" : earlier.message?.body ?? "" }
            Ink { text: earlier.message?.time ?? ""; styleName: "key"; font.weight: Font.Normal; muted: true }
        }
    }
    Ink {
        visible: earlier.expanded
        Layout.fillWidth: true
        Layout.maximumWidth: 640
        Layout.topMargin: 8
        Layout.bottomMargin: 16
        styleName: "reading"
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: earlier.message?.body ?? ""
    }
    Divider {}
}
