import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var provider
    readonly property var alerts: provider?.alerts ?? ({enabled: false, quiet: false})
    property string failure: ""
    Connections {
        target: pane.provider
        function onMailReady(action, account, arg, result, error) {
            if (action !== "manage" || arg !== "alerts") return
            pane.failure = error ? qsTr("Couldn’t save alerts for %1. Check the account and try again.").arg(account) : ""
        }
    }
    contentWidth: availableWidth
    clip: true
    onVisibleChanged: if (visible) master.forceActiveFocus(Qt.TabFocusReason)
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Ink { Layout.topMargin: 16; styleName: "heading"; text: qsTr("Connected accounts") }
        SettingRow {
            label: qsTr("New mail notifications")
            help: qsTr("Show a generic alert after sync when the system tray is active. Message details stay hidden.")
            SettingSwitch {
                id: master
                objectName: "mailAlerts"
                KeyNavigation.tab: quiet.enabled && !accounts.count ? quiet : null
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.alerts.enabled
                onToggled: pane.provider.setAlerts(checked, pane.alerts.quiet)
            }
        }
        Repeater {
            id: accounts
            model: pane.provider?.accounts ?? []
            SettingRow {
                id: row
                required property var modelData
                label: modelData.account
                Select {
                    id: choice
                    objectName: "alerts-" + row.modelData.account
                    Accessible.name: qsTr("Notifications for %1").arg(row.modelData.account)
                    readonly property var modes: ["all", "starred", "off"]
                    model: [qsTr("All new mail"), qsTr("Starred only"), qsTr("Off")]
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
        Ink { Layout.fillWidth: true; wrapMode: Text.Wrap; visible: !!text; text: pane.failure; color: theme.colors["status-danger"] }
        Divider { Layout.topMargin: 12 }
        Ink { Layout.topMargin: 16; styleName: "heading"; text: qsTr("Quiet hours") }
        SettingRow {
            label: qsTr("Pause notifications overnight")
            help: qsTr("From 10 PM to 7 AM local time. Mail still syncs.")
            SettingSwitch {
                id: quiet
                objectName: "quietHours"
                KeyNavigation.backtab: accounts.count ? null : master
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.alerts.quiet
                enabled: pane.alerts.enabled
                onToggled: pane.provider.setAlerts(pane.alerts.enabled, checked)
            }
        }
        Ink {
            visible: pane.provider?.alertError ?? false
            text: qsTr("Couldn’t access notification settings. Try again.")
            color: theme.colors["status-danger"]
        }
    }
}
