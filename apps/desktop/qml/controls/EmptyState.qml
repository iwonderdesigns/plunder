import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: empty
    property string glyph: ""
    property string title: ""
    property string actionText: ""
    signal action()
    spacing: 8
    Glyph {
        visible: name.length > 0
        Layout.alignment: Qt.AlignHCenter
        name: empty.glyph
        size: 32
        ink: theme.colors["text-muted"]
    }
    Ink {
        Layout.fillWidth: true
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        styleName: "heading"
        text: empty.title
    }
    Tool {
        visible: text.length > 0
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 8
        framed: true
        text: empty.actionText
        onClicked: empty.action()
    }
}
