import QtQuick

// Decorative: the name is always written beside it.
Rectangle {
    id: avatar
    required property string name
    readonly property string initials: name.split(" ").slice(0, 2).map(s => s.charAt(0)).join("").toUpperCase()
    implicitWidth: 40
    implicitHeight: 40
    radius: 20
    color: theme.colors["chip-teal"]
    Accessible.ignored: true
    Ink {
        anchors.centerIn: parent
        styleName: "ui-strong"
        color: theme.colors["chip-ink"]
        text: avatar.initials
        Accessible.ignored: true
    }
    Glyph {
        anchors.centerIn: parent
        visible: !avatar.initials
        name: "user"
        ink: theme.colors["chip-ink"]
    }
}
