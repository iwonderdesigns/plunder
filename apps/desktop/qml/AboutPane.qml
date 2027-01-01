import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var app
    required property var service
    readonly property var info: service.server_info ? JSON.parse(service.server_info) : null
    readonly property string desktop: Qt.application.version || info?.desktop || app.updates.version
    readonly property bool syncing: !!app.mailJob?.running || !!app.providers?.syncing
    property bool rejected: false
    readonly property string reason: service.restarting ? qsTr("Restarting the server…")
        : service.disconnected ? qsTr("The server disconnected. Reconnect to start it again.")
        : !info ? qsTr("Connecting to the server…")
        : info.blocker === "newer" ? qsTr("The server is newer. Update the desktop before restarting it.")
        : info.blocker === "special" ? qsTr("This session uses special startup options. Restart it with the same options.")
        : info.blocker ? qsTr("This server doesn’t support restart. Quit Plunder and reopen it.")
        : syncing ? qsTr("Wait for mail to finish syncing or stop sync first.")
        : app.serverWorkPending ? qsTr("Finish editing and wait for pending changes to save.")
        : ""
    clip: true
    contentWidth: availableWidth
    onVisibleChanged: if (visible) {
        contentItem.contentY = 0
        if (restart.enabled) restart.forceActiveFocus(Qt.TabFocusReason)
    }

    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Ink {
            Layout.topMargin: 16
            Layout.bottomMargin: 4
            styleName: "heading"
            text: qsTr("Plunder")
        }
        SettingRow {
            label: qsTr("Desktop version")
            Ink {
                objectName: "desktopVersion"
                Layout.preferredWidth: 380
                text: pane.desktop
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Running server version")
            help: !pane.info || pane.service.restarting ? ""
                : pane.info.differentBuild ? qsTr("The running server is a different build of the same version.")
                : pane.info.version && pane.info.version !== pane.desktop ? qsTr("The desktop and server versions differ.") : ""
            Ink {
                objectName: "serverVersion"
                Layout.preferredWidth: 380
                text: pane.service.restarting ? qsTr("Restarting…")
                    : pane.service.disconnected ? qsTr("Disconnected")
                    : !pane.info ? qsTr("Connecting…") : pane.info.version || qsTr("Unknown")
            }
        }
        Divider { Layout.topMargin: 13 }
        Ink {
            Layout.topMargin: 16
            Layout.bottomMargin: 4
            styleName: "heading"
            text: qsTr("Local mail server")
        }
        SettingRow {
            label: "plunderd"
            help: qsTr("Use the server included with this desktop. Plunder stays open.")
            ColumnLayout {
                Layout.fillWidth: false
                Layout.preferredWidth: 380
                spacing: 4
                Tool {
                    id: restart
                    objectName: "restartServer"
                    framed: true
                    text: pane.service.disconnected ? qsTr("Reconnect") : qsTr("Restart server")
                    Accessible.description: status.text
                    enabled: !pane.service.restarting && (pane.service.disconnected || !pane.reason)
                    onClicked: {
                        pane.rejected = false
                        if (pane.service.disconnected) pane.app.reconnect()
                        else if (!pane.service.restart_server()) pane.rejected = true
                    }
                }
                Ink {
                    id: status
                    objectName: "serverStatus"
                    Layout.fillWidth: true
                    styleName: "small"
                    muted: true
                    wrapMode: Text.Wrap
                    text: pane.reason || (pane.rejected || pane.info?.outcome === "busy"
                        ? qsTr("Server busy. Close other Plunder windows and try again.")
                        : pane.info?.outcome === "failed" ? qsTr("Couldn’t verify the restart. Check the installation and try again.")
                        : pane.info?.outcome === "restarted" ? qsTr("Server restarted.") : "")
                    Accessible.role: Accessible.Notification
                    Accessible.name: text
                    onTextChanged: if (visible && status.text) status.Accessible.announce(status.text)
                }
            }
        }
    }
}
