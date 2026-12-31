import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

FocusScope {
    id: pane
    required property var app
    readonly property var mail: app.reminderMail
    readonly property var row: app.reminder
    readonly property string version: row?.version ?? ""
    readonly property string filter: field.text.trim().toLowerCase()
    readonly property bool popupOpen: picker.visible || field.activeFocus
    readonly property bool searching: field.activeFocus
    readonly property bool shown: app.agendaMatches.length > 0
    readonly property string title: app.agendaViews.find(v => v.key === app.agendaView)?.name ?? ""
    readonly property bool today: app.agendaView === "today"
    readonly property int timeWidth: Math.round((width - 48) * 0.237)
    readonly property int accountWidth: Math.round((width - 48) * 0.262)
    readonly property int checkWidth: Math.round((width - 48) * 0.122)
    // Use the sample wall clock even when the desktop has a different timezone.
    function due(row) {
        if (!row) return ""
        const d = new Date(row.time)
        const time = Qt.formatTime(new Date(2026, 0, 1, d.getUTCHours(), d.getUTCMinutes()), "h:mm AP")
        return today ? time : Qt.formatDate(new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()), "MMM d, yyyy") + " · " + time
    }

    component ReminderRow: Rectangle {
        id: entry
        required property var item
        readonly property var header: pane.app.reminderHeader(item)
        readonly property bool selected: !!item && pane.version === item.version
        activeFocusOnTab: true
        Accessible.role: Accessible.ListItem
        Accessible.name: [header?.account, header?.sender, header?.subject, pane.due(item)].join(" ")
        Accessible.selected: selected
        Accessible.onPressAction: choose()
        function choose() {
            if (item) pane.app.reminderToken = item.version
        }
        Keys.onSpacePressed: choose()
        Keys.onReturnPressed: choose()
        border.width: activeFocus ? 2 : 0
        border.color: theme.colors["focus"]
        MouseArea {
            anchors.fill: parent
            onClicked: { entry.choose(); entry.forceActiveFocus(Qt.MouseFocusReason) }
        }
        Layout.fillWidth: true
        implicitHeight: Math.max(58, cells.implicitHeight + 20)
        color: selected ? theme.colors["selection-quiet"] : "transparent"
        RowLayout {
            id: cells
            width: parent.width
            anchors.verticalCenter: parent.verticalCenter
            spacing: 0
            Item {
                Layout.preferredWidth: pane.checkWidth
                implicitHeight: 36
                Tool {
                    objectName: "agendaCheck"
                    anchors.left: parent.left
                    anchors.leftMargin: 3
                    width: 36
                    enabled: !entry.item?.done && !entry.item?.pending
                    iconOnly: true
                    Accessible.role: Accessible.CheckBox
                    Accessible.checked: !!entry.item?.done
                    text: entry.item?.done ? qsTr("Completed") : qsTr("Mark complete: %1").arg(entry.header?.subject ?? "")
                    onClicked: pane.app.reviseReminder(entry.item.version, null)
                    Rectangle {
                        anchors.centerIn: parent
                        width: 18
                        height: 18
                        radius: theme.assets.sizes["radius-sm"]
                        color: theme.colors["surface-window"]
                        border.color: theme.colors["control-border"]
                        Glyph { visible: !!entry.item?.done; anchors.centerIn: parent; name: "check"; size: 14 }
                    }
                }
            }
            Ink {
                objectName: "agendaTime"
                Layout.preferredWidth: pane.timeWidth
                leftPadding: 12
                rightPadding: 8
                text: pane.due(entry.item)
                styleName: "key"
                font.weight: Font.Normal
                wrapMode: Text.WordWrap
                muted: true
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.leftMargin: 12
                spacing: 0
                Ink { Layout.fillWidth: true; styleName: "ui-strong"; text: entry.header?.sender ?? "" }
                Ink { Layout.fillWidth: true; muted: true; styleName: "small"; text: entry.header?.subject ?? "" }
            }
            AccountMark {
                Layout.fillWidth: false
                Layout.preferredWidth: pane.accountWidth - 12
                Layout.maximumWidth: pane.accountWidth - 12
                Layout.leftMargin: 12
                name: entry.header?.account ?? ""
                hue: pane.app.accounts.find(a => a.accountId === entry.item?.account)?.hue ?? "gray"
            }
        }
    }

    function search() { field.forceActiveFocus(); field.selectAll() }
    function reveal() {
        if (shown) open.forceActiveFocus(Qt.OtherFocusReason)
        else empty.forceActiveFocus()
    }
    function clearFilter() { field.clear(); reveal() }
    function complete() { app.reviseReminder(version, null) }
    onVersionChanged: if (picker.visible) picker.close()
    onShownChanged: if (visible && activeFocus && !field.activeFocus) Qt.callLater(() => { if (visible && !field.activeFocus) reveal() })
    onVisibleChanged: if (!visible) picker.close()
    Connections {
        target: pane.app
        function onAgendaViewChanged() { field.clear(); scroll.contentY = 0 }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 55 - pane.app.headerShift
            Layout.bottomMargin: pane.app.headerShift
            Layout.leftMargin: 16 + pane.app.leadingInset
            Layout.rightMargin: 16 + pane.app.trailingInset
            spacing: 4
            SidebarToggle {
                app: pane.app
                objectName: "agendaDrawer"
                visible: !pane.app.wide
            }
            Tool {
                visible: pane.app.unified
                iconOnly: true
                action: pane.app.commands.compose
                glyph: "square-pen"
            }
            Glyph { name: "clock" }
            Ink {
                Layout.leftMargin: 8
                Layout.fillWidth: true
                styleName: "heading"
                text: qsTr("Follow-ups")
            }
            Ink {
                visible: pane.app.unified && !pane.app.sidebarShown
                text: qsTr("Sample")
                styleName: "small"
                muted: true
            }
            Field {
                id: field
                objectName: "agendaSearch"
                Layout.preferredWidth: 240
                Accessible.name: qsTr("Search reminders in %1").arg(pane.title)
                placeholderText: qsTr("Search")
                glyph: "search"
                Keys.onEscapePressed: pane.clearFilter()
                onAccepted: pane.reveal()
            }
            Tool {
                objectName: "agendaPreferences"
                visible: !!pane.app.pluginPrefs
                iconOnly: true
                glyph: "settings"
                text: qsTr("Follow-ups preferences")
                onClicked: pane.app.followUpPreferences()
            }
        }
        Divider { Layout.bottomMargin: pane.app.tabSpace }
        Flickable {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: width
            contentHeight: article.implicitHeight + 48
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            ColumnLayout {
                id: article
                x: 24
                y: 24
                width: scroll.width - 48
                spacing: 0
                Ink { styleName: "title"; text: pane.title }
                Ink {
                    visible: pane.today
                    styleName: "small"
                    muted: true
                    text: Qt.formatDate(new Date(2026, 11, 28), "dddd, MMMM d")
                }
                EmptyState {
                    id: empty
                    visible: !pane.shown
                    Layout.fillWidth: true
                    Layout.topMargin: Math.max(24, (scroll.height - 240) / 2)
                    glyph: "clock"
                    title: pane.filter ? qsTr("No matching reminders.") : qsTr("No reminders in %1.").arg(pane.title)
                    actionText: pane.filter ? qsTr("Clear search") : qsTr("Return to mail")
                    onAction: pane.app.back()
                }
                ColumnLayout {
                    visible: pane.shown
                    Layout.fillWidth: true
                    Layout.topMargin: 16
                    spacing: 0
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 36
                        spacing: 0
                        Item { Layout.preferredWidth: pane.checkWidth }
                        Ink { leftPadding: 12; Layout.preferredWidth: pane.timeWidth; muted: true; styleName: "small"; text: qsTr("Time") }
                        Ink { leftPadding: 12; Layout.fillWidth: true; muted: true; styleName: "small"; text: qsTr("Conversation") }
                        Ink { leftPadding: 12; Layout.preferredWidth: pane.accountWidth; muted: true; styleName: "small"; text: qsTr("Account") }
                    }
                    Divider {}
                    ReminderRow { item: pane.app.agendaMatches[0] ?? null }
                    ColumnLayout {
                        objectName: "agendaAdditionalRows"
                        readonly property int count: pane.app.agendaMatches.length
                        visible: count > 1
                        Layout.fillWidth: true
                        spacing: 0
                        Repeater {
                            model: pane.app.agendaMatches.slice(1)
                            ReminderRow {
                                required property var modelData
                                item: modelData
                            }
                        }
                    }
                    Divider {}
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: 32
                        Ink { Layout.fillWidth: true; styleName: "heading"; text: pane.mail?.subject ?? "" }
                        Tool {
                            id: open
                            objectName: "agendaOpen"
                            glyph: "external-link"
                            glyphSize: 18
                            framed: true
                            text: qsTr("Open conversation")
                            onClicked: pane.app.openReminderMail()
                            Keys.onReturnPressed: click()
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: 14
                        spacing: 12
                        Avatar { Layout.alignment: Qt.AlignTop; name: pane.mail?.sender ?? "" }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            Ink { styleName: "ui-strong"; text: pane.mail?.sender ?? "" }
                            Ink { Layout.fillWidth: true; wrapMode: Text.Wrap; maximumLineCount: 3; text: pane.mail?.preview ?? "" }
                            Ink {
                                Layout.fillWidth: true
                                wrapMode: Text.Wrap
                                muted: true
                                styleName: "small"
                                text: qsTr("Preview shown by Plunder. Follow-ups can’t read message text.")
                            }
                        }
                    }
                    RowLayout {
                        Layout.topMargin: 14
                        spacing: 8
                        enabled: !pane.row?.pending
                        Tool {
                            visible: !pane.row?.done
                            objectName: "agendaComplete"
                            primary: true
                            glyph: "check"
                            glyphSize: 18
                            text: qsTr("Mark complete")
                            onClicked: pane.complete()
                            onActiveFocusChanged: if (activeFocus) scroll.contentY = Math.max(0, scroll.contentHeight - scroll.height)
                        }
                        Tool {
                            objectName: "agendaReschedule"
                            framed: true
                            opensMenu: true
                            text: qsTr("Reschedule")
                            onClicked: picker.open()
                            onActiveFocusChanged: if (activeFocus) scroll.contentY = Math.max(0, scroll.contentHeight - scroll.height)
                            ReminderPopover {
                                id: picker
                                objectName: "agendaPicker"
                                contact: ""
                                rescheduling: true
                                options: pane.app.followUpAccounts?.[pane.row?.account]?.options ?? ({})
                                onSchedule: time => {
                                    pane.app.reviseReminder(pane.version, time)
                                    close()
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
