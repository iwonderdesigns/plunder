import QtQuick
import QtQuick.Layouts

Image {
    readonly property color surface: theme.colors["surface-sidebar"]
    // Follow the actual sidebar, including custom Omarchy palettes.
    readonly property bool dark: 0.2126 * surface.r + 0.7152 * surface.g + 0.0722 * surface.b < 0.5
    source: dark ? "qrc:/brand/ship-reverse.svg" : "qrc:/brand/ship.svg"
    Layout.preferredWidth: 20
    Layout.preferredHeight: 20
    sourceSize.width: Math.round(20 * Screen.devicePixelRatio)
    fillMode: Image.PreserveAspectFit
    Accessible.ignored: true
}
