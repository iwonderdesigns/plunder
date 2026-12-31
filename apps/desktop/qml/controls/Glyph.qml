import QtQuick
import QtQuick.Layouts

Image {
    required property string name
    property color ink: theme.colors["text-primary"]
    property bool filled: false
    property int size: 20
    readonly property bool directional: name === "sidebar" || name.startsWith("chevron-") || name.startsWith("reply")
    width: size
    height: size
    sourceSize: Qt.size(size * Screen.devicePixelRatio, size * Screen.devicePixelRatio)
    Layout.preferredWidth: size
    Layout.preferredHeight: size
    mirror: directional && name !== "chevron-down" && Qt.locale().textDirection === Qt.RightToLeft
    source: name && theme.assets.icons[name] ? "data:image/svg+xml," + encodeURIComponent(
        theme.assets.icons[name].replace(/currentColor/g, ink.toString())
              .replace('fill="none"', filled ? 'fill="' + ink + '"' : 'fill="none"')) : ""
    Accessible.ignored: true
}
