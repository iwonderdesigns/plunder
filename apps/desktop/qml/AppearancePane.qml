import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var app
    readonly property var palettes: theme.assets.palettes
    readonly property bool live: Object.keys(theme.omarchy).length > 0
    readonly property string activeTheme: theme.choice === "system" ? (live ? "omarchy" : "os") : theme.choice
    readonly property var layouts: app.listLayouts
    readonly property bool hasPreview: app.listLayout === "SingleStream" || app.listLayout === "Custom"
    clip: true
    contentWidth: availableWidth
    onVisibleChanged: if (visible) contentItem.contentY = 0

    component Heading: Ink {
        Layout.topMargin: 16
        Layout.bottomMargin: 4
        styleName: "heading"
    }
    component Choice: Select {
        Layout.preferredWidth: 380
        Accessible.name: parent.label
    }

    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Heading { text: qsTr("Theme") }
        GridLayout {
            Layout.topMargin: 8
            Layout.bottomMargin: 8
            Layout.fillWidth: true
            columns: width < 640 ? 2 : 4
            uniformCellWidths: true
            columnSpacing: 16
            rowSpacing: 16
            ThemeChoice {
                objectName: "systemTheme"
                text: qsTr("System")
                colors: pane.palettes[theme.systemPalette]
                checked: pane.activeTheme === "os"
                onClicked: pane.app.chooseTheme("os")
            }
            ThemeChoice {
                text: qsTr("Light")
                colors: pane.palettes.light
                checked: pane.activeTheme === "light"
                onClicked: pane.app.chooseTheme("light")
            }
            ThemeChoice {
                objectName: "darkTheme"
                text: qsTr("Dark")
                colors: pane.palettes["mac-dark"]
                checked: pane.activeTheme === "mac-dark"
                onClicked: pane.app.chooseTheme("mac-dark")
            }
            ThemeChoice {
                objectName: "followTheme"
                text: qsTr("Follow Omarchy")
                enabled: pane.live
                colors: pane.live ? theme.omarchy : pane.palettes["tokyo-night"]
                checked: pane.activeTheme === "omarchy"
                onClicked: pane.app.chooseTheme("omarchy")
            }
        }
        RowLayout {
            spacing: 8
            Layout.bottomMargin: 12
            Ink { muted: true; text: qsTr("Current theme") }
            Select {
                objectName: "themeChooser"
                Accessible.name: qsTr("Current theme")
                textRole: "name"
                model: [
                    {key: "os", name: qsTr("System")},
                    {key: "light", name: qsTr("Light")},
                    {key: "mac-dark", name: qsTr("Dark")},
                    {key: "tokyo-night", name: "Tokyo Night"},
                    {key: "catppuccin-latte", name: "Catppuccin Latte"},
                    {key: "vantablack", name: "Vantablack"},
                    ...(pane.live ? [{key: "omarchy", name: qsTr("Follow Omarchy")}] : [])
                ]
                currentIndex: model.findIndex(item => item.key === pane.activeTheme)
                onActivated: index => pane.app.chooseTheme(model[index].key)
            }
            Item { Layout.fillWidth: true }
            Tool { framed: true; enabled: false; text: qsTr("Edit theme…") }
        }
        Divider {}
        Heading { text: qsTr("Message list") }
        SettingRow {
            label: qsTr("Layout")
            RowLayout {
                Layout.fillWidth: false
                Layout.preferredWidth: 380
                spacing: 8
                Select {
                    objectName: "listLayout"
                    Layout.fillWidth: true
                    Accessible.name: qsTr("Layout")
                    model: pane.layouts
                    currentIndex: model.indexOf(pane.app.listLayout)
                    onActivated: index => pane.app.listLayout = model[index]
                }
                Tool { horizontalPadding: 8; objectName: "compareLayouts"; plain: true; text: qsTr("Compare"); onClicked: compare.open() }
            }
        }
        Divider {}
        SettingRow {
            visible: pane.app.listLayout === "Custom"
            label: qsTr("Subject before sender")
            SettingSwitch {
                objectName: "subjectFirst"
                text: qsTr("Subject before sender")
                checked: pane.app.subjectFirst
                onToggled: pane.app.subjectFirst = checked
            }
        }
        Divider { visible: pane.app.listLayout === "Custom" }
        SettingRow {
            label: qsTr("Preview")
            Choice {
                objectName: "previewLines"
                enabled: pane.hasPreview
                model: [qsTr("None"), qsTr("1 line"), qsTr("2 lines"), qsTr("3 lines")]
                currentIndex: enabled ? pane.app.previewLines : 0
                onActivated: index => pane.app.previewLines = index
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Show sender avatars")
            SettingSwitch {
                objectName: "senderPhotos"
                text: qsTr("Show sender avatars")
                checked: pane.app.senderPhotos
                onToggled: pane.app.senderPhotos = checked
            }
        }
        Divider { visible: pane.app.senderPhotos && pane.app.hasConnections }
        SettingRow {
            visible: pane.app.senderPhotos && pane.app.hasConnections
            label: qsTr("Use sender website icons")
            help: qsTr("Contacts sender websites, which can see your IP address. Uses initials when no icon is available.")
            SettingSwitch {
                objectName: "senderIcons"
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.app.senderIcons
                onToggled: pane.app.senderIcons = checked
            }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("Reading pane") }
        SettingRow {
            label: qsTr("Position")
            Choice {
                objectName: "readerPosition"
                readonly property var positions: ["right", "bottom", "hidden"]
                model: [qsTr("Right"), qsTr("Bottom"), qsTr("Hidden")]
                currentIndex: positions.indexOf(pane.app.readerPosition)
                onActivated: index => pane.app.readerPosition = positions[index]
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Message text size")
            Choice {
                objectName: "messageSize"
                readonly property var sizes: pane.app.messageSizes
                model: sizes.map(size => qsTr("%1 px").arg(size))
                currentIndex: sizes.indexOf(pane.app.messageSize)
                onActivated: index => pane.app.messageSize = sizes[index]
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Collapse sidebar in narrow windows")
            Layout.bottomMargin: 12
            SettingSwitch {
                objectName: "collapseSidebar"
                text: qsTr("Collapse sidebar in narrow windows")
                checked: pane.app.collapseSidebar
                onToggled: pane.app.collapseSidebar = checked
            }
        }
    }
    Sheet {
        id: compare
        objectName: "layoutComparison"
        width: Math.min(720, parent.width - 48)
        height: Math.min(630, parent.height - 48)
        contentItem: ColumnLayout {
            spacing: 12
            Ink { text: qsTr("Message list layouts"); styleName: "heading" }
            ScrollView {
                id: samples
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: availableWidth
    onVisibleChanged: if (visible) contentItem.contentY = 0
                clip: true
                Column {
                    width: samples.availableWidth
                    spacing: 8
                    Repeater {
                        model: pane.layouts
                        Column {
                            required property string modelData
                            width: samples.availableWidth
                            Tool {
                                text: modelData
                                current: pane.app.listLayout === modelData
                                onClicked: { pane.app.listLayout = modelData; compare.close() }
                            }
                            ConversationRow {
                                width: parent.width
                                app: pane.app
                                layoutName: modelData
                                message: app.selectedHeader ?? app.state.messages[0] ?? ({})
                                accountHue: app.accounts.find(a => a.accountId === message.accountId)?.hue ?? "gray"
                                selected: false
                                listFocused: false
                                onActivated: { pane.app.listLayout = modelData; compare.close() }
                            }
                        }
                    }
                }
            }
            Tool { Layout.alignment: Qt.AlignRight; text: qsTr("Done"); framed: true; onClicked: compare.close() }
        }
    }
}
