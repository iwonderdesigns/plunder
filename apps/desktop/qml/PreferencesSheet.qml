import QtQuick
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    width: Math.min(560, parent.width - 64)
    contentItem: ColumnLayout {
        spacing: 16
        Ink { text: qsTr("Preferences"); styleName: "title" }
        RowLayout {
            spacing: 24
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Ink { Layout.fillWidth: true; text: qsTr("Appearance") }
                Ink {
                    Layout.fillWidth: true
                    styleName: "small"
                    muted: true
                    wrapMode: Text.Wrap
                    text: qsTr("System follows Omarchy when available.")
                }
            }
            Select {
                id: chooser
                objectName: "themeChooser"
                Layout.preferredWidth: 240
                Accessible.name: qsTr("Appearance")
                textRole: "name"
                valueRole: "key"
                model: [
                    {key: "system", name: qsTr("System")},
                    {key: "light", name: qsTr("Light")},
                    {key: "mac-dark", name: qsTr("Mac dark")},
                    {key: "tokyo-night", name: "Tokyo Night"},
                    {key: "catppuccin-latte", name: "Catppuccin Latte"},
                    {key: "vantablack", name: "Vantablack"}
                ]
                currentIndex: model.findIndex(item => item.key === theme.choice)
                onActivated: index => theme.choice = model[index].key
            }
        }
        Divider {}
        Ink {
            Layout.fillWidth: true
            styleName: "small"
            muted: true
            text: qsTr("Sample mode keeps changes in memory until the service stops. No email is sent.")
            wrapMode: Text.Wrap
        }
        Tool { Layout.alignment: Qt.AlignRight; framed: true; text: qsTr("Done"); onClicked: sheet.close() }
    }
}
