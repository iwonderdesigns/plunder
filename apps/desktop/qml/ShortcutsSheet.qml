import QtQuick
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    required property var commands
    readonly property bool mac: Qt.platform.os === "osx"
    contentItem: ColumnLayout {
        spacing: 4
        Ink { text: qsTr("Keyboard shortcuts"); styleName: "heading"; Layout.bottomMargin: 8 }
        Repeater {
            model: sheet.commands
            RowLayout {
                required property var modelData
                Layout.fillWidth: true
                Ink { Layout.fillWidth: true; text: parent.modelData.description }
                Keycaps { keys: sheet.mac ? parent.modelData.keys.replace(/Ctrl/g, "Command") : parent.modelData.keys }
            }
        }
        Tool { Layout.alignment: Qt.AlignRight; Layout.topMargin: 8; framed: true; text: qsTr("Done"); onClicked: sheet.close() }
    }
}
