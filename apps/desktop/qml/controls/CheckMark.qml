import QtQuick

// The box shown on rows and in the header while selecting several messages.
Rectangle {
    id: mark
    property bool on: false
    implicitWidth: 18
    implicitHeight: 18
    radius: theme.assets.sizes["radius-sm"]
    color: theme.colors[on ? "accent-fill" : "surface-window"]
    border.width: 1.5
    border.color: theme.colors[on ? "accent-fill" : "control-border"]
    Glyph { anchors.centerIn: parent; visible: mark.on; name: "check"; size: 14; ink: theme.colors["accent-on-fill"] }
}
