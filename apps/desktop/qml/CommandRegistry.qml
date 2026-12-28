import QtQuick
import QtQuick.Controls

// Each window owns its actions. Keep shortcut focus rules separate from action
// availability: a menu must be able to invoke its actions while it owns focus.
Item {
    id: registry
    required property var app
    required property var editor
    readonly property var mail: app.current
    readonly property bool selected: app.ready && !!mail
    readonly property bool draft: mail?.folder === "drafts"
    readonly property bool restorable: mail?.folder === "archive" || mail?.folder === "trash"

    component Command: Action {
        id: command
        required property string commandId
        objectName: commandId
        property string scope: "mailbox"
        property string sequence: ""
        property bool repeat: false
        property string description: text
        readonly property string keys: sequence.replace("+", " ")
        // Keep the binding owned by the action so window-level shortcut
        // discovery can reach it. Enter and Save belong to their local controls.
        readonly property Shortcut binding: Shortcut {
            sequence: command.sequence
            autoRepeat: command.repeat
            enabled: command.enabled && !!command.sequence && (command.scope === "application"
                || (command.scope === "mailbox" && registry.app.navigating
                    && !registry.app.activeFocusItem?.inputMethodComposing))
            onActivated: command.trigger()
        }
    }

    readonly property Command next: Command {
        commandId: "conversation.next"
        text: qsTr("Next conversation")
        sequence: "J"
        repeat: true
        enabled: registry.app.position + 1 < registry.app.rows.length
        onTriggered: registry.app.step(1)
    }
    readonly property Command previous: Command {
        commandId: "conversation.previous"
        text: qsTr("Previous conversation")
        sequence: "K"
        repeat: true
        enabled: registry.app.position > 0
        onTriggered: registry.app.step(-1)
    }
    readonly property Command open: Command {
        commandId: "conversation.open"
        scope: "list"
        text: qsTr("Open conversation")
        sequence: "Enter"
        enabled: registry.selected
        onTriggered: registry.app.openRow(registry.app.position)
    }
    readonly property Command star: Command {
        commandId: "message.star"
        text: registry.mail?.starred ? qsTr("Remove star") : qsTr("Star")
        description: qsTr("Star or remove star")
        sequence: "S"
        enabled: registry.selected
        onTriggered: registry.app.perform("star")
    }
    readonly property Command archive: Command {
        commandId: "message.archive"
        text: !registry.restorable ? qsTr("Archive")
            : (registry.mail?.origin ?? "inbox") === "inbox" ? qsTr("Move to inbox") : qsTr("Restore")
        description: qsTr("Archive or restore")
        sequence: "E"
        enabled: registry.selected && !registry.draft
        onTriggered: registry.app.perform(registry.restorable ? "restore" : "archive")
    }
    readonly property Command trash: Command {
        commandId: "message.trash"
        text: qsTr("Move to trash")
        enabled: registry.selected && !registry.draft && registry.mail?.folder !== "trash"
        onTriggered: registry.app.perform("trash")
    }
    readonly property Command read: Command {
        commandId: "message.read"
        text: registry.mail?.unread ? qsTr("Mark read") : qsTr("Mark unread")
        enabled: registry.selected && !registry.draft
        onTriggered: registry.app.perform("read")
    }
    readonly property Command label: Command {
        commandId: "message.label"
        text: qsTr("Label")
        enabled: registry.selected && !registry.draft
        onTriggered: source => registry.app.perform("label", {label: source.modelData.name})
    }
    readonly property Command removeLabel: Command {
        commandId: "message.removeLabel"
        text: qsTr("Remove label")
        enabled: registry.label.enabled && !!registry.mail?.label
        onTriggered: registry.app.perform("label", {label: ""})
    }
    readonly property Command undo: Command {
        commandId: "mailbox.undo"
        text: qsTr("Undo last move")
        sequence: "Ctrl+Z"
        enabled: registry.app.ready && !!registry.app.state.undo
        // The toast keeps the revision it announced, even if selection changed.
        onTriggered: source => registry.app.perform("undo", {revision: source?.revision ?? registry.app.state.moveRevision})
    }
    readonly property Command search: Command {
        commandId: "mailbox.search"
        text: qsTr("Search")
        description: qsTr("Search this view")
        sequence: "Ctrl+K"
        enabled: registry.app.ready
        onTriggered: registry.app.openSearch()
    }
    readonly property Command compose: Command {
        commandId: "draft.new"
        text: qsTr("New message")
        sequence: "Ctrl+N"
        enabled: registry.app.ready
        onTriggered: registry.app.compose(false)
    }
    readonly property Command reply: Command {
        commandId: "message.reply"
        text: registry.draft ? qsTr("Edit draft") : qsTr("Reply")
        description: qsTr("Reply or edit draft")
        sequence: "Ctrl+R"
        enabled: registry.selected
        onTriggered: registry.app.compose(true)
    }
    readonly property Command save: Command {
        commandId: "draft.save"
        scope: "editor"
        text: registry.app.disconnected ? qsTr("Reconnect") : qsTr("Save draft")
        description: qsTr("Save draft")
        sequence: "Ctrl+S"
        enabled: registry.editor.canSave
        onTriggered: registry.editor.save()
    }
    readonly property Command preferences: Command {
        commandId: "window.preferences"
        text: qsTr("Preferences")
        sequence: "Ctrl+,"
        onTriggered: registry.app.preferences()
    }
    readonly property Command back: Command {
        commandId: "window.back"
        text: qsTr("Dismiss or go back")
        sequence: "Esc"
        onTriggered: registry.app.back()
    }
    readonly property Command help: Command {
        commandId: "window.shortcuts"
        text: qsTr("Keyboard shortcuts")
        description: qsTr("Show shortcuts")
        sequence: "?"
        onTriggered: registry.app.shortcuts()
    }
    readonly property Command quit: Command {
        commandId: "application.quit"
        scope: "application"
        text: qsTr("Quit Plunder")
        sequence: "Ctrl+Q"
        enabled: !registry.editor.visible
        onTriggered: registry.app.quitService()
    }

    readonly property var entries: [next, previous, open, star, archive, trash, read, label,
        removeLabel, undo, search, compose, reply, save, preferences, back, help, quit]
    readonly property var shortcuts: entries.filter(command => command.sequence)
}
