import QtQuick
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    required property var app
    readonly property string text: input.text
    readonly property int found: visible ? (app.windowed ? app.state.found ?? 0 : app.search(input.text).length) : 0
    onVisibleChanged: if (visible && app.windowed) app.requestWindow()
    function begin() {
        input.text = app.query
        open()
    }
    y: Math.min(140, Math.round((parent.height - height) / 3))
    width: Math.min(680, parent.width - 64)
    padding: 8
    onOpened: { input.forceActiveFocus(); input.selectAll() }
    contentItem: ColumnLayout {
        spacing: 8
        Field {
            id: input
            objectName: "searchText"
            Layout.fillWidth: true
            glyph: "search"
            Accessible.name: qsTr("Search mail")
            placeholderText: qsTr("Sender, subject or message text")
            onAccepted: { sheet.close(); sheet.app.setQuery(text) }
        }
        RowLayout {
            Layout.leftMargin: 12
            Ink {
                Layout.fillWidth: true
                styleName: "small"
                muted: true
                text: input.text.trim()
                    ? (sheet.app.windowed ? sheet.app.pendingWindow : !sheet.app.results[input.text.trim()]) ? qsTr("Searching…")
                    : qsTr("%1 in this sample: %2 found").arg(sheet.app.viewTitle).arg(sheet.found)
                    : qsTr("Searches %1 in this sample").arg(sheet.app.viewTitle)
            }
            Tool { plain: true; text: qsTr("Show results"); onClicked: input.accepted() }
        }
    }
}
