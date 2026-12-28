import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

RadioButton {
    id: choice
    required property var colors
    Layout.fillWidth: true
    implicitHeight: 120
    padding: 0
    opacity: enabled ? 1 : 0.55
    indicator: Item {}
    background: Rectangle {
        anchors.fill: parent
        anchors.margins: -4
        radius: 10
        color: "transparent"
        border.color: theme.colors.focus
        border.width: choice.visualFocus ? 2 : 0
    }
    contentItem: ColumnLayout {
        spacing: 8
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 92
            radius: 8
            color: choice.colors["surface-window"]
            border.color: choice.colors["control-border"]
            Rectangle {
                id: sidebar
                anchors.left: parent.left
                anchors.margins: 1
                y: 1
                height: parent.height - 2
                width: parent.width * 0.28
                topLeftRadius: choice.mirrored ? 0 : 7
                bottomLeftRadius: topLeftRadius
                topRightRadius: choice.mirrored ? 7 : 0
                bottomRightRadius: topRightRadius
                color: choice.colors["surface-sidebar"]
                Rectangle {
                    x: 6; y: 10
                    width: parent.width - 12; height: 8; radius: 3
                    color: choice.colors["selection-quiet"]
                }
            }
            Column {
                anchors.left: sidebar.right
                anchors.right: parent.right
                anchors.margins: 10
                y: 11
                Rectangle { width: parent.width; height: 14; radius: 3; color: choice.colors["selection-strong"] }
                Item { width: 1; height: 8 }
                Rectangle { width: parent.width * 0.7; height: 6; radius: 3; color: choice.colors["text-muted"] }
                Item { width: 1; height: 6 }
                Rectangle { width: parent.width * 0.5; height: 6; radius: 3; color: choice.colors.divider }
            }
        }
        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            spacing: 8
            Rectangle {
                implicitWidth: 18; implicitHeight: 18; radius: 9
                border.width: choice.checked ? 5 : 1
                border.color: theme.colors[choice.checked ? "accent-fill" : "control-border"]
                color: theme.colors["surface-window"]
            }
            Ink { text: choice.text }
        }
    }
}
