import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var provider
    readonly property var alerts: provider?.alerts ?? ({enabled: false, quiet: false})
    contentWidth: availableWidth
    clip: true
    onVisibleChanged: if (visible) master.forceActiveFocus(Qt.TabFocusReason)
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Ink { Layout.topMargin: 16; styleName: "heading"; text: qsTr("Read-only accounts") }
        SettingRow {
            label: qsTr("New mail notifications")
            help: qsTr("Show a generic alert after sync when the system tray is active. Message details stay hidden.")
            SettingSwitch {
                id: master
                objectName: "mailAlerts"
                KeyNavigation.tab: quiet.enabled ? quiet : null
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.alerts.enabled
                onToggled: pane.provider.setAlerts(checked, pane.alerts.quiet)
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
                KeyNavigation.backtab: master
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
