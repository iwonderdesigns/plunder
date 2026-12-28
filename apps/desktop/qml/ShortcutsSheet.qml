import QtQuick
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    readonly property bool mac: Qt.platform.os === "osx"
    contentItem: ColumnLayout {
        spacing: 4
        Ink { text: qsTr("Keyboard shortcuts"); styleName: "heading"; Layout.bottomMargin: 8 }
        Repeater {
            model: [
                [qsTr("Next conversation"), "J"],
                [qsTr("Previous conversation"), "K"],
                [qsTr("Open conversation"), "Enter"],
                [qsTr("Star or remove star"), "S"],
                [qsTr("Archive or move to inbox"), "E"],
                [qsTr("Undo last move"), "Ctrl Z"],
                [qsTr("Search this view"), "Ctrl K"],
                [qsTr("New message"), "Ctrl N"],
                [qsTr("Reply or edit draft"), "Ctrl R"],
                [qsTr("Save draft"), "Ctrl S"],
                [qsTr("Preferences"), "Ctrl ,"],
                [qsTr("Dismiss or go back"), "Esc"],
                [qsTr("Show shortcuts"), "?"],
                [qsTr("Quit Plunder"), "Ctrl Q"]
            ]
            RowLayout {
                required property var modelData
                Layout.fillWidth: true
                Ink { Layout.fillWidth: true; text: parent.modelData[0] }
                Keycaps { keys: sheet.mac ? parent.modelData[1].replace("Ctrl", "Command") : parent.modelData[1] }
            }
        }
        Tool { Layout.alignment: Qt.AlignRight; Layout.topMargin: 8; framed: true; text: qsTr("Done"); onClicked: sheet.close() }
    }
}
