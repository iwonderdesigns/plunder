import QtQuick
import QtQuick.Layouts

// Whether an account is up to date. The icon always comes with its word.
RowLayout {
    id: mark
    required property string status
    property string detail: ""
    readonly property var look: {
        switch (status) {
        case "connected": return {icon: "circle-check", word: qsTr("Connected"), color: "status-success"}
        case "offline": return {icon: "cloud-off", word: qsTr("Offline"), color: "text-muted"}
        case "revoked":
        case "disconnected": return {icon: "key-round", word: qsTr("Sign in needed"), color: "status-warning"}
        default: return {icon: "triangle-alert", word: qsTr("Blocked"), color: "status-warning"}
        }
    }
    readonly property string text: [look.word, detail].filter(Boolean).join(" · ")
    spacing: 6
    Glyph { name: mark.look.icon; size: 16; ink: theme.colors[mark.look.color] }
    Ink { styleName: "small"; color: theme.colors[mark.look.color]; text: mark.look.word }
    Ink { visible: !!mark.detail; styleName: "small"; muted: true; Layout.leftMargin: -2; text: "· " + mark.detail }
}
