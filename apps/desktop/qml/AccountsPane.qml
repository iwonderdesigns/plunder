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
    clip: true
    contentWidth: availableWidth
    function focusSelected() {
        if (app.connected) { addAccount.forceActiveFocus(Qt.TabFocusReason); return }
        rows.itemAt(selected)?.forceActiveFocus(Qt.TabFocusReason)
    }
    function reset() {
        app.providers?.refresh()
        selected = 0
        sheet.failed = false
        contentItem.contentY = 0
    }
    function change(value, id = account.accountId) {
        sheet.failed = !app.ready || !app.sendCommand({action: "account", account: id, change: value})
    }

    readonly property bool needsRetry: (app.providers?.staleAccounts.length ?? 0) > 0
    readonly property bool settingUp: setup.visible || manage.visible
    function cancelSetup() { setup.close(); manage.close() }
    ManageAccountSheet {
        id: manage
        service: pane.app.providers
        onClosed: (retryStatus.visible ? retryStatus : addAccount).forceActiveFocus(Qt.TabFocusReason)
    }
    AddAccountSheet {
        id: setup
        service: pane.app.providers
        onClosed: {
            addAccount.forceActiveFocus(Qt.TabFocusReason)
            if (service?.error) service.refresh()
        }
    }
    Connections {
        target: pane.app
        function onLockedChanged() { if (pane.app.locked) pane.cancelSetup() }
        function onVisibleChanged() { if (!pane.app.visible) pane.cancelSetup() }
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
        enabled: pane.app.connected || pane.app.ready
        Item { implicitHeight: 16 }
        Repeater {
            id: rows
            model: pane.app.connected ? 0 : pane.app.accounts.length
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
                Keys.onTabPressed: event => {
                    if (event.modifiers & Qt.ShiftModifier) {
                        if (index > 0) rows.itemAt(index - 1).forceActiveFocus(Qt.BacktabFocusReason)
                        else event.accepted = false
                        return
                    }
                    const next = rows.itemAt(index + 1) ?? addAccount
                    next.forceActiveFocus(Qt.TabFocusReason)
                }
                Keys.onBacktabPressed: event => {
                    if (index > 0) rows.itemAt(index - 1).forceActiveFocus(Qt.BacktabFocusReason)
                    else event.accepted = false
                }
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
        Repeater {
            model: pane.app.providers?.accounts ?? []
            RowLayout {
                id: liveRow
                readonly property bool needsRefresh: pane.app.providers.staleAccounts.includes(modelData.account)
                required property var modelData
                Layout.fillWidth: true
                Layout.preferredHeight: 50
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                spacing: 12
                Avatar { Layout.preferredWidth: 32; Layout.preferredHeight: 32; name: parent.modelData.account; color: theme.colors["chip-" + pane.app.accountHue(name)] }
                Ink { Layout.fillWidth: true; text: parent.modelData.account; styleName: "ui-strong" }
                AccountStatus {
                    objectName: "status-" + liveRow.modelData.account
                    status: liveRow.modelData.status
                    detail: status !== "connected" ? "" : liveRow.modelData.writable ? qsTr("Edits allowed") : qsTr("Read-only")
                }
                Tool {
                    objectName: "access-" + liveRow.modelData.account
                    visible: liveRow.modelData.status === "connected"
                    enabled: !pane.app.providers.editBusy && !liveRow.needsRefresh
                    text: liveRow.modelData.writable ? qsTr("Make read-only…") : qsTr("Allow edits…")
                    framed: true
                    onClicked: {
                        manage.begin(liveRow.modelData)
                        manage.choose(liveRow.modelData.writable ? "disable-edits" : "enable-edits")
                    }
                }
                Tool {
                    visible: pane.availableWidth >= 600
                    text: qsTr("Open mail")
                    framed: true
                    enabled: !pane.app.providers.editBusy
                    onClicked: pane.app.openProvider(liveRow.modelData.account)
                }
                Tool {
                    objectName: "manage-" + liveRow.modelData.account
                    text: qsTr("Manage %1").arg(liveRow.modelData.account)
                    iconOnly: true
                    glyph: "ellipsis"
                    enabled: !pane.app.providers.editBusy && !liveRow.needsRefresh
                    onClicked: manage.begin(liveRow.modelData)
                }
            }
        }
        Ink {
            visible: !setup.visible && (pane.needsRetry || !!pane.app.providers?.error) && !pane.app.providers?.editBusy
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: pane.needsRetry ? qsTr("Sending settings changed. Refresh accounts before managing them again.") :
                                    qsTr("Couldn’t check connected accounts. Reopen Preferences to retry.")
            color: theme.colors["status-danger"]
        }
        Tool {
            id: retryStatus
            objectName: "retryAccountStatus"
            visible: pane.needsRetry
            enabled: !pane.app.providers?.editBusy
            text: qsTr("Refresh accounts")
            framed: true
            onClicked: pane.app.providers.refresh()
        }
        RowLayout {
            Layout.topMargin: 8
            Layout.bottomMargin: 12
            spacing: 8
            Tool {
                id: addAccount
                objectName: "addAccount"
                enabled: !!pane.app.providers && !pane.app.providers.editBusy
                framed: true
                glyph: "plus"
                glyphSize: 16
                text: qsTr("Add account")
                Keys.onBacktabPressed: rows.itemAt(rows.count - 1)?.forceActiveFocus(Qt.BacktabFocusReason)
                onClicked: setup.open()
            }
            Tool {
                visible: pane.app.hasConnections
                objectName: "demoMode"
                text: pane.app.connected ? qsTr("View sample mail") : qsTr("Return to connected mail")
                onClicked: {
                    pane.app.demoMode = !pane.app.demoMode
                    pane.sheet.close()
                }
            }
            Select {
                id: sender
                visible: !pane.app.connected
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
        ColumnLayout {
            visible: !pane.app.connected
            Layout.fillWidth: true
            spacing: 0
            Divider {}
            Ink {
                Layout.fillWidth: true
                Layout.topMargin: 16
                Layout.bottomMargin: 4
                text: pane.account?.name ?? ""
                styleName: "heading"
            }
            SettingRow {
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
            SettingRow {
                label: qsTr("Include in unified inbox")
                SettingSwitch {
                    objectName: "accountUnified"
                    text: qsTr("Include in unified inbox")
                    checked: pane.account?.unified ?? false
                    onToggled: pane.change({unified: checked})
                }
            }
            Divider {}
            SettingRow {
                label: qsTr("Get new mail")
                help: qsTr("Checks every 5 minutes if that isn’t available.")
                PreviewChoice { Accessible.name: qsTr("Get new mail"); model: [qsTr("As it arrives")] }
            }
            Divider {}
            SettingRow {
                label: qsTr("Message headers")
                PreviewChoice { Accessible.name: qsTr("Message headers"); model: [qsTr("Last 90 days")] }
            }
            Divider {}
            SettingRow {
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
}
