import QtQuick

Rectangle {
    id: group
    required property var options
    required property int currentIndex
    property var names: []
    signal activated(int index)
    implicitHeight: 36
    implicitWidth: segments.implicitWidth + 2
    radius: theme.assets.sizes["radius-md"]
    color: theme.colors["surface-window"]
    border.color: theme.colors["control-border"]

    Row {
        id: segments
        anchors.centerIn: parent
        Repeater {
            model: group.options
            Tool {
                id: segment
                required property int index
                required property string modelData
                objectName: group.names[index] ?? ""
                text: modelData
                height: group.height - 2
                primary: index === group.currentIndex
                horizontalPadding: 14
                Accessible.selected: primary
                onClicked: group.activated(index)
                background: Rectangle {
                    readonly property bool first: segment.index === 0
                    readonly property bool last: segment.index === group.options.length - 1
                    topLeftRadius: (segment.mirrored ? last : first) ? group.radius - 1 : 0
                    bottomLeftRadius: topLeftRadius
                    topRightRadius: (segment.mirrored ? first : last) ? group.radius - 1 : 0
                    bottomRightRadius: topRightRadius
                    color: segment.primary ? theme.colors["accent-fill"]
                        : segment.hovered || segment.down ? theme.colors["selection-quiet"] : "transparent"
                    border.width: segment.visualFocus ? 2 : 0
                    border.color: segment.primary ? theme.colors["accent-on-fill"] : theme.colors.focus
                    Rectangle {
                        visible: !parent.first && !segment.visualFocus
                        width: 1
                        height: parent.height
                        color: group.border.color
                    }
                }
            }
        }
    }
}
