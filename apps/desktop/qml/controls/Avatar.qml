import QtQuick

// Decorative: the name is always written beside it.
Rectangle {
    id: avatar
    required property string name
    property string iconSource: ""
    readonly property bool hasIcon: icon.status === Image.Ready
    readonly property string initials: {
        const parts = name.trim().split("<")
        const label = (parts[0].trim() || parts[1] || "").replace(/["<>]/g, "").split("@")[0]
        const words = label.split(/[\s._+-]+/).filter(Boolean)
        return words.slice(0, 2).map(word => Array.from(word)[0]).join("").toUpperCase()
    }
    implicitWidth: 40
    implicitHeight: 40
    radius: width / 2
    color: theme.colors["chip-teal"]
    Accessible.ignored: true
    Image {
        id: icon
        anchors.centerIn: parent
        // Inscribe the square so its corners stay inside the circle even
        // with the software renderer.
        width: Math.floor(avatar.width / Math.SQRT2)
        height: width
        source: avatar.iconSource
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        cache: false
        Accessible.ignored: true
    }
    Ink {
        visible: !avatar.hasIcon
        anchors.centerIn: parent
        styleName: "ui-strong"
        color: theme.colors["chip-ink"]
        text: avatar.initials
        Accessible.ignored: true
    }
    Glyph {
        anchors.centerIn: parent
        visible: !avatar.hasIcon && !avatar.initials
        name: "user"
        ink: theme.colors["chip-ink"]
    }
}
