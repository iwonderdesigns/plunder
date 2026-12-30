import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Switch {
    id: control
    Layout.preferredWidth: 380
    implicitHeight: 36
    padding: 0
    opacity: enabled ? 1 : 0.5
    contentItem: Item {}
    indicator: Rectangle {
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        width: 44
        height: 24
        radius: 12
        border.color: theme.colors[control.checked ? "accent-fill" : "control-border"]
        color: theme.colors[control.checked ? "accent-fill" : "surface-window"]
        Rectangle {
            x: control.checked !== control.mirrored ? 24 : 4
            y: 4
            width: 16; height: 16; radius: 8
            color: theme.colors[control.checked ? "accent-on-fill" : "control-border"]
        }
        Rectangle {
            visible: control.visualFocus
            anchors.fill: parent
            anchors.margins: -3
            radius: 15
            color: "transparent"
            border.width: 2
            border.color: theme.colors.focus
        }
    }
}
