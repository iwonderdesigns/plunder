import QtQuick

Rectangle {
    id: chip
    required property string name
    required property string hue
    implicitWidth: text.implicitWidth + 16
    implicitHeight: 22
    radius: theme.assets.sizes["radius-sm"]
    color: theme.colors["chip-" + hue]
    Ink {
        id: text
        anchors.centerIn: parent
        styleName: "small"
        font.weight: Font.Medium
        color: theme.colors["chip-ink"]
        text: chip.name
    }
}
