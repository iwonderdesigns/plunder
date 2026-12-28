import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    required property var app
    property bool failed: false
    property bool appearance: false
    readonly property bool compact: width < 940
    width: Math.min(1100, parent.width)
    height: Math.min(800, parent.height)
    padding: 0
    background: Rectangle { color: theme.colors["surface-window"] }
    onOpened: accounts.focusSelected()
    onAboutToShow: {
        appearance = false
        search.clear()
        accounts.reset()
    }

    contentItem: RowLayout {
        spacing: 0
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: sheet.compact ? 64 : 247
            color: theme.colors["surface-sidebar"]
            ColumnLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                anchors.bottomMargin: 12
                spacing: 2
                RowLayout {
                    Layout.preferredHeight: 56
                    Layout.leftMargin: 4
                    spacing: 10
                    Glyph { name: "mail" }
                    Ink { visible: !sheet.compact; text: "Plunder"; styleName: "ui-strong" }
                }
                Ink {
                    visible: !sheet.compact
                    leftPadding: 12
                    topPadding: 4
                    bottomPadding: 8
                    text: qsTr("Preferences")
                    styleName: "heading"
                }
                ScrollView {
                    id: navigation
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    contentWidth: availableWidth
                    Column {
                        width: navigation.availableWidth
                        spacing: 2
                        Repeater {
                            model: [
                                [qsTr("General"), "settings"], [qsTr("Profiles"), "users"],
                                [qsTr("Accounts"), "inbox"], [qsTr("Appearance"), "paintbrush"],
                                [qsTr("Composing"), "square-pen"], [qsTr("Signatures"), "signature"],
                                [qsTr("Notifications"), "bell"], [qsTr("Shortcuts"), "keyboard"],
                                [qsTr("Privacy and security"), "shield"], [qsTr("AI"), "sparkles"],
                                [qsTr("Plugins"), "puzzle"], [qsTr("Advanced"), "sliders-horizontal"]
                            ]
                            Tool {
                                required property var modelData
                                width: parent.width
                                spacing: 12
                                text: modelData[0]
                                glyph: modelData[1]
                                iconOnly: sheet.compact
                                enabled: glyph === "inbox" || glyph === "paintbrush"
                                visible: text.toLowerCase().includes(search.text.trim().toLowerCase())
                                current: glyph === (sheet.appearance ? "paintbrush" : "inbox")
                                Accessible.selected: current
                                iconInk: theme.colors[current ? "accent-text" : "text-muted"]
                                onClicked: sheet.appearance = glyph === "paintbrush"
                            }
                        }
                    }
                }
                Divider { color: theme.colors["divider-sidebar"]; Layout.bottomMargin: 6 }
                Tool {
                    Layout.fillWidth: true
                    text: qsTr("Back to mail")
                    iconOnly: sheet.compact
                    glyph: "chevron-left"
                    spacing: 12
                    onClicked: sheet.close()
                }
            }
        }
        Rectangle { Layout.fillHeight: true; implicitWidth: 1; color: theme.colors["divider-sidebar"] }
        ColumnLayout {
            Layout.fillHeight: true
            Layout.fillWidth: true
            spacing: 0
            RowLayout {
                Layout.leftMargin: 24
                Layout.rightMargin: 24
                Layout.preferredHeight: 55
                Ink {
                    Layout.fillWidth: true
                    styleName: "heading"
                    text: sheet.appearance ? qsTr("Appearance") : qsTr("Accounts")
                }
                Field {
                    id: search
                    objectName: "preferencesSearch"
                    Layout.preferredWidth: 260
                    placeholderText: qsTr("Search preferences")
                    Accessible.name: placeholderText
                    glyph: "search"
                    onAccepted: {
                        const term = text.trim().toLowerCase()
                        if (qsTr("Appearance").toLowerCase().includes(term) && term) sheet.appearance = true
                        else if (qsTr("Accounts").toLowerCase().includes(term)) sheet.appearance = false
                    }
                }
            }
            Divider {}
            AccountsPane {
                id: accounts
                Layout.fillWidth: true
                Layout.fillHeight: true
                visible: !sheet.appearance
                sheet: sheet
            }
            RowLayout {
                visible: sheet.appearance
                Layout.margins: 24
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
            Item { visible: sheet.appearance; Layout.fillHeight: true }
        }
    }
}
