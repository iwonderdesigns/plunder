import QtQuick

Rectangle {
    property bool on: false
    radius: theme.assets.sizes["radius-md"]
    color: on ? theme.colors["selection-quiet"] : "transparent"
    border.width: on ? 2 : 0
    border.color: theme.colors.focus
}
