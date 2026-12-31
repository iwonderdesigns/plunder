import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var profiles
    readonly property var targets: (profiles?.names ?? []).filter(name => name !== pane.profiles?.current)
    readonly property var rule: profiles?.schedule ?? ({})
    function loadRule() {
        destination.currentIndex = Math.max(0, targets.indexOf(rule.target))
        clock.text = rule.time ?? "09:00"
    }
    function saveRule(clear) {
        const ok = profiles.setSchedule(clear ? "" : destination.currentText, clear ? "" : clock.text)
        if (ok) loadRule()
        feedback.post(ok ? (clear ? qsTr("Schedule removed") : qsTr("Schedule saved"))
                         : qsTr("Couldn’t save the schedule. Check the profile and time."), !ok)
    }
    FeedbackToast {
        id: feedback
        parent: pane
        undoName: "dismissProfileFeedback"
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: 16
        width: Math.min(implicitWidth, parent.width - 32)
    }
    clip: true
    contentWidth: availableWidth
    onVisibleChanged: if (visible && profiles) {
        profiles.refresh()
        feedback.reset()
        loadRule()
        key.clear()
        key.forceActiveFocus(Qt.TabFocusReason)
    }
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 8
        Repeater {
            model: pane.profiles?.names ?? []
            SettingRow {
                id: row
                required property string modelData
                label: modelData === "default" ? qsTr("Default") : modelData
                Ink { visible: pane.profiles?.current === row.modelData; muted: true; text: qsTr("Active") }
                Tool {
                    visible: pane.profiles?.current !== row.modelData
                    objectName: "switch-" + row.modelData
                    text: qsTr("Switch")
                    Accessible.name: qsTr("Switch to %1").arg(row.label)
                    framed: true
                    onClicked: {
                        const opened = pane.profiles.openProfile(row.modelData)
                        feedback.post(opened ? qsTr("Opening %1 in a separate window.").arg(row.label)
                                             : qsTr("Couldn’t open the profile."), !opened)
                    }
                }
            }
        }
        Divider {}
        Ink { styleName: "heading"; text: qsTr("Add profile"); Layout.topMargin: 12 }
        Ink {
            text: qsTr("Each profile has separate accounts, drafts and notifications. Switching leaves this window and its pending work open.")
            muted: true
            Layout.fillWidth: true
            wrapMode: Text.Wrap
        }
        SettingRow {
            label: qsTr("Profile name")
            help: qsTr("Start with a lowercase letter. Use up to 24 lowercase letters, numbers or hyphens.")
            Field {
                id: key
                objectName: "profileName"
                Accessible.name: parent.label
                Layout.preferredWidth: Math.min(380, parent.width * (parent.stacked ? 1 : 0.48))
                maximumLength: 24
                onAccepted: if (create.enabled) create.clicked()
            }
        }
        Tool {
            id: create
            objectName: "addProfile"
            primary: true
            text: qsTr("Add profile")
            glyph: "plus"
            enabled: /^[a-z][a-z0-9-]{0,23}$/.test(key.text) && !pane.profiles?.names.includes(key.text)
            onClicked: {
                if (pane.profiles.create(key.text)) {
                    feedback.post(qsTr("Profile added. Choose Switch to open it."), false)
                    key.clear()
                } else feedback.post(qsTr("Couldn’t create this profile. Try a shorter name or check folder permissions."), true)
            }
        }
        Divider { visible: schedule.visible }
        ColumnLayout {
            id: schedule
            visible: !!pane.targets.length || !!pane.rule.target
            Layout.fillWidth: true
            spacing: 8
            Ink { styleName: "heading"; text: qsTr("Daily switch") }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                muted: true
                text: pane.rule.target
                    ? qsTr("Open %1 at %2 local time. Next date %3.").arg(pane.rule.target).arg(pane.rule.time).arg(pane.rule.next)
                    : qsTr("Open another profile when this window is visible and unlocked. Editing delays the switch.")
            }
            SettingRow {
                label: qsTr("Open profile")
                Select {
                    id: destination
                    objectName: "profileDestination"
                    Accessible.name: parent.label
                    model: pane.targets
                }
            }
            SettingRow {
                label: qsTr("Local time")
                Field {
                    id: clock
                    objectName: "profileClock"
                    Accessible.name: parent.label
                    placeholderText: "HH:mm"
                    maximumLength: 5
                    Layout.preferredWidth: 200
                }
            }
            RowLayout {
                Tool {
                    objectName: "saveSchedule"
                    text: qsTr("Save schedule")
                    primary: true
                    enabled: !!destination.currentText && /^([01][0-9]|2[0-3]):[0-5][0-9]$/.test(clock.text)
                    onClicked: pane.saveRule(false)
                }
                Tool {
                    objectName: "clearSchedule"
                    visible: !!pane.rule.target
                    text: qsTr("Remove")
                    framed: true
                    onClicked: pane.saveRule(true)
                }
            }
        }
    }
}
