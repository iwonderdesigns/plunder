import QtQuick

// One bordered cap for each space-separated key in `keys`.
Row {
    id: caps
    property string keys: ""
    property color ink: theme.colors["text-muted"]
    spacing: 4
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    Accessible.ignored: true
    Repeater {
        model: caps.keys ? caps.keys.split(" ") : []
        Rectangle {
            required property string modelData
            implicitWidth: label.implicitWidth + 14
            implicitHeight: 20
            radius: theme.assets.sizes["radius-sm"]
            color: "transparent"
            border.color: theme.colors["control-border"]
            Ink {
                id: label
                anchors.centerIn: parent
                styleName: "key"
                color: caps.ink
                text: parent.modelData
            }
        }
    }
}
