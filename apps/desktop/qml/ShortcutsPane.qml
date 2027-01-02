import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var commands
    readonly property Flickable viewport: contentItem as Flickable
    property var target: null
    property string candidate: ""
    property string error: ""
    readonly property bool recording: !!target
    readonly property var taken: recording ? commands.conflicts(target, candidate) : []
    readonly property bool blocked: taken.some(command => !commands.editable.includes(command))
    readonly property var labels: ({
        "mailbox.search": qsTr("Search mail"), "window.back": qsTr("Go back"),
        "message.archive": qsTr("Archive"), "message.star": qsTr("Star"),
        "message.reply": qsTr("Reply"), "draft.new": qsTr("New message"),
        "message.read": qsTr("Toggle read status")
    })
    function name(command) { return labels[command.commandId] ?? command.description }
    function caps(sequence) {
        const keys = commands.keyLabels(sequence)
        return Qt.platform.os === "osx" ? keys.replace(/Ctrl/g, "Command") : keys
    }
    function cancel() {
        target = null
        candidate = ""
        error = ""
    }
    function begin(command) {
        cancel()
        target = command
    }
    function apply(reassign) {
        if (!error && commands.assign(target, candidate, reassign)) cancel()
    }
    function record(event) {
        if (event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) return
        event.accepted = true
        if (event.isAutoRepeat || [Qt.Key_Shift, Qt.Key_Control, Qt.Key_Meta, Qt.Key_Alt].includes(event.key)) return
        if (event.key === Qt.Key_Escape) { cancel(); return }
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) { if (candidate) apply(false); return }
        if (event.key === Qt.Key_Backspace) {
            candidate = ""
            error = ""
            return
        }
        const ctrl = !!(event.modifiers & Qt.ControlModifier)
        const shift = !!(event.modifiers & Qt.ShiftModifier)
        const letter = event.key >= Qt.Key_A && event.key <= Qt.Key_Z
        const digit = event.key >= Qt.Key_0 && event.key <= Qt.Key_9
        const key = String.fromCharCode(event.key)
        if ((!letter && !digit && event.key !== Qt.Key_Slash) ||
                event.modifiers & (Qt.AltModifier | Qt.MetaModifier | Qt.KeypadModifier) ||
                (shift && !letter) || (ctrl && ("QWHMT".includes(key) || (shift && key === "P")))) {
            candidate = ""
            error = qsTr("Reserved or unsupported. Try a letter or number.")
            return
        }
        error = ""
        const stroke = (ctrl ? "Ctrl+" : "") + (shift ? "Shift+" : "") + key
        // Only unmodified strokes form pairs. Modified shortcuts stand alone.
        candidate = candidate.length === 1 && stroke.length === 1 ? candidate + ", " + stroke : stroke
    }
    Shortcut {
        enabled: pane.recording
        sequence: "Esc"
        onActivated: pane.cancel()
    }
    onRecordingChanged: commands.recording = recording
    onVisibleChanged: {
        cancel()
        if (visible && viewport) viewport.contentY = 0
    }
    clip: true
    contentWidth: availableWidth

    component Header: Ink {
        Layout.topMargin: 16
        Layout.bottomMargin: 4
        styleName: "heading"
    }
    component BindingRow: ColumnLayout {
        id: row
        required property var command
        readonly property bool editing: pane.target === command
        onVisibleChanged: if (!visible && editing) pane.cancel()
        readonly property string title: pane.name(command)
        readonly property bool changed: command.assigned !== command.standard
        Layout.fillWidth: true
        spacing: 0
        SettingRow {
            label: row.title
            Layout.minimumHeight: row.editing && pane.taken.length ? 42 : 41
            RowLayout {
                Layout.fillWidth: false
                Layout.preferredWidth: 380
                spacing: 8
                AbstractButton {
                    id: field
                    objectName: "binding-" + row.command.commandId
                    enabled: pane.commands.editable.includes(row.command)
                    focusPolicy: Qt.StrongFocus
                    Layout.preferredHeight: 36
                    Layout.preferredWidth: row.editing ? Math.max(170, implicitContentWidth + 24) : Math.max(44, implicitContentWidth)
                    horizontalPadding: row.editing ? 12 : 0
                    verticalPadding: 0
                    Accessible.name: row.title + " " + (row.editing ? pane.caps(pane.candidate) : pane.caps(row.command.assigned))
                    Accessible.description: !enabled ? qsTr("Reserved") : row.editing ?
                        qsTr("Press one or two keys, then Enter to apply or Escape to cancel.") : qsTr("Record shortcut")
                    onActiveFocusChanged: if (activeFocus) Qt.callLater(row.reveal)
                    onClicked: {
                        if (!row.editing) pane.begin(row.command)
                        forceActiveFocus(Qt.TabFocusReason)
                    }
                    Keys.onShortcutOverride: event => { if (row.editing) event.accepted = true }
                    Keys.onPressed: event => {
                        if (row.editing) pane.record(event)
                        else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                            event.accepted = true
                            pane.begin(row.command)
                        }
                    }
                    background: Rectangle {
                        color: field.hovered && field.enabled ? theme.colors["selection-quiet"] : "transparent"
                        radius: theme.assets.sizes["radius-md"]
                        border.width: field.visualFocus || row.editing ? 2 : 0
                        border.color: theme.colors.focus
                    }
                    contentItem: RowLayout {
                        spacing: 8
                        Ink {
                            visible: row.editing ? pane.candidate.length < 7 : !row.command.assigned
                            text: row.editing ? qsTr("Press keys") : qsTr("Unassigned")
                        }
                        Keycaps {
                            keys: pane.caps(row.editing ? pane.candidate : row.command.assigned)
                            visible: !!keys
                        }
                        Item { Layout.fillWidth: true }
                    }
                }
                Tool {
                    visible: row.editing && !!pane.candidate && !pane.taken.length
                    plain: true
                    text: qsTr("Apply")
                    onClicked: pane.apply(false)
                }
                Tool {
                    visible: row.editing
                    plain: true
                    text: qsTr("Cancel")
                    onClicked: pane.cancel()
                }
                Tool {
                    visible: row.changed && !row.editing
                    objectName: "reset-" + row.command.commandId
                    text: qsTr("Reset")
                    plain: true
                    onClicked: {
                        pane.begin(row.command)
                        pane.candidate = row.command.standard
                        pane.apply(false)
                        field.forceActiveFocus(Qt.TabFocusReason)
                    }
                }
                Ink {
                    visible: !row.editing && !!row.command.assigned && !row.command.sequence
                    muted: true
                    text: qsTr("Paused")
                }
                Item { Layout.fillWidth: true }
            }
        }
        Ink {
            visible: row.editing && !pane.taken.length
            Layout.fillWidth: true
            Layout.bottomMargin: 6
            styleName: "small"
            muted: true
            wrapMode: Text.Wrap
            text: pane.error || qsTr("Press one or two keys. Enter applies, Backspace retries and Escape cancels.")
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.topMargin: 7
            Layout.bottomMargin: 6
            visible: row.editing && pane.taken.length > 0
            onVisibleChanged: if (visible) Qt.callLater(row.reveal)
            implicitHeight: Math.max(50, notice.implicitHeight + 14)
            radius: theme.assets.sizes["radius-md"]
            color: theme.colors["surface-raised"]
            border.color: theme.colors["status-warning"]
            GridLayout {
                id: notice
                readonly property bool small: pane.availableWidth < 760 || pane.candidate.length > 5
                columns: small ? 2 : 3
                columnSpacing: 10
                rowSpacing: 2
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 8
                RowLayout {
                    Layout.columnSpan: notice.small ? 2 : 1
                    Layout.fillWidth: true
                    spacing: 4
                    Glyph { name: "triangle-alert"; Layout.rightMargin: 6; size: 18; ink: theme.colors["status-warning"] }
                    Keycaps { keys: pane.caps(pane.candidate) }
                    Ink {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        text: pane.taken.length === 1 && pane.taken[0].assigned === pane.candidate
                            ? qsTr("is already used for %1.").arg(pane.name(pane.taken[0]))
                            : qsTr("conflicts with %1.").arg(pane.taken.map(c => pane.name(c)).join(", "))
                        Accessible.role: Accessible.AlertMessage
                    }
                }
                Tool {
                    objectName: "reassign-" + row.command.commandId
                    visible: !pane.blocked
                    text: qsTr("Use for %1").arg(row.title)
                    plain: true
                    onClicked: pane.apply(true)
                }
                Tool {
                    text: qsTr("Choose another")
                    plain: true
                    onClicked: {
                        pane.begin(row.command)
                        field.forceActiveFocus(Qt.TabFocusReason)
                    }
                }
            }
        }
        // A resize can stack controls or shrink the viewport without
        // changing keyboard focus. Keep the current binding in view.
        readonly property bool tracking: editing || field.activeFocus
        onHeightChanged: if (tracking) Qt.callLater(reveal)
        onYChanged: if (tracking) Qt.callLater(reveal)
        Connections {
            target: pane
            enabled: row.tracking
            function onAvailableHeightChanged() { Qt.callLater(row.reveal) }
        }
        function reveal() {
            if (!pane.visible) return
            const scroll = pane.viewport
            const bottom = y + height + 12
            if (bottom > scroll.contentY + scroll.height) scroll.contentY = bottom - scroll.height
            if (y < scroll.contentY) scroll.contentY = y
        }
        onEditingChanged: if (!editing && visible && pane.visible) field.forceActiveFocus(Qt.TabFocusReason)
    }

    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Item { implicitHeight: 16 }
        SettingRow {
            label: qsTr("Preset")
            help: {
                switch (pane.commands.presetName) {
                case "Outlook": return pane.commands.mac
                    ? qsTr("Command+T marks read. Option+Command+T opens a tab.")
                    : qsTr("Ctrl+Q marks read. Ctrl+U marks unread. Quit from the menu.")
                case "Gmail": return qsTr("X selects a message. # moves it to Trash.")
                case "Apple Mail": return pane.commands.mac
                    ? qsTr("Shift+Command+F forwards mail. Delete moves it to Trash.")
                    : qsTr("Use Ctrl for Command. Backspace moves mail to Trash.")
                default: return ""
                }
            }
            Select {
                id: preset
                objectName: "shortcutPreset"
                Layout.preferredWidth: 380
                Accessible.name: qsTr("Preset")
                model: pane.commands.presetNames
                currentIndex: pane.commands.preset
                onActivated: index => {
                    pane.cancel()
                    if (index === pane.commands.preset) return
                    if (Object.keys(pane.commands.overrides).length) confirm.ask(index)
                    else pane.commands.restore(index)
                }
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Single-key shortcuts")
            help: qsTr("Paused while you type.")
            SettingSwitch {
                text: qsTr("Single-key shortcuts")
                objectName: "singleKeys"
                checked: pane.commands.singleKeys
                onToggled: pane.commands.toggleSingleKeys(checked)
            }
        }
        Divider { Layout.topMargin: 13 }
        Header { text: qsTr("Navigation") }
        BindingRow { command: pane.commands.search }
        Divider {}
        BindingRow { command: pane.commands.next }
        Divider {}
        BindingRow { command: pane.commands.previous }
        Divider {}
        BindingRow { command: pane.commands.back }
        Divider { Layout.topMargin: 13 }
        Header { text: qsTr("Messages") }
        BindingRow { command: pane.commands.compose }
        Divider {}
        BindingRow { command: pane.commands.reply }
        Divider {}
        BindingRow { command: pane.commands.archive }
        Divider {}
        BindingRow { command: pane.commands.star }
        Divider {}
        BindingRow { command: pane.commands.replyAll }
        Divider {}
        BindingRow { command: pane.commands.forward }
        Divider {}
        BindingRow { command: pane.commands.toggleSelection }
        Divider {}
        BindingRow { command: pane.commands.trash }
        Divider {}
        BindingRow { command: pane.commands.read }
        Divider {}
        BindingRow { command: pane.commands.markRead }
        Divider {}
        BindingRow { command: pane.commands.markUnread }
        Header { visible: pane.commands.pluginCommands.length > 0; text: qsTr("Plugins") }
        BindingRow { command: pane.commands.followUp; visible: command.registered }
        BindingRow { command: pane.commands.checkDraft; visible: command.registered }
        Divider { Layout.topMargin: 13 }
        Tool {
            Layout.alignment: Qt.AlignRight
            Layout.bottomMargin: 14
            objectName: "restoreShortcuts"
            onActiveFocusChanged: if (activeFocus) pane.viewport.contentY = Math.max(0, pane.viewport.contentHeight - pane.viewport.height)
            text: qsTr("Restore defaults")
            framed: true
            onClicked: confirm.ask(0, true)
        }
    }
    Sheet {
        id: confirm
        property int pending: 0
        property bool resetAll: false
        function ask(index, reset = false) {
            resetAll = reset
            pane.cancel()
            pending = index
            open()
        }
        onOpened: keep.forceActiveFocus(Qt.TabFocusReason)
        onClosed: preset.currentIndex = Qt.binding(() => pane.commands.preset)
        contentItem: ColumnLayout {
            spacing: 16
            Ink { styleName: "heading"; text: qsTr("Replace shortcuts?") }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: confirm.resetAll ? qsTr("This restores Plunder shortcuts and enables single-key shortcuts.")
                        : qsTr("This replaces custom shortcuts with the %1 preset.").arg(preset.model[confirm.pending])
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Tool { id: keep; framed: true; text: qsTr("Cancel"); onClicked: confirm.close() }
                Tool {
                    objectName: "confirmShortcuts"
                    primary: true
                    text: qsTr("Use %1").arg(preset.model[confirm.pending])
                    onClicked: { pane.commands.restore(confirm.pending, confirm.resetAll); confirm.close() }
                }
            }
        }
    }
}
