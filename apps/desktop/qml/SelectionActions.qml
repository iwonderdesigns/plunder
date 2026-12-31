import QtQuick
import QtQuick.Layouts
import "controls"

RowLayout {
    id: bar
    required property var selection
    property bool expanded: false
    readonly property bool markRead: selection.picked.some(m => m.unread)
    readonly property bool popupOpen: labels.visible
    spacing: expanded ? 8 : 4
    enabled: selection.available && selection.count > 0
    component BatchButton: Tool {
        iconOnly: !bar.expanded
        framed: bar.expanded
        glyphSize: bar.expanded ? 18 : 20
    }
    BatchButton {
        objectName: bar.expanded ? "summaryArchive" : "sampleArchive"
        primary: bar.expanded
        glyph: "archive"
        text: qsTr("Archive")
        enabled: bar.selection.picked.every(m => m.folder !== "archive" && m.folder !== "trash")
        onClicked: bar.selection.apply("archive")
    }
    BatchButton {
        visible: !bar.expanded
        glyph: "trash-2"
        text: qsTr("Move to trash")
        enabled: bar.selection.picked.every(m => m.folder !== "trash")
        onClicked: bar.selection.apply("trash")
    }
    BatchButton {
        objectName: bar.expanded ? "summaryRead" : "sampleRead"
        glyph: bar.markRead ? "mail-open" : "mail"
        text: bar.markRead ? qsTr("Mark read") : qsTr("Mark unread")
        onClicked: bar.selection.apply({unread: !bar.markRead})
    }
    BatchButton {
        opensMenu: true
        glyph: "tag"
        text: qsTr("Label")
        onClicked: labels.open()
        ActionMenu {
            id: labels
            Repeater {
                model: bar.selection.app.labels
                ActionItem {
                    required property var modelData
                    text: modelData.name
                    glyph: "tag"
                    glyphInk: theme.colors["hue-" + modelData.hue]
                    onTriggered: bar.selection.apply({label: modelData.name})
                }
            }
            ActionItem { text: qsTr("Remove label"); onTriggered: bar.selection.apply({label: ""}) }
        }
    }
    Item { visible: !bar.expanded; Layout.fillWidth: true }
}
