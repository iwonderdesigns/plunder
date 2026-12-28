import QtQuick
import QtQuick.Layouts
import "controls"

// All content is inert text. No sender markup, URL, CSS or image binding.
ColumnLayout {
    id: pane
    required property var sheet
    required property int messageSize
    property bool plain: false
    spacing: 16
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: Math.max(48, notice.implicitHeight + 12)
        radius: theme.assets.sizes["radius-md"]
        color: theme.colors["surface-raised"]
        border.color: theme.colors.divider
        RowLayout {
            id: notice
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 8
            spacing: 10
            Glyph { name: "image"; size: 16; ink: theme.colors["text-muted"] }
            Ink {
                objectName: "imageNotice"
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: pane.sheet?.imagesBlocked ? qsTr("Remote images blocked") : qsTr("Local preview")
            }
            Tool {
                objectName: "togglePlain"
                plain: true
                text: pane.plain ? qsTr("Show newsletter") : qsTr("Show plain text")
                onClicked: pane.plain = !pane.plain
            }
        }
    }
    Rectangle {
        objectName: "newsletterSheet"
        visible: !pane.plain
        Layout.fillWidth: true
        implicitHeight: article.implicitHeight + 48
        radius: theme.assets.sizes["radius-md"]
        color: theme.assets.palettes.light["surface-window"]
        ColumnLayout {
            id: article
            width: parent.width - 48
            anchors.centerIn: parent
            spacing: 12
            Ink {
                objectName: "newsletterTitle"
                Layout.fillWidth: true
                color: theme.assets.palettes.light["text-primary"]
                text: pane.sheet?.heading ?? ""
                font.family: "Georgia"
                font.weight: Font.Bold
                font.pixelSize: 28
                lineHeight: 36
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
            }
            Repeater {
                model: pane.sheet?.paragraphs ?? []
                Ink {
                    required property string modelData
                    Layout.fillWidth: true
                    Layout.maximumWidth: 480
                    Layout.alignment: Qt.AlignHCenter
                    styleName: "reading"
                    font.pixelSize: pane.messageSize
                    lineHeight: Math.round(spec.height * font.pixelSize / spec.size)
                    color: theme.assets.palettes.light["text-primary"]
                    text: modelData
                    wrapMode: Text.Wrap
                    horizontalAlignment: Text.AlignHCenter
                }
            }
        }
    }
}
