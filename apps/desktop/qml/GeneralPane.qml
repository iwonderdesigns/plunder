import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var login
    required property var updates
    function focusUpdates() {
        check.forceActiveFocus(Qt.TabFocusReason)
        Qt.callLater(revealCheck)
    }
    // Stacked rows can finish wrapping after the sheet has given focus to
    // the button. Recheck once the viewport and its contents have settled.
    function revealCheck() {
        if (!visible || !check.activeFocus) return
        const top = check.mapToItem(pane, 0, 0).y
        if (top < 0 || top + check.height > availableHeight) {
            const limit = Math.max(0, contentHeight - availableHeight)
            contentItem.contentY = Math.max(0, Math.min(limit,
                contentItem.contentY + top - availableHeight / 2))
        }
    }
    onAvailableHeightChanged: Qt.callLater(revealCheck)
    onContentHeightChanged: Qt.callLater(revealCheck)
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
            help: qsTr("Installed version %1").arg(pane.updates.version)
            Ink { Layout.preferredWidth: 380; text: pane.updates.channel }
        }
        Divider {}
        SettingRow {
            label: qsTr("Check automatically")
            help: qsTr("Check GitHub daily without sending mail or account details.")
            SettingSwitch {
                objectName: "automaticUpdates"
                Accessible.name: parent.label
                checked: pane.updates.automatic
                onToggled: pane.updates.setAutomatic(checked)
            }
        }
        SettingRow {
            visible: !!pane.updates.installer
            label: qsTr("Download and install on quit")
            help: qsTr("Requires automatic checks.")
            SettingSwitch {
                Accessible.name: parent.label
                enabled: pane.updates.automatic
                checked: pane.updates.installer?.downloads ?? false
                onToggled: pane.updates.installer.downloads = checked
            }
        }
        Divider {}
        SettingRow {
            label: pane.updates.installer ? qsTr("Software updates") : pane.updates.summary
            help: pane.updates.result.source === "pacman"
                ? qsTr("With the Plunder repository enabled, run sudo pacman -Syu. Otherwise use the release download.")
                : pane.updates.installer ? qsTr("Sparkle verifies updates before installation.")
                : pane.updates.result.checked ? qsTr("Last checked %1").arg(new Date(pane.updates.result.checked * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat)) : ""
            ColumnLayout {
                Layout.preferredWidth: 380
                Tool {
                    id: check
                    objectName: "checkUpdates"
                    onActiveFocusChanged: if (activeFocus) Qt.callLater(pane.revealCheck)
                    text: qsTr("Check for updates")
                    framed: true
                    enabled: pane.updates.installer?.ready ?? true
                    onClicked: if (!pane.updates.busy) pane.updates.check(true)
                }
                Tool {
                    visible: !!pane.updates.result.available
                    text: qsTr("View release notes")
                    onClicked: Qt.openUrlExternally(pane.updates.result.releaseUrl)
                }
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Share anonymous usage data")
            help: qsTr("The preview does not collect usage data.")
            SettingSwitch { Accessible.name: parent.label; enabled: false }
        }
    }
}
