import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var app
    readonly property var prefs: app.pluginPrefs
    readonly property var options: prefs?.options ?? ({})
    readonly property bool granted: !!prefs?.enabled
    readonly property var selected: app.accounts.find(a => a.accountId === app.pluginAccount)
    readonly property bool available: !!prefs && !app.configuring
    clip: true
    contentWidth: availableWidth
    onVisibleChanged: {
        if (visible) {
            contentItem.contentY = 0
            master.forceActiveFocus(Qt.TabFocusReason)
        } else review.close()
    }
    onPrefsChanged: if (review.visible) review.close()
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
    component Option: SettingSwitch {
        required property string key
        objectName: "plugin-" + key
        Accessible.name: parent.label
        Accessible.description: parent.help
        enabled: pane.available && pane.granted
        checked: !!pane.options[key]
        onToggled: {
            pane.app.configurePlugin(pane.prefs.version, key, checked)
            checked = Qt.binding(() => !!pane.options[key])
        }
        onActiveFocusChanged: if (activeFocus) pane.reveal(this)
    }
    component Access: SettingRow {
        Layout.minimumHeight: 39
        RowLayout {
            Layout.preferredWidth: 380
            Layout.fillWidth: false
            spacing: 12
            AccountMark {
                visible: pane.granted
                name: pane.selected?.name ?? qsTr("Work")
                hue: pane.selected?.hue ?? "blue"
            }
            Ink { visible: !pane.granted; muted: true; text: qsTr("No access") }
            Item { Layout.fillWidth: true }
        }
    }
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: 16
            Layout.bottomMargin: 16
            spacing: 12
            Glyph { name: "clock"; size: 28 }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Ink { styleName: "heading"; text: qsTr("Follow-ups") }
                Ink { styleName: "small"; muted: true; text: qsTr("Bundled · 1.0.0") }
            }
            Item { Layout.fillWidth: true }
            Select {
                objectName: "pluginAccount"
                Layout.preferredWidth: 164
                Accessible.name: qsTr("Follow-ups account")
                enabled: !pane.app.configuring
                model: pane.app.accounts.map(a => a.name)
                currentIndex: pane.app.accounts.findIndex(a => a.accountId === pane.app.pluginAccount)
                onActivated: index => pane.app.pluginAccount = pane.app.accounts[index].accountId
            }
            Ink { text: qsTr("Enabled") }
            SettingSwitch {
                id: master
                objectName: "pluginEnabled"
                Layout.preferredWidth: 44
                Accessible.name: qsTr("Enable Follow-ups")
                enabled: pane.available
                checked: pane.granted
                onToggled: {
                    checked = Qt.binding(() => pane.granted)
                    review.begin(false)
                }
                onActiveFocusChanged: if (activeFocus) pane.reveal(this)
            }
        }
        Divider {}
        Ink {
            Layout.fillWidth: true
            Layout.topMargin: 8
            wrapMode: Text.Wrap
            visible: !pane.prefs || pane.app.pluginFailed || !!pane.prefs?.paused || !pane.granted
            text: !pane.prefs ? qsTr("Reconnect or restart Plunder to manage Follow-ups.")
                : pane.app.pluginFailed ? qsTr("Couldn’t save this change. Check the current settings and try again.")
                : pane.prefs.paused ? qsTr("Follow-ups paused after repeated failures.")
                : qsTr("Enable Follow-ups to configure reminders for %1.").arg(pane.selected?.name ?? "")
        }
        Tool {
            visible: !!pane.prefs?.paused
            text: qsTr("Retry Follow-ups")
            framed: true
            onClicked: pane.app.configurePlugin(pane.prefs.version, "enabled", true)
        }
        Heading { text: qsTr("Reminders") }
        SettingRow {
            label: qsTr("Default time")
            Select {
                id: time
                objectName: "pluginTime"
                Layout.preferredWidth: 380
                Accessible.name: parent.label
                enabled: pane.available && pane.granted
                model: Array.from({length: 48}, (_, i) => Qt.formatTime(new Date(2026, 11, 28, 0, i * 30), "h:mm AP"))
                popup.height: 232
                readonly property string value: pane.options.time ?? "09:00"
                currentIndex: Number(value.slice(0, 2)) * 2 + Number(value.slice(3)) / 30
                onActivated: index => {
                    const next = Qt.formatTime(new Date(2026, 11, 28, 0, index * 30), "HH:mm")
                    pane.app.configurePlugin(pane.prefs.version, "time", next)
                }
                onActiveFocusChanged: if (activeFocus) pane.reveal(this)
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Cancel when the sender replies")
            Option { key: "cancel" }
        }
        Divider {}
        SettingRow {
            label: qsTr("Remind me after sending")
            help: qsTr("The sample app doesn’t send mail.")
            Option { key: "automatic" }
        }
        Divider { Layout.topMargin: 12 }
        Heading { text: qsTr("Interface") }
        SettingRow {
            label: qsTr("Show message action")
            Option { key: "action" }
        }
        Divider {}
        SettingRow {
            label: qsTr("Show sidebar section")
            Option { key: "sidebar" }
        }
        Divider { Layout.topMargin: 12 }
        Heading { text: qsTr("Access") }
        Access { label: qsTr("Read message headers") }
        Divider {}
        Access { label: qsTr("See when mail is received") }
        Divider {}
        Access { label: qsTr("Store reminders on this computer") }
        Divider {}
        RowLayout {
            Layout.topMargin: 10
            Layout.bottomMargin: 16
            spacing: 8
            Tool {
                objectName: "pluginAccess"
                text: qsTr("Manage access…")
                framed: true
                enabled: pane.available
                onClicked: review.begin(false)
                onActiveFocusChanged: if (activeFocus) pane.reveal(this)
            }
            Tool {
                objectName: "pluginRemove"
                text: qsTr("Remove stored reminders…")
                framed: true
                ink: theme.colors["status-danger"]
                enabled: pane.available && pane.granted
                onClicked: review.begin(true)
                onActiveFocusChanged: if (activeFocus) pane.reveal(this)
            }
        }
    }
    Sheet {
        id: review
        objectName: "pluginReview"
        property bool clearing: false
        property double version: 0
        function begin(clear) {
            clearing = clear
            version = pane.prefs.version
            open()
        }
        onOpened: cancel.forceActiveFocus(Qt.TabFocusReason)
        contentItem: ColumnLayout {
            spacing: 16
            Ink {
                styleName: "heading"
                text: review.clearing ? qsTr("Remove stored reminders?")
                    : pane.granted ? qsTr("Disable Follow-ups?") : qsTr("Enable Follow-ups?")
            }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: review.clearing ? qsTr("Delete all queued and saved Follow-ups reminders for %1? Access and settings will stay in place.").arg(pane.selected?.name ?? "")
                    : pane.granted ? qsTr("Revoke access to %1 and delete all queued and saved reminders? You can hide the sidebar instead to keep them.").arg(pane.selected?.name ?? "")
                    : qsTr("Allow Follow-ups to read message headers, receive new mail events and store reminders on this computer for %1. The plugin can’t read message bodies.").arg(pane.selected?.name ?? "")
            }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                muted: true
                text: pane.granted ? qsTr("Deletion can’t be undone.") : qsTr("Other accounts keep their current settings.")
            }
            RowLayout {
                Item { Layout.fillWidth: true }
                Tool {
                    id: cancel
                    objectName: "pluginCancel"
                    text: qsTr("Cancel")
                    framed: true
                    onClicked: review.close()
                }
                Tool {
                    objectName: "pluginConfirm"
                    text: review.clearing ? qsTr("Remove reminders") : pane.granted ? qsTr("Disable and delete") : qsTr("Enable Follow-ups")
                    primary: !pane.granted
                    framed: pane.granted
                    ink: theme.colors[pane.granted ? "status-danger" : "accent-on-fill"]
                    onClicked: {
                        review.close()
                        pane.app.configurePlugin(review.version, review.clearing ? "clear" : "enabled", review.clearing || !pane.granted)
                    }
                }
            }
        }
    }
}
