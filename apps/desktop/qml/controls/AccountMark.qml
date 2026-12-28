import QtQuick
import QtQuick.Layouts

// An account is always a dot with its name, never a chip.
RowLayout {
    id: mark
    required property string name
    required property string hue
    property bool onStrong: false
    spacing: 6
    Rectangle {
        implicitWidth: mark.onStrong ? 11 : 8
        implicitHeight: implicitWidth
        radius: implicitWidth / 2
        color: theme.colors["hue-" + mark.hue]
        border.width: mark.onStrong ? 1.5 : 0
        border.color: theme.colors["selection-on-strong"]
    }
    Ink {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        text: mark.name
        styleName: "small"
        color: theme.colors[mark.onStrong ? "selection-on-strong" : "text-muted"]
    }
}
