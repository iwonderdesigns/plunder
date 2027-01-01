import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var provider
    readonly property var alerts: provider?.alerts ?? ({enabled: false, quiet: false})
    FeedbackToast {
        id: feedback
        parent: pane
        undoName: "dismissNotificationFeedback"
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: 16
        width: Math.min(implicitWidth, parent.width - 32)
    }
    Connections {
        target: pane.provider
        function onMailReady(action, account, arg, result, error) {
            if (!pane.visible || action !== "manage" || !["alerts", "mute-sender", "focus", "pause-focus"].includes(arg)) return
            if (error) feedback.post(qsTr("Couldn’t save alerts for %1. Check the account and address.").arg(account), true)
            else if (arg === "focus" || arg === "pause-focus") feedback.post(qsTr("Focus updated"), false)
            else if (arg === "mute-sender") feedback.post(qsTr("Notification rule updated"), false)
        }
    }
    contentWidth: availableWidth
    clip: true
    onVisibleChanged: if (visible) master.forceActiveFocus(Qt.TabFocusReason)
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Ink { Layout.topMargin: 16; styleName: "heading"; text: qsTr("Desktop alerts") }
        SettingRow {
            label: qsTr("Mail and reminder notifications")
            help: qsTr("Notify me about new unread mail and due Follow-ups.")
            SettingSwitch {
                id: master
                objectName: "mailAlerts"
                KeyNavigation.tab: details.enabled ? details : null
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.alerts.enabled
                onToggled: pane.provider.setAlerts(checked, pane.alerts.quiet, pane.alerts.details)
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Show sender and subject")
            help: qsTr("Your desktop may keep these details in notification history. Turn off for generic alerts.")
            SettingSwitch {
                id: details
                objectName: "notificationDetails"
                KeyNavigation.backtab: master
                KeyNavigation.tab: accounts.count ? null : quiet
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: !!pane.alerts.details
                enabled: pane.alerts.enabled
                onToggled: pane.provider.setAlerts(pane.alerts.enabled, pane.alerts.quiet, checked)
            }
        }
        SettingRow {
            visible: !!pane.provider?.accounts.length
            label: qsTr("Focus")
            help: qsTr("Show unified mail and alerts from one account. Other accounts keep syncing.")
            Select {
                id: focusAccount
                objectName: "focusAccount"
                readonly property var rows: pane.provider?.accounts ?? []
                readonly property int activeIndex: rows.findIndex(a => a.focused || a.focusPaused)
                readonly property var activeRow: rows[activeIndex]
                Accessible.name: parent.label
                model: [qsTr("All accounts")].concat(rows.map(a => a.account))
                currentIndex: activeIndex + 1
                enabled: !pane.provider?.busy
                onActivated: index => {
                    const target = rows[index ? index - 1 : activeIndex]
                    currentIndex = Qt.binding(() => activeIndex + 1)
                    if (target && index !== currentIndex)
                        pane.provider.manage(target.account, {action: "focus", generation: target.generation, enabled: index > 0})
                }
            }
        }
        SettingRow {
            visible: !!focusAccount.activeRow
            label: focusAccount.activeRow?.focusPaused ? qsTr("Focus paused") : qsTr("Focus active")
            help: qsTr("Pause to see all accounts without clearing your filters.")
            Tool {
                objectName: "pauseFocus"
                text: focusAccount.activeRow?.focusPaused ? qsTr("Resume Focus") : qsTr("Pause Focus")
                enabled: !!focusAccount.activeRow && !pane.provider?.busy
                framed: true
                onClicked: {
                    const target = focusAccount.activeRow
                    pane.provider.manage(target.account, {action: "pause-focus", generation: target.generation,
                        paused: !target.focusPaused})
                }
            }
        }
        SettingRow {
            visible: !!focusAccount.activeRow?.focused
            label: qsTr("Focus label")
            help: qsTr("New mail arrives without local labels. Choosing a label silences new mail alerts.")
            Select {
                id: focusLabel
                objectName: "focusLabel"
                Accessible.name: parent.label
                readonly property var labels: ["", "Studio", "Travel", "Receipts"]
                model: [qsTr("All labels")].concat(labels.slice(1))
                currentIndex: labels.indexOf(focusAccount.activeRow?.focusLabel ?? "")
                enabled: !pane.provider?.busy
                onActivated: index => {
                    const target = focusAccount.activeRow
                    currentIndex = Qt.binding(() => labels.indexOf(focusAccount.activeRow?.focusLabel ?? ""))
                    if (target && index !== currentIndex)
                        pane.provider.manage(target.account, {action: "focus", generation: target.generation,
                            enabled: true, address: target.focusSender ?? "", label: labels[index]})
                }
            }
        }
        SettingRow {
            id: senderRow
            visible: !!focusAccount.activeRow?.focused
            label: qsTr("Focus sender")
            help: qsTr("Limit Focus to one email address. Clear and save to include all senders.")
            RowLayout {
                Field {
                    id: focusSender
                    objectName: "focusSender"
                    Accessible.name: senderRow.label
                    Layout.preferredWidth: Math.max(100, Math.min(290, pane.availableWidth - 168))
                    text: focusAccount.activeRow?.focusSender ?? ""
                    maximumLength: 320
                    placeholderText: qsTr("sender@example.com")
                    onAccepted: if (saveFocus.enabled) saveFocus.clicked()
                }
                Tool {
                    id: saveFocus
                    text: qsTr("Save")
                    framed: true
                    enabled: !pane.provider?.busy && !!focusAccount.activeRow &&
                        focusSender.text.trim() !== (focusAccount.activeRow?.focusSender ?? "")
                    onClicked: {
                        const target = focusAccount.activeRow
                        pane.provider.manage(target.account, {action: "focus", generation: target.generation,
                            enabled: true, address: focusSender.text.trim(), label: target.focusLabel ?? ""})
                    }
                }
            }
        }
        Repeater {
            id: accounts
            model: pane.provider?.accounts ?? []
            SettingRow {
                id: row
                required property var modelData
                label: modelData.account
                help: modelData.alerts !== "smart" ? "" : modelData.smartFolders?.length
                    ? qsTr("Match new unread mail now and check downloaded content for 24 hours.")
                    : qsTr("No smart folders yet. Create one in this account to receive alerts.")
                Select {
                    id: choice
                    objectName: "alerts-" + row.modelData.account
                    Accessible.name: qsTr("Notifications for %1").arg(row.modelData.account)
                    readonly property var modes: ["all", "starred", "off", "smart"]
                    model: [qsTr("All new mail"), qsTr("Starred only"), qsTr("Off"), qsTr("Smart folders only")]
                    currentIndex: modes.indexOf(row.modelData.alerts ?? "all")
                    enabled: !!row.modelData.generation && pane.alerts.enabled && !pane.provider?.busy
                    onActivated: index => {
                        const account = row.modelData
                        const mode = modes[index]
                        currentIndex = modes.indexOf(account.alerts ?? "all")
                        if (mode !== (account.alerts ?? "all"))
                            pane.provider.manage(account.account, {generation: account.generation, action:"alerts", mode})
                    }
                }
            }
        }
        Repeater {
            model: pane.provider?.accounts ?? []
            SettingRow {
                id: mute
                required property var modelData
                label: qsTr("Mute sender · %1").arg(modelData.account)
                help: qsTr("Silence alerts from one address. Clear and save to resume.")
                RowLayout {
                    Field {
                        id: address
                        objectName: "mutedSender-" + mute.modelData.account
                        Accessible.name: mute.label
                        Layout.preferredWidth: Math.max(100, Math.min(290, pane.availableWidth - 168))
                        text: mute.modelData.mutedSender ?? ""
                        maximumLength: 320
                        placeholderText: qsTr("sender@example.com")
                        onAccepted: if (save.enabled) save.clicked()
                    }
                    Tool {
                        id: save
                        text: qsTr("Save")
                        framed: true
                        enabled: !pane.provider.busy && !!mute.modelData.generation &&
                            address.text.trim() !== (mute.modelData.mutedSender ?? "")
                        onClicked: pane.provider.manage(mute.modelData.account, {
                            action: "mute-sender", generation: mute.modelData.generation, address: address.text.trim()
                        })
                    }
                }
            }
        }
        Divider { Layout.topMargin: 12 }
        Ink { Layout.topMargin: 16; styleName: "heading"; text: qsTr("Quiet hours") }
        SettingRow {
            label: qsTr("Pause notifications overnight")
            help: qsTr("From 10 PM to 7 AM local time. Mail still syncs.")
            SettingSwitch {
                id: quiet
                objectName: "quietHours"
                KeyNavigation.backtab: accounts.count ? null : details
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.alerts.quiet
                enabled: pane.alerts.enabled
                onToggled: pane.provider.setAlerts(pane.alerts.enabled, checked, pane.alerts.details)
            }
        }
        Ink {
            visible: pane.provider?.alertError ?? false
            text: qsTr("Couldn’t access notification settings. Try again.")
            color: theme.colors["status-danger"]
        }
    }
}
