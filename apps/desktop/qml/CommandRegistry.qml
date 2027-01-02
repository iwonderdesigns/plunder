import QtQuick
import QtQuick.Controls
import QtCore

// Each window owns its actions. Keep shortcut focus rules separate from action
// availability: a menu must be able to invoke its actions while it owns focus.
Item {
    id: registry
    required property var app
    required property var editor
    readonly property var mail: app.connected ? app.connectedMail.current : app.current
    readonly property bool selected: app.connected ? app.connectedMail.canEdit : app.ready && !app.inAgenda && !app.sampleSelection.active && !app.sampleSelection.busy && !!mail
    readonly property bool draft: mail?.folder === "drafts"
    readonly property bool selecting: app.connected ? app.connectedMail.selecting : app.sampleSelection.active
    readonly property bool restorable: !selecting && (app.connected ? !!mail && !mail.inbox :
        mail?.folder === "archive" || mail?.folder === "trash")

    property bool recording: false
    property bool singleKeys: true
    property int preset: 0
    property var overrides: ({})
    readonly property bool mac: Qt.platform.os === "osx"
    readonly property var presetNames: Object.keys(presets)
    readonly property string presetName: presetNames[preset]
    readonly property var presets: ({
        "Plunder": {},
        "Gmail": {"mailbox.search": "/", "draft.new": "C", "message.reply": "R",
            "message.replyAll": "A", "message.forward": "F", "message.select": "X",
            "message.trash": "#", "message.markRead": "Shift+I", "message.markUnread": "Shift+U"},
        "Vim": {"mailbox.search": "/", "draft.new": "M", "message.reply": "R"},
        "Outlook": mac ? {
            "mailbox.search": "Ctrl+Alt+F", "message.replyAll": "Ctrl+Shift+R", "message.forward": "Ctrl+J",
            "message.archive": "Meta+E", "message.trash": "Backspace",
            "message.markRead": "Ctrl+T", "message.markUnread": "Ctrl+Shift+T"
        } : {
            "mailbox.search": "Ctrl+E", "message.replyAll": "Ctrl+Shift+R", "message.forward": "Ctrl+F",
            "message.archive": "Backspace", "message.trash": "Del", "message.star": "Ins",
            "application.quit": "", "message.markRead": "Ctrl+Q", "message.markUnread": "Ctrl+U"
        },
        "Apple Mail": {"mailbox.search": "Ctrl+Alt+F", "message.replyAll": "Ctrl+Shift+R",
            "message.forward": "Ctrl+Shift+F", "message.read": "Ctrl+Shift+U",
            "message.archive": mac ? "Meta+Ctrl+A" : "Ctrl+Alt+A", "message.trash": "Backspace",
            "plugin.follow-ups.remind": ""}
    })
    Loader {
        id: shortcutStorage
        readonly property Settings settings: item as Settings
        active: !!registry.app.layoutFile.toString()
        sourceComponent: Component { Settings { location: registry.app.layoutFile; category: "shortcuts" } }
        onLoaded: {
            const index = registry.presetNames.indexOf(settings.value("preset", "Plunder"))
            registry.preset = Math.max(0, index)
            registry.singleKeys = settings.value("singleKeys", true)
            try {
                const saved = JSON.parse(settings.value("overrides", "{}"))
                const bindings = {}
                for (const [id, keys] of Object.entries(saved)) {
                    if (typeof keys === "string" && registry.configurable.some(c => c.commandId === id))
                        bindings[id] = keys
                }
                registry.overrides = bindings
            } catch (_) {
                registry.overrides = {}
            }
        }
    }
    function persist() {
        const settings = shortcutStorage.settings
        if (!settings) return
        settings.setValue("preset", presetName)
        settings.setValue("singleKeys", singleKeys)
        settings.setValue("overrides", JSON.stringify(overrides))
        settings.sync()
    }
    function toggleSingleKeys(enabled) {
        singleKeys = enabled
        persist()
    }
    function keyLabels(sequence) {
        const labels = sequence.split(", ").map(key => key.split("+").join(" ")).join(" → ")
        return mac ? labels.replace(/Meta/g, "Control").replace(/Alt/g, "Option") : labels
    }
    function conflicts(target, sequence) {
        if (!sequence) return []
        // A complete binding would intercept the start of a longer sequence.
        return entries.filter(other => other !== target && other.assigned &&
            (other.assigned === sequence || other.assigned.startsWith(sequence + ", ")
             || sequence.startsWith(other.assigned + ", ")))
    }
    function assign(target, sequence, reassign) {
        const taken = conflicts(target, sequence)
        if (!editable.includes(target) || taken.some(c => !editable.includes(c)) ||
                (taken.length && !reassign)) return false
        const next = Object.assign({}, overrides)
        for (const other of taken) next[other.commandId] = ""
        if (sequence === target.standard) delete next[target.commandId]
        else next[target.commandId] = sequence
        overrides = next
        persist()
        return true
    }
    function restore(index, resetSingleKeys = false) {
        overrides = {}
        preset = index
        if (resetSingleKeys) singleKeys = true
        persist()
    }
    function keyboardQuit() {
        if (Qt.platform.os === "linux" && shortcutStorage.settings?.value("keyboardQuit") !== "confirmed")
            app.askToQuit()
        else quit.trigger()
    }
    function confirmKeyboardQuit() {
        shortcutStorage.settings?.setValue("keyboardQuit", "confirmed")
        shortcutStorage.settings?.sync()
        quit.trigger()
    }

    component Command: Action {
        id: command
        required property string commandId
        objectName: commandId
        property string scope: "mailbox"
        property bool registered: true
        readonly property bool plugin: commandId.startsWith("plugin.")
        property string defaultSequence: ""
        readonly property string standard: registry.presets[registry.presetName][commandId] ?? defaultSequence
        readonly property string assigned: registry.overrides[commandId] ?? standard
        readonly property bool singleKey: assigned.split(", ")[0].replace(/^Shift\+/, "").length === 1 ||
            ["Backspace", "Del", "Ins"].includes(assigned)
        // An existing user binding wins if a plugin returns after being disabled.
        property bool shortcutActive: true
        readonly property string sequence: registered && shortcutActive && (registry.singleKeys || !singleKey)
            && (!plugin || !registry.conflicts(command, assigned).length) ? assigned : ""
        property bool repeat: false
        property string description: text
        readonly property string keys: registry.keyLabels(sequence)
        // A native menu registers its own key equivalent. Keep unmodified
        // and multi-stroke sequences here for focus and repeat handling.
        readonly property bool nativeKey: !plugin && registry.app.nativeMenus && sequence.startsWith("Ctrl+")
        readonly property bool typing: registry.app.connectedMail.searchFocused &&
            (singleKey || commandId.startsWith("message."))
        readonly property bool available: !registry.app.masked && !registry.app.locked && !registry.recording && !typing && enabled && (scope === "editor" || scope === "application"
            || (registry.app.navigating && !registry.app.activeFocusItem?.inputMethodComposing))
        readonly property Shortcut binding: Shortcut {
            // Some layouts deliver the number sign with Shift still set.
            // Match the character, never a particular physical number key.
            sequences: command.sequence === "#" ? ["#", "Shift+#"] : [command.sequence]
            autoRepeat: command.repeat
            enabled: command.available && !command.nativeKey && !!command.sequence
                && (command.scope === "mailbox" || command.scope === "application")
            onActivated: {
                if (command === registry.quit) registry.keyboardQuit()
                else command.trigger()
            }
        }
    }

    readonly property Command next: Command {
        commandId: "conversation.next"
        text: registry.app.connected ? qsTr("Next message") : qsTr("Next conversation")
        defaultSequence: "J"
        repeat: true
        enabled: registry.app.connected ? registry.app.connectedMail.canNavigate &&
            registry.app.connectedMail.position + 1 < registry.app.connectedMail.headers.length :
            !registry.app.inAgenda && registry.app.position + 1 < registry.app.rowCount
        onTriggered: registry.app.step(1)
    }
    readonly property Command previous: Command {
        commandId: "conversation.previous"
        text: registry.app.connected ? qsTr("Previous message") : qsTr("Previous conversation")
        defaultSequence: "K"
        repeat: true
        enabled: registry.app.connected ? registry.app.connectedMail.canNavigate && registry.app.connectedMail.position > 0 :
            !registry.app.inAgenda && registry.app.position > 0
        onTriggered: registry.app.step(-1)
    }
    readonly property Command open: Command {
        commandId: "conversation.open"
        scope: "list"
        text: registry.app.connected ? qsTr("Open message") : qsTr("Open conversation")
        defaultSequence: "Enter"
        enabled: registry.app.connected ? registry.app.connectedMail.canNavigate && !!registry.mail : registry.selected
        onTriggered: registry.app.openRow(registry.app.position)
    }
    readonly property Command star: Command {
        commandId: "message.star"
        text: registry.mail?.starred ? qsTr("Remove star") : qsTr("Star")
        description: qsTr("Star or remove star")
        defaultSequence: "S"
        enabled: registry.app.connected ? registry.app.connectedMail.canStarTarget : registry.selected
        onTriggered: registry.app.perform("star")
    }
    readonly property Command archive: Command {
        commandId: "message.archive"
        text: !registry.restorable ? qsTr("Archive")
            : (registry.mail?.origin ?? "inbox") === "inbox" ? qsTr("Move to inbox") : qsTr("Restore")
        // Mixed views keep the moved row. A second archive keystroke must
        // never reverse that move. The named restore action stays available.
        readonly property bool restoreView: registry.app.connected
            ? registry.app.connectedMail.folder === "archive"
            : ["archive", "trash"].includes(registry.app.view)
        shortcutActive: !registry.restorable || restoreView
        description: restoreView ? text : qsTr("Archive")
        defaultSequence: "E"
        enabled: registry.app.connected ? registry.app.connectedMail.canRequestArchive :
                 registry.selecting ? registry.app.sampleSelection.canArchive : registry.selected && !registry.draft
        onTriggered: {
            if (!registry.app.connected && registry.selecting) registry.app.sampleSelection.apply("archive")
            else registry.app.perform(registry.restorable ? "restore" : "archive")
        }
    }
    readonly property Command trash: Command {
        commandId: "message.trash"
        text: qsTr("Move to trash")
        readonly property var live: registry.app.connectedMail
        readonly property var sample: registry.app.sampleSelection
        enabled: registry.app.connected ? (live.selecting ? live.batchTrash && !live.busy && !live.service.editBusy : live.canTrash)
            : registry.selecting ? sample.available && sample.count > 0 && sample.picked.every(m => m.folder !== "trash")
            : registry.selected && !registry.draft && registry.mail?.folder !== "trash"
        onTriggered: {
            if (!registry.selecting) registry.app.perform("trash")
            else if (registry.app.connected) live.bulk("trash")
            else sample.apply("trash")
        }
    }
    readonly property Command read: Command {
        commandId: "message.read"
        text: registry.hasUnread ? qsTr("Mark read") : qsTr("Mark unread")
        enabled: registry.canSetRead
        onTriggered: registry.setRead(!registry.hasUnread)
    }
    // Outlook uses two one-way shortcuts. The menu keeps its read toggle.
    function setRead(unread) {
        if (selecting) {
            if (app.connected) app.connectedMail.bulk(unread ? "unread" : "read")
            else app.sampleSelection.apply({unread})
            return
        }
        if (!mail || !!mail.unread === unread) return
        if (app.connected) app.connectedMail.enqueueEdit(mail, {action: unread ? "unread" : "read"})
        else app.perform("read")
    }
    readonly property var picked: app.connected ? app.connectedMail.picked : app.sampleSelection.picked
    readonly property bool hasUnread: selecting ? picked.some(m => m.unread) : !!mail?.unread
    readonly property bool hasRead: selecting ? picked.some(m => !m.unread) : !!mail && !mail.unread
    readonly property bool canSetRead: {
        const live = app.connectedMail
        if (selecting) return app.connected ? live.batchWritable && !live.busy && !live.service.editBusy
                                            : app.sampleSelection.available && picked.length > 0
        return app.connected ? !!live.archiveTarget?.writable && !live.archiveTarget.pending && !live.operation
                             : selected && !draft
    }
    readonly property Command markRead: Command {
        commandId: "message.markRead"
        text: qsTr("Mark read")
        enabled: registry.canSetRead && registry.hasUnread
        onTriggered: registry.setRead(false)
    }
    readonly property Command markUnread: Command {
        commandId: "message.markUnread"
        text: qsTr("Mark unread")
        enabled: registry.canSetRead && registry.hasRead
        onTriggered: registry.setRead(true)
    }
    readonly property Command label: Command {
        commandId: "message.label"
        text: registry.app.connected ? qsTr("Local label") : qsTr("Label")
        enabled: registry.app.connected ? registry.app.connectedMail.canApplyLabel : registry.selected && !registry.draft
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
        readonly property var live: registry.app.connectedMail
        text: !registry.app.connected ? qsTr("Undo last move") :
              live.canUndoBulk ? live.undoTitle : qsTr("Undo last batch")
        defaultSequence: "Ctrl+Z"
        enabled: registry.app.connected ? live.canUndoBulk && !live.searchFocused :
                 registry.app.ready && !registry.app.sampleSelection.busy && !registry.app.sampleSelection.active && (registry.app.pendingMove || !!registry.app.state.undo)
        // The toast keeps the revision it announced, even if selection changed.
        onTriggered: source => {
            if (registry.app.connected) live.undoBulk()
            else registry.app.perform("undo", {revision: source?.revision ?? registry.app.state.moveRevision})
        }
    }
    readonly property Command selectAll: Command {
        commandId: "mailbox.selectAll"
        text: qsTr("Select all on this page")
        defaultSequence: "Ctrl+A"
        enabled: registry.app.connected ? registry.app.connectedMail.canSelectAll :
                 registry.app.rowView.visible && registry.app.sampleSelection.available
        onTriggered: {
            if (registry.app.connected) registry.app.connectedMail.selectPage()
            else registry.app.sampleSelection.selectPage()
        }
    }
    readonly property Command search: Command {
        commandId: "mailbox.search"
        text: qsTr("Search")
        description: qsTr("Search this view")
        defaultSequence: "Ctrl+K"
        enabled: registry.app.connected ? !registry.app.awaitingAccounts && !registry.app.connectedMail.drafts && !registry.app.connectedMail.busy : registry.app.ready
        onTriggered: registry.app.openSearch()
    }
    readonly property Command sidebar: Command {
        commandId: "window.sidebar"
        scope: "application"
        text: !registry.app.unified ? qsTr("Open sidebar")
            : registry.app.sidebarShown ? qsTr("Hide Sidebar") : qsTr("Show Sidebar")
        enabled: registry.app.sidebarAvailable
        onTriggered: registry.app.toggleSidebar()
    }
    readonly property Command compose: Command {
        commandId: "draft.new"
        text: registry.editor.minimized ? qsTr("Resume draft") : qsTr("New message")
        defaultSequence: "Ctrl+N"
        enabled: registry.editor.minimized || (registry.app.connected ? registry.app.connectedMail.canCompose : registry.app.ready)
        onTriggered: registry.app.compose(false)
    }
    readonly property Command reply: Command {
        commandId: "message.reply"
        text: registry.draft ? qsTr("Edit draft") : qsTr("Reply")
        description: qsTr("Reply or edit draft")
        defaultSequence: "Ctrl+R"
        enabled: !registry.editor.minimized && (registry.app.connected ? registry.app.connectedMail.canRespond : registry.selected)
        onTriggered: registry.app.compose(true)
    }
    readonly property Command replyAll: Command {
        commandId: "message.replyAll"
        text: qsTr("Reply all")
        enabled: registry.app.connected && registry.app.connectedMail.canRespond && !!registry.app.connectedMail.copies
        onTriggered: registry.app.connectedMail.respond("all")
    }
    readonly property Command forward: Command {
        commandId: "message.forward"
        text: qsTr("Forward")
        enabled: registry.app.connected && registry.app.connectedMail.canRespond
        onTriggered: registry.app.connectedMail.respond("forward")
    }
    readonly property Command toggleSelection: Command {
        commandId: "message.select"
        text: qsTr("Toggle selection")
        enabled: registry.selectAll.enabled && !!registry.mail
        onTriggered: {
            const live = registry.app.connectedMail
            if (registry.app.connected) live.selectRow(live.position, false, true)
            else registry.app.sampleSelection.select(registry.app.position, false)
        }
    }
    readonly property Command save: Command {
        commandId: "draft.save"
        scope: "editor"
        text: registry.editor.conflict ? qsTr("Save a copy") : registry.app.disconnected && !registry.editor.connectedDraft ? qsTr("Reconnect") : qsTr("Save draft")
        description: qsTr("Save draft")
        defaultSequence: "Ctrl+S"
        enabled: registry.editor.canSave
        onTriggered: registry.editor.save()
    }
    readonly property Command updates: Command {
        commandId: "application.updates"
        text: qsTr("Check for updates…")
        enabled: registry.app.nativeUpdater?.ready ?? true
        onTriggered: registry.app.checkUpdates()
    }
    readonly property Command preferences: Command {
        commandId: "window.preferences"
        text: qsTr("Preferences")
        defaultSequence: "Ctrl+,"
        onTriggered: registry.app.preferences()
    }
    readonly property Command back: Command {
        commandId: "window.back"
        text: qsTr("Dismiss or go back")
        defaultSequence: "Esc"
        onTriggered: registry.app.back()
    }
    readonly property Command help: Command {
        commandId: "window.shortcuts"
        text: qsTr("Keyboard shortcuts")
        description: qsTr("Show shortcuts")
        defaultSequence: "?"
        onTriggered: registry.app.shortcuts()
    }
    readonly property Command menu: Command {
        commandId: "window.menu"
        text: qsTr("Application menu")
        enabled: !registry.app.nativeMenus
        defaultSequence: enabled ? "F10" : ""
        onTriggered: registry.app.showApplicationMenu()
    }
    readonly property Command lock: Command {
        commandId: "application.lock"
        scope: "application"
        text: qsTr("Lock Plunder")
        defaultSequence: enabled ? "Ctrl+Shift+L" : ""
        enabled: !!registry.app.appLock && !registry.app.locked
        onTriggered: registry.app.lockMail()
    }
    readonly property Command closeWindow: Command {
        commandId: "window.close"
        text: qsTr("Close window")
        scope: "application"
        defaultSequence: "Ctrl+W"
        enabled: registry.app.mailActive || registry.editor.canSave
        onTriggered: registry.app.close()
    }
    readonly property Command quit: Command {
        commandId: "application.quit"
        scope: "application"
        text: qsTr("Quit Plunder")
        defaultSequence: "Ctrl+Q"
        enabled: !registry.editor.active
        onTriggered: registry.app.quitService()
    }

    readonly property Command followUp: Command {
        commandId: "plugin.follow-ups.remind"
        text: qsTr("Follow up")
        description: qsTr("Follow-ups · Set reminder")
        defaultSequence: "Ctrl+Shift+F"
        registered: !registry.app.connected && registry.app.followUpsEnabled
        enabled: registered && registry.selected && !registry.draft
        onTriggered: registry.app.openFollowUp()
    }
    readonly property Command checkDraft: Command {
        commandId: "plugin.draft-tools.check"
        text: qsTr("Check draft")
        description: qsTr("Draft Tools · Check draft and subject")
        defaultSequence: "Ctrl+Shift+D"
        registered: !registry.app.connected && registry.app.draftChecksEnabled
        enabled: registered && registry.selected && registry.draft && !registry.app.checkingDraft
        onTriggered: registry.app.checkSelectedDraft()
    }
    readonly property var pluginCommands: [followUp, checkDraft].filter(command => command.registered)
    readonly property var entries: [next, previous, open, star, archive, trash, read, markRead, markUnread, label,
        removeLabel, undo, selectAll, toggleSelection, search, compose, reply, replyAll, forward, save, preferences, updates, back, help, menu, lock, closeWindow, quit].concat(app.unified ? [sidebar] : [], pluginCommands)
    readonly property var configurable: [search, next, previous, compose, reply, replyAll, forward, archive, star,
        toggleSelection, trash, read, markRead, markUnread, followUp, checkDraft]
    readonly property var editable: configurable.filter(command => command.registered)
    readonly property var shortcuts: entries.filter(command => command.sequence)
}
