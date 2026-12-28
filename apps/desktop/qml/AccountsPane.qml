import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var sheet
    readonly property var app: sheet.app
    property int selected: 0
    readonly property var account: app.accounts[selected]
    readonly property bool stacked: availableWidth < 714
    clip: true
    contentWidth: availableWidth
    function focusSelected() {
        rows.itemAt(selected)?.forceActiveFocus(Qt.TabFocusReason)
    }
    function reset() {
        selected = 0
        sheet.failed = false
        contentItem.contentY = 0
    }
    function change(value, id = account.accountId) {
        sheet.failed = !app.ready || !app.sendCommand({action: "account", account: id, change: value})
    }

    component Setting: GridLayout {
        id: setting
        required property string label
        property string help: ""
        Layout.fillWidth: true
        Layout.minimumHeight: 51
        Layout.topMargin: pane.stacked ? 8 : 0
        Layout.bottomMargin: pane.stacked ? 8 : 0
        columns: pane.stacked ? 1 : 2
        columnSpacing: 24
        rowSpacing: 4
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Ink { Layout.fillWidth: true; text: setting.label }
            Ink {
                visible: !!text
                Layout.fillWidth: true
                text: setting.help
                muted: true
                styleName: "small"
                wrapMode: Text.Wrap
            }
        }
    }
    component PreviewChoice: Select {
        Layout.preferredWidth: 380
        enabled: false
        Accessible.description: qsTr("Available when sync is supported")
    }

    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        enabled: pane.app.ready
        Item { implicitHeight: 16 }
        Repeater {
            id: rows
            model: pane.app.accounts.length
            AbstractButton {
                id: row
                readonly property var modelData: pane.app.accounts[index]
                required property int index
                Layout.fillWidth: true
                implicitHeight: 50
                horizontalPadding: 12
                verticalPadding: 6
                focusPolicy: Qt.StrongFocus
                objectName: "preferences-" + modelData.accountId
                text: modelData.name
                Accessible.selected: pane.selected === index
                Accessible.description: address.text
                onClicked: pane.selected = index
                background: Rectangle {
                    radius: theme.assets.sizes["radius-md"]
                    color: row.hovered || pane.selected === row.index ? theme.colors["selection-quiet"] : "transparent"
                    border.width: row.visualFocus ? 2 : 0
                    border.color: theme.colors.focus
                }
                contentItem: RowLayout {
                    spacing: 12
                    Avatar {
                        Layout.preferredWidth: 32
                        Layout.preferredHeight: 32
                        name: row.text
                        color: theme.colors["chip-" + row.modelData.hue]
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Ink { Layout.fillWidth: true; styleName: "ui-strong"; text: row.text }
                        Ink {
                            id: address
                            Layout.fillWidth: true
                            styleName: "small"
                            muted: true
                            text: row.modelData.accountId === "work" ? "alex@northline.studio · IMAP" : "alex@example.com · Gmail"
                        }
                    }
                    Glyph { name: "circle-check"; size: 16; ink: theme.colors["status-success"] }
                    Ink { Layout.leftMargin: -6; text: qsTr("Sample"); color: theme.colors["status-success"]; styleName: "small" }
                }
            }
        }
        RowLayout {
            Layout.topMargin: 8
            Layout.bottomMargin: 12
            spacing: 8
            Tool { enabled: false; framed: true; glyph: "plus"; glyphSize: 16; text: qsTr("Add account") }
            Select {
                id: sender
                objectName: "defaultSender"
                Layout.preferredWidth: Math.min(360, senderWidth.advanceWidth + 80)
                TextMetrics { id: senderWidth; text: sender.displayText; font: sender.font }
                Accessible.name: qsTr("Default sending account")
                model: pane.app.accounts
                textRole: "name"
                currentIndex: model.findIndex(a => a.accountId === pane.app.state.defaultSender)
                displayText: qsTr("Default sending account: %1").arg(currentText)
                onActivated: index => pane.change("defaultSender", model[index].accountId)
            }
        }
        Divider {}
        Ink {
            Layout.fillWidth: true
            Layout.topMargin: 16
            Layout.bottomMargin: 4
            text: pane.account?.name ?? ""
            styleName: "heading"
        }
        Setting {
            label: qsTr("Name and color")
            RowLayout {
                Layout.fillWidth: false
                Layout.preferredWidth: 380
                spacing: 8
                Field {
                    objectName: "accountName"
                    Layout.fillWidth: true
                    maximumLength: 32
                    Accessible.name: qsTr("Account name")
                    readonly property string savedName: pane.account?.name ?? ""
                    text: savedName
                    onEditingFinished: {
                        const value = text.trim()
                        if (pane.account && value !== pane.account.name) {
                            if (!value || pane.app.accounts.some(a => a.accountId !== pane.account.accountId &&
                                    a.name.toLowerCase() === value.toLowerCase())) pane.sheet.failed = true
                            else pane.change({name: value})
                        }
                        text = Qt.binding(() => savedName)
                    }
                }
                Select {
                    objectName: "accountColor"
                    Layout.preferredWidth: 130
                    Accessible.name: qsTr("Account color")
                    readonly property var hues: ["blue", "purple", "teal", "orange", "pink", "gray"]
                    model: [qsTr("Blue"), qsTr("Purple"), qsTr("Teal"), qsTr("Orange"), qsTr("Pink"), qsTr("Gray")]
                    hue: pane.account?.hue ?? ""
                    currentIndex: hues.indexOf(hue)
                    onActivated: index => pane.change({hue: hues[index]})
                }
            }
        }
        Ink {
            Layout.fillWidth: true
            visible: pane.sheet.failed || pane.app.disconnected
            color: theme.colors["status-danger"]
            wrapMode: Text.Wrap
            text: pane.app.disconnected ? qsTr("Service disconnected. Return to mail to reconnect.")
                : qsTr("Couldn’t update account. Use a unique name and try again.")
        }
        Divider {}
        Setting {
            label: qsTr("Include in unified inbox")
            Item {
                Layout.preferredWidth: 380
                implicitHeight: 36
                Switch {
                    id: unified
                    objectName: "accountUnified"
                    text: qsTr("Include in unified inbox")
                    width: 44
                    height: 36
                    padding: 0
                    checked: pane.account?.unified ?? false
                    onToggled: pane.change({unified: checked})
                    contentItem: Item {}
                    indicator: Rectangle {
                        y: 6
                        width: 44
                        height: 24
                        radius: 12
                        color: theme.colors[unified.checked ? "accent-fill" : "control-border"]
                        Rectangle {
                            x: unified.checked !== unified.mirrored ? 24 : 4
                            y: 4
                            width: 16; height: 16; radius: 8
                            color: theme.colors[unified.checked ? "accent-on-fill" : "surface-window"]
                        }
                        Rectangle {
                            visible: unified.visualFocus
                            anchors.fill: parent
                            anchors.margins: -3
                            radius: 15
                            color: "transparent"
                            border.width: 2
                            border.color: theme.colors.focus
                        }
                    }
                }
            }
        }
        Divider {}
        Setting {
            label: qsTr("Get new mail")
            help: qsTr("Checks every 5 minutes if that isn’t available.")
            PreviewChoice { Accessible.name: qsTr("Get new mail"); model: [qsTr("As it arrives")] }
        }
        Divider {}
        Setting {
            label: qsTr("Message headers")
            PreviewChoice { Accessible.name: qsTr("Message headers"); model: [qsTr("Last 90 days")] }
        }
        Divider {}
        Setting {
            label: qsTr("Downloaded messages")
            PreviewChoice { Accessible.name: qsTr("Downloaded messages"); model: [qsTr("Keep until 2 GB is used")] }
        }
        Divider { Layout.topMargin: 14 }
        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: 14
            Layout.bottomMargin: 16
            spacing: 8
            Ink {
                Layout.fillWidth: true
                muted: true
                styleName: "small"
                wrapMode: Text.Wrap
                text: qsTr("Sample only. No mail is synced or sent.")
            }
            Tool { enabled: false; framed: true; text: qsTr("Pause account") }
            Tool { enabled: false; framed: true; text: qsTr("Remove account…"); ink: theme.colors["status-danger"] }
        }
    }
}
