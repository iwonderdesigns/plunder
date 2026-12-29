import QtQuick
import QtQuick.Layouts
import "controls"

// Only the desktop adapter can issue a document URL.
ColumnLayout {
    id: pane
    required property var sheet
    required property int messageSize
    property bool plain: false
    property string documentUrl: ""
    property var service
    property bool failed: false
    readonly property bool showText: plain || failed
    function loadDocument() {
        failed = false
        browser.source = ""
        if (documentUrl && !plain)
            browser.setSource("qrc:/web/MailWebView.qml",
                {profile: service.htmlProfile(), documentUrl: documentUrl})
    }
    property bool initialized: false
    Component.onCompleted: {
        initialized = true
        loadDocument()
    }
    onPlainChanged: loadDocument()
    onDocumentUrlChanged: if (initialized) loadDocument()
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
                text: pane.failed ? qsTr("Showing plain text. HTML unavailable.") : pane.documentUrl || pane.sheet?.imagesBlocked ? qsTr("Remote images blocked") : qsTr("Local preview")
            }
            Tool {
                objectName: "togglePlain"
                visible: !pane.failed
                plain: true
                text: pane.plain ? (pane.documentUrl ? qsTr("Show HTML") : qsTr("Show newsletter")) : qsTr("Show plain text")
                onClicked: pane.plain = !pane.plain
            }
        }
    }
    Rectangle {
        objectName: "newsletterSheet"
        visible: !pane.showText
        Layout.fillWidth: true
        implicitHeight: (pane.documentUrl ? browser.height : article.implicitHeight) + 48
        radius: theme.assets.sizes["radius-md"]
        color: theme.assets.palettes.light["surface-window"]
        Loader {
            id: browser
            anchors.centerIn: parent
            width: Math.max(1, parent.width - 48)
            height: Math.min(10000, Math.max(80, Math.ceil(item?.contentsSize?.height ?? 0)))
            onStatusChanged: if (status === Loader.Error) pane.failed = true
            onLoaded: {
                item.failed.connect(() => pane.failed = true)
                item.zoomFactor = Qt.binding(() => pane.messageSize / 16)
            }
        }
        ColumnLayout {
            id: article
            visible: !pane.documentUrl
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
