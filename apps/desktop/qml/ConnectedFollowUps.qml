import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Item {
    id: pane
    required property var service
    readonly property var accounts: service?.accounts ?? []
    property string owner: ""
    readonly property var row: accounts.find(a => a.account === owner) ?? accounts[0]
    readonly property var rule: row?.automation
    readonly property bool active: !!rule?.enabled
    readonly property bool ready: !!rule && !service.busy
    onVisibleChanged: {
        if (visible) {
            scroll.contentItem.contentY = 0
            account.forceActiveFocus(Qt.TabFocusReason)
        } else {
            review.close()
            feedback.reset()
        }
    }
    function save(enabled, time, cancel) {
        if (!ready) return
        service.manage(row.account, {action: "automatic-follow-ups", generation: row.generation,
            scope: rule.scope, enabled, time, cancel})
    }
    Connections {
        target: pane.service
        function onMailReady(action, name, arg, result, error) {
            if (action !== "manage" || !["automatic-follow-ups", "follow-up-commands"].includes(arg) || !pane.visible) return
            feedback.post(error ? qsTr("Couldn’t update Follow-ups for %1. Try again.").arg(name)
                                : qsTr("Follow-ups updated for %1").arg(name), !!error)
        }
    }
    ScrollView {
        id: scroll
        anchors.fill: parent
        clip: true
        contentWidth: availableWidth
        ColumnLayout {
            x: 24
            width: scroll.availableWidth - 48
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
                Select {
                    id: account
                    objectName: "automaticAccount"
                    Layout.preferredWidth: 164
                    Accessible.name: qsTr("Follow-ups account")
                    model: pane.accounts.map(a => a.account)
                    currentIndex: pane.accounts.findIndex(a => a.account === pane.row?.account)
                    onActivated: index => pane.owner = pane.accounts[index].account
                    KeyNavigation.tab: master
                }
            }
            Divider {}
            Ink { styleName: "heading"; Layout.topMargin: 16; text: qsTr("Reminders") }
            SettingRow {
                label: qsTr("Remind me after sending")
                help: !pane.row?.sendSetup ? qsTr("Tracking starts when you send from a sending-enabled Plunder test build.")
                    : !pane.row?.sender ? qsTr("Set up sending in Accounts to start tracking future mail.")
                    : qsTr("Track future mail sent through Plunder in this account.")
                RowLayout {
                    Layout.fillWidth: false
                    Layout.preferredWidth: 380
                    SettingSwitch {
                        id: master
                        Layout.preferredWidth: 44
                        objectName: "automaticEnabled"
                        Accessible.name: parent.parent.label
                        Accessible.description: parent.parent.help
                        enabled: pane.ready && (pane.active || pane.row.status === "connected")
                        checked: pane.active
                        onToggled: {
                            checked = Qt.binding(() => pane.active)
                            review.begin()
                        }
                    }
                    Item { Layout.fillWidth: true }
                }
            }
            Divider {}
            SettingRow {
                label: qsTr("Default time")
                help: qsTr("The day after sending, in local time.")
                Select {
                    objectName: "automaticTime"
                    Layout.preferredWidth: 380
                    Accessible.name: parent.label
                    enabled: pane.active && pane.ready
                    model: Array.from({length: 48}, (_, i) => Qt.formatTime(new Date(2026, 11, 28, 0, i * 30), "h:mm AP"))
                    popup.height: 232
                    readonly property string value: pane.rule?.time ?? "09:00"
                    currentIndex: Number(value.slice(0, 2)) * 2 + Number(value.slice(3)) / 30
                    onActivated: index => pane.save(true, Qt.formatTime(new Date(2026, 11, 28, 0, index * 30), "HH:mm"), pane.rule.cancel)
                }
            }
            Divider {}
            SettingRow {
                label: qsTr("Cancel when recipients reply")
                help: qsTr("Keep the reminder until everyone in To and Cc replies. Changes apply to future sends.")
                SettingSwitch {
                    objectName: "automaticCancel"
                    Accessible.name: parent.label
                    Accessible.description: parent.help
                    enabled: pane.active && pane.ready
                    checked: pane.rule?.cancel ?? true
                    onToggled: {
                        pane.save(true, pane.rule.time, checked)
                        checked = Qt.binding(() => pane.rule?.cancel ?? true)
                    }
                }
            }
            SettingRow {
                label: qsTr("Tracking commands")
                help: qsTr("Show label and reminder shortcuts in Follow up. Review each change before applying it.")
                SettingSwitch {
                    objectName: "trackingCommands"
                    Accessible.name: parent.label
                    Accessible.description: parent.help
                    enabled: pane.ready && pane.row?.status === "connected" && !!pane.row?.reminderScope
                    checked: !!pane.row?.followUpCommands?.length
                    onToggled: {
                        const enable = checked
                        checked = Qt.binding(() => !!pane.row?.followUpCommands?.length)
                        pane.service.manage(pane.row.account, {action: "follow-up-commands", generation: pane.row.generation,
                            scope: pane.row.reminderScope, enabled: enable})
                    }
                }
            }
            Divider { Layout.topMargin: 12 }
            Ink { styleName: "heading"; Layout.topMargin: 16; text: qsTr("Access") }
            Ink {
                Layout.fillWidth: true
                Layout.topMargin: 8
                Layout.bottomMargin: 16
                wrapMode: Text.Wrap
                muted: true
                text: pane.active ? qsTr("Follow-ups can use sent headers and matching replies. Reminders stay on this computer.")
                                  : qsTr("Automatic tracking is off. You can still set a reminder from a message’s More menu.")
            }
        }
    }
    FeedbackToast {
        id: feedback
        undoName: "dismissAutomationFeedback"
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: 16
        width: Math.min(implicitWidth, parent.width - 32)
    }
    Sheet {
        id: review
        objectName: "automaticReview"
        property var target
        function begin() {
            target = pane.row
            open()
        }
        onOpened: cancelButton.forceActiveFocus(Qt.TabFocusReason)
        contentItem: ColumnLayout {
            spacing: 16
            Ink {
                styleName: "heading"
                text: pane.active ? qsTr("Turn off automatic reminders?") : qsTr("Enable automatic reminders?")
            }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: pane.active ? qsTr("Remove automatic reminders for %1 and stop tracking replies? Manual reminders stay in place.").arg(review.target?.account ?? "")
                    : qsTr("Allow Follow-ups to use the subject, date and To and Cc addresses of future messages sent through %1, match replies and save reminders locally. Message bodies and Bcc addresses stay private.").arg(review.target?.account ?? "")
            }
            RowLayout {
                Item { Layout.fillWidth: true }
                Tool { id: cancelButton; text: qsTr("Cancel"); framed: true; onClicked: review.close() }
                Tool {
                    objectName: "automaticConfirm"
                    text: pane.active ? qsTr("Turn off and remove") : qsTr("Enable reminders")
                    primary: !pane.active
                    framed: pane.active
                    enabled: pane.ready && review.target?.account === pane.row.account &&
                        review.target?.generation === pane.row.generation && review.target?.automation.scope === pane.rule.scope &&
                        review.target.automation.enabled === pane.active
                    onClicked: {
                        review.close()
                        pane.save(!pane.active, pane.rule.time, pane.rule.cancel)
                    }
                }
            }
        }
    }
}
