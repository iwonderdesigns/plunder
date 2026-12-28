import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var login
    clip: true
    contentWidth: availableWidth
    onVisibleChanged: if (visible && login) {
        contentItem.contentY = 0
        login.refresh()
        if (startup.enabled) startup.forceActiveFocus(Qt.TabFocusReason)
    }

    component Heading: Ink {
        Layout.topMargin: 16
        Layout.bottomMargin: 4
        styleName: "heading"
    }
    component FixedChoice: Select {
        Layout.preferredWidth: 380
        Accessible.name: parent.label
        enabled: false
    }

    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Heading { text: qsTr("Starting and quitting") }
        SettingRow {
            label: qsTr("Start at login")
            help: pane.login?.help ?? ""
            SettingSwitch {
                id: startup
                objectName: "loginStartup"
                Accessible.name: parent.label
                Accessible.description: parent.help
                enabled: pane.login?.available ?? false
                checked: pane.login?.enabled ?? false
                onToggled: pane.login.setEnabled(checked)
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Open to")
            FixedChoice { model: [qsTr("Unified inbox")] }
        }
        Divider {}
        SettingRow {
            label: qsTr("Keep the service running when the window is closed")
            help: qsTr("Quitting Plunder stops the service.")
            SettingSwitch { Accessible.name: parent.label; enabled: false; checked: true }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("Reading") }
        SettingRow {
            label: qsTr("Mark as read")
            FixedChoice { model: [qsTr("Manually")] }
        }
        Divider {}
        SettingRow {
            label: qsTr("After archiving")
            FixedChoice { model: [qsTr("Open the next conversation")] }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("Updates") }
        SettingRow {
            label: qsTr("Release channel")
            FixedChoice { model: [qsTr("Preview")] }
        }
        Divider {}
        SettingRow {
            label: qsTr("Share anonymous usage data")
            help: qsTr("The preview does not collect usage data.")
            SettingSwitch { Accessible.name: parent.label; enabled: false }
        }
    }
}
