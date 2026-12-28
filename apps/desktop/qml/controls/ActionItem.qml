import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

MenuItem {
    id: item
    property string glyph: ""
    property color glyphInk: theme.colors["text-muted"]
    property bool chosen: false
    implicitHeight: 36
    verticalPadding: 0
    horizontalPadding: 12
    opacity: enabled ? 1 : 0.5
    contentItem: RowLayout {
        spacing: 12
        Glyph { visible: name.length > 0; name: item.glyph; ink: item.glyphInk }
        Ink { Layout.fillWidth: true; text: item.text }
        Keycaps {
            visible: keys.length > 0
            keys: Qt.platform.os === "osx" ? (item.action?.keys ?? "").replace(/Ctrl/g, "Command")
                                         : item.action?.keys ?? ""
        }
        Glyph { visible: item.chosen; name: "check"; size: 16 }
    }
    background: MenuHighlight { on: item.highlighted }
}
