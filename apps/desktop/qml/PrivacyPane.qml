import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var app
    readonly property var policy: app.autoLock
    readonly property var options: policy?.settings ?? ({ enabled: false, minutes: 10, desktop: true, sleep: true })
    readonly property var times: [0, 1, 5, 10, 15, 30, 60]
    clip: true
    contentWidth: availableWidth
    onVisibleChanged: if (visible) {
        contentItem.contentY = 0
        if (master.enabled) master.forceActiveFocus(Qt.TabFocusReason)
    }
    function change(key, value) {
        const next = Object.assign({}, options)
        next[key] = value
        policy.configure(next.enabled, next.minutes, next.desktop, next.sleep)
    }
    function reveal(control) {
        const y = control.mapToItem(contentItem.contentItem, 0, 0).y
        if (y < contentItem.contentY || y + control.height > contentItem.contentY + availableHeight)
            contentItem.contentY = Math.max(0, y - availableHeight / 2)
    }
    component Heading: Ink {
        Layout.topMargin: 16
        Layout.bottomMargin: 4
        styleName: "heading"
    }
    component Choice: Select {
        Layout.preferredWidth: 380
        Accessible.name: parent.label
        onActiveFocusChanged: if (activeFocus) pane.reveal(this)
    }
    component Trigger: SettingSwitch {
        required property string key
        enabled: !!pane.policy && (key === "enabled" || pane.options.enabled)
        Accessible.name: parent.label
        Accessible.description: parent.help
        checked: pane.options[key]
        onToggled: pane.change(key, checked)
        onActiveFocusChanged: if (activeFocus) pane.reveal(this)
    }
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Heading { text: qsTr("Reading mail") }
        SettingRow {
            label: qsTr("Block remote images")
            help: qsTr("The preview blocks remote images.")
            SettingSwitch { Accessible.name: parent.label; checked: true; enabled: false }
        }
        Divider {}
        SettingRow {
            label: qsTr("Block tracking pixels")
            help: qsTr("Independent tracking controls are planned.")
            SettingSwitch { Accessible.name: parent.label; enabled: false }
        }
        Divider {}
        SettingRow {
            label: qsTr("Remove tracking from links")
            SettingSwitch { Accessible.name: parent.label; enabled: false }
        }
        Divider {}
        SettingRow {
            label: qsTr("Read receipts")
            Choice { model: [qsTr("Not sent in the preview")]; enabled: false }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("App lock") }
        SettingRow {
            label: qsTr("Lock Plunder automatically")
            help: pane.policy?.error ?? ""
            Trigger {
                id: master
                objectName: "automaticLock"
                key: "enabled"
                KeyNavigation.tab: timeout.enabled ? timeout : null
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Unlock with")
            Choice {
                model: [pane.app.appLock?.needsPassword ? qsTr("Login password") : qsTr("Fingerprint or password")]
                enabled: false
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Lock after")
            help: qsTr("Time without input in Plunder.")
            Choice {
                id: timeout
                objectName: "lockTimeout"
                KeyNavigation.tab: desktop
                enabled: pane.options.enabled
                model: [qsTr("Never"), qsTr("1 minute"), qsTr("5 minutes"), qsTr("10 minutes"),
                        qsTr("15 minutes"), qsTr("30 minutes"), qsTr("1 hour")]
                currentIndex: pane.times.indexOf(pane.options.minutes)
                onActivated: index => pane.change("minutes", pane.times[index])
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("When the desktop locks")
            Trigger {
                id: desktop
                objectName: "lockDesktop"
                key: "desktop"
                KeyNavigation.tab: sleep
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("When the computer sleeps")
            Trigger { id: sleep; objectName: "lockSleep"; key: "sleep" }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("Screen sharing") }
        SettingRow {
            label: qsTr("Hide mail while sharing the screen")
            help: qsTr("Planned for a later version.")
            SettingSwitch { Accessible.name: parent.label; enabled: false }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("Encrypted mail") }
        SettingRow {
            label: qsTr("OpenPGP and S/MIME")
            Ink { Layout.preferredWidth: 380; muted: true; text: qsTr("Planned for a later version") }
        }
    }
}
