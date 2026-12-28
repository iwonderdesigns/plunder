import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Popup {
    id: pop
    objectName: pop.rescheduling ? "" : "reminderPopover"
    required property string contact
    signal schedule(double time, bool cancel)
    property bool rescheduling: false
    property var options: ({})
    readonly property string defaultTime: options.time ?? "09:00"
    readonly property int hour: Number(defaultTime.slice(0, 2))
    readonly property int minute: Number(defaultTime.slice(3))
    property bool custom: false
    // All times are on the fictional Work mailbox clock, independent of host TZ.
    readonly property double now: Date.UTC(2026, 11, 28, 10, 45)
    readonly property double selected: Date.UTC(2026, 11 + month.currentIndex, day.currentIndex + 1,
                                                 Number(clock.text.slice(0, 2)), Number(clock.text.slice(3)))
    width: 320
    margins: 8
    padding: 9
    x: parent ? parent.width - width : 0
    y: parent ? parent.height + 9 : 0
    focus: true
    modal: true
    dim: false
    background: Raised {}
    onAboutToShow: {
        custom = false
        cancel.checked = options.cancel ?? true
        month.currentIndex = 0
        day.currentIndex = 28
        clock.text = defaultTime
    }
    onOpened: tomorrow.forceActiveFocus()
    onAboutToHide: {
        month.popup.close()
        day.popup.close()
    }

    component Preset: Tool {
        id: preset
        property string at: ""
        Layout.fillWidth: true
        Keys.onReturnPressed: click()
        onHoveredChanged: if (hovered) forceActiveFocus()
        background: MenuHighlight { on: preset.activeFocus }
        contentItem: RowLayout {
            spacing: 12
            Glyph { visible: !!name; name: preset.glyph; size: 18; ink: theme.colors["text-muted"] }
            Ink { Layout.fillWidth: true; text: preset.text }
            Ink { styleName: "small"; muted: true; text: preset.at }
        }
    }
    contentItem: ColumnLayout {
        spacing: 0
        Ink {
            Layout.margins: 6
            Layout.leftMargin: 12
            styleName: "heading"
            text: qsTr("Remind me")
        }
        Preset {
            visible: !pop.custom
            text: qsTr("Later today")
            at: qsTr("3:00 PM")
            KeyNavigation.down: tomorrow
            onClicked: pop.schedule(Date.UTC(2026, 11, 28, 15), cancel.checked)
        }
        Preset {
            id: tomorrow
            objectName: pop.rescheduling ? "" : "remindTomorrow"
            visible: !pop.custom
            text: qsTr("Tomorrow")
            at: Qt.formatTime(new Date(2026, 11, 29, pop.hour, pop.minute), "h:mm AP")
            KeyNavigation.down: monday
            onClicked: pop.schedule(Date.UTC(2026, 11, 29, pop.hour, pop.minute), cancel.checked)
        }
        Preset {
            id: monday
            visible: !pop.custom
            text: qsTr("Next Monday")
            at: qsTr("Jan 4")
            KeyNavigation.down: choose
            onClicked: pop.schedule(Date.UTC(2027, 0, 4, pop.hour, pop.minute), cancel.checked)
        }
        Divider { visible: !pop.custom; Layout.topMargin: 8; Layout.bottomMargin: 8 }
        Preset {
            id: choose
            objectName: pop.rescheduling ? "" : "chooseReminder"
            visible: !pop.custom
            text: qsTr("Choose date and time…")
            glyph: "calendar"
            KeyNavigation.down: cancel
            onClicked: {
                pop.custom = true
                month.forceActiveFocus()
            }
        }
        ColumnLayout {
            visible: pop.custom
            Layout.margins: 8
            spacing: 8
            RowLayout {
                spacing: 8
                Select {
                    id: month
                    Layout.preferredWidth: 124
                    Accessible.name: qsTr("Month and year")
                    model: Array.from({length: 24}, (_, i) => Qt.formatDate(new Date(2026, 11 + i, 1), "MMM yyyy"))
                    popup.height: 196
                }
                Select {
                    id: day
                    objectName: pop.rescheduling ? "" : "reminderDay"
                    Layout.preferredWidth: 76
                    Accessible.name: qsTr("Day")
                    model: Array.from({length: new Date(2026, 12 + month.currentIndex, 0).getDate()}, (_, i) => String(i + 1))
                    popup.height: 196
                }
                Field {
                    id: clock
                    objectName: pop.rescheduling ? "" : "reminderTime"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 70
                    Accessible.name: qsTr("Time in 24-hour format")
                    placeholderText: "HH:mm"
                    validator: RegularExpressionValidator { regularExpression: /([01]\d|2[0-3]):[0-5]\d/ }
                    onAccepted: if (save.enabled) save.click()
                }
            }
            Ink {
                text: qsTr("Choose a future time (24-hour clock)")
                muted: true
                styleName: "small"
            }
        }
        Divider { visible: !pop.rescheduling; Layout.topMargin: 8; Layout.bottomMargin: 8 }
        Tool {
            id: cancel
            visible: !pop.rescheduling
            objectName: pop.rescheduling ? "" : "cancelOnReply"
            Layout.fillWidth: true
            checkable: true
            Accessible.role: Accessible.CheckBox
            text: qsTr("Cancel if %1 replies").arg(pop.contact)
            contentItem: RowLayout {
                spacing: 12
                Rectangle {
                    implicitWidth: 18
                    implicitHeight: 18
                    radius: theme.assets.sizes["radius-sm"]
                    color: theme.colors[cancel.checked ? "accent-fill" : "surface-window"]
                    border.color: theme.colors[cancel.checked ? "accent-fill" : "control-border"]
                    Glyph {
                        anchors.centerIn: parent
                        visible: cancel.checked
                        name: "check"
                        size: 14
                        ink: theme.colors["accent-on-fill"]
                    }
                }
                Ink { Layout.fillWidth: true; text: cancel.text }
            }
        }
        RowLayout {
            visible: pop.custom
            Layout.margins: 8
            Tool {
                text: qsTr("Back")
                onClicked: { pop.custom = false; choose.forceActiveFocus() }
            }
            Item { Layout.fillWidth: true }
            Tool {
                id: save
                objectName: pop.rescheduling ? "" : "saveReminder"
                text: qsTr("Set reminder")
                primary: true
                enabled: clock.acceptableInput && day.currentIndex >= 0 && pop.selected > pop.now
                onClicked: pop.schedule(pop.selected, cancel.checked)
            }
        }
    }
}
