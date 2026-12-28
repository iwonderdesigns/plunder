import QtQuick

// Text in one of the named type styles from design/tokens.json.
Text {
    property string styleName: "ui"
    property bool muted: false
    readonly property var spec: theme.assets.type[styleName]
    color: theme.colors[muted ? "text-muted" : "text-primary"]
    font.family: spec.mono ? theme.assets.mono : Qt.application.font.family
    font.pixelSize: spec.size
    font.weight: spec.weight
    lineHeight: spec.height
    lineHeightMode: Text.FixedHeight
    verticalAlignment: Text.AlignVCenter
    textFormat: Text.PlainText
    elide: Text.ElideRight
}
