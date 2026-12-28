import QtQuick

// shadow-popover as stacked outlines. Shader effects are unavailable in Qt's
// software renderer, which some Linux machines and all offscreen captures use.
Item {
    id: shadow
    property real radius: theme.assets.sizes["radius-lg"]
    readonly property color tint: theme.colors["shadow-popover"]
    readonly property int steps: 12
    readonly property real reach: theme.assets.sizes["shadow-blur"] / 2
    anchors.fill: parent
    anchors.topMargin: theme.assets.sizes["shadow-y"]
    anchors.bottomMargin: -anchors.topMargin
    z: -1
    Repeater {
        model: shadow.steps
        Rectangle {
            required property int index
            readonly property real spread: shadow.reach * (index + 1) / shadow.steps
            anchors.fill: parent
            anchors.margins: -spread
            radius: shadow.radius + spread
            color: Qt.rgba(shadow.tint.r, shadow.tint.g, shadow.tint.b, shadow.tint.a / shadow.steps)
        }
    }
}
