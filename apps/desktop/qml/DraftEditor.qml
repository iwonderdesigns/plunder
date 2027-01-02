import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: editor
    objectName: "draftEditor"
    property var files: []
    property var originalFiles: null
    property bool includingFiles: false
    function includeOriginalFiles() {
        if (!originalFiles?.files.length || !canUseProvider || conflict || app.locked || !app.visible) return
        fileProblem = ""
        pending = contents()
        includingFiles = writing = writeLocal("attach-forward")
        if (!writing) fileProblem = qsTr("Couldn’t add the original files. Try again.")
        else body.forceActiveFocus()
    }
    property bool externalEditing: false
    property string externalError: ""
    property int spellRequest: 0
    property var spelling: null
    function clearSpelling() {
        ++spellRequest
        spelling = null
    }
    function checkNext(start) {
        spelling = {offset: -3}
        app.formats.checkSpelling(body.spellingText, start, ++spellRequest)
    }
    Timer {
        interval: 15000
        running: editor.spelling?.offset === -3
        onTriggered: {
            ++editor.spellRequest
            editor.spelling = {offset: -2}
        }
    }
    function correctWord(word) {
        if (!spelling || spelling.offset < 0 || body.readOnly || app.locked || app.masked) return
        const start = spelling.offset
        const end = start + spelling.length
        if (word) {
            body.remove(start, end)
            body.insert(start, word)
        }
        checkNext(word ? start + word.length : end)
    }
    onFrozenChanged: if (frozen) clearSpelling()
    onExternalEditingChanged: if (externalEditing) clearSpelling()
    function externalEdit() {
        if (!connectedDraft || !canSave || conflict || recovery !== wanted || app.locked || app.masked) return
        showQuote()
        externalError = ""
        externalEditing = true
        app.formats.editExternal(body.text)
    }
    Connections {
        target: editor.app.formats
        function onSpellingReady(request, offset, length, guesses) {
            if (editor.spellRequest !== request) return
            if (!editor.visible || editor.app.masked || editor.app.locked || body.readOnly) {
                editor.clearSpelling()
                return
            }
            editor.spelling = {offset, length, guesses}
            if (offset >= 0) body.select(offset, offset + length)
        }
        function onExternalFinished(ok, text) {
            if (!editor.externalEditing) return
            editor.externalEditing = false
            if (!ok) editor.externalError = qsTr("Editor stopped. Your original text is unchanged.")
            else if (text !== body.text) {
                editor.previousFormat = {external: true, format: editor.format, source: body.text, result: text}
                body.text = text
                editor.checkpoint()
            }
            body.forceActiveFocus()
        }
    }
    property string selectedIdentity: ""
    readonly property var sourceAccount: connectedDraft ? app.providers.accounts.find(row =>
        row.account === fromId && row.generation === connectedDraft.generation) : null
    readonly property var identities: sourceAccount?.identities ?? (sourceAccount?.sender ? [sourceAccount.sender] : [])
    readonly property string sender: identities.includes(selectedIdentity) ? selectedIdentity : ""
    readonly property string senderHelp: {
        if (!connectedDraft || sender || frozen) return ""
        if (!sourceAccount || ["disconnected", "revoked"].includes(sourceAccount.status))
            return qsTr("Reconnect this account in Preferences to send.")
        if (identities.length) return qsTr("Choose a From address to send.")
        if (!sourceAccount.writable) return qsTr("Read-only account. Allow edits in Preferences → Accounts to send.")
        if (!sourceAccount.sendSetup) return qsTr("Sending is unavailable in this build.")
        return qsTr("Preferences → Accounts → More → Set up sending")
    }
    readonly property var writingSettings: connectedDraft ? app.providers.accounts.find(row =>
        row.account === fromId && row.generation === connectedDraft.generation)?.writing : null
    property int savedRevision: 0
    property var providerCopy: null
    readonly property string copySender: sender || sourceAccount?.copySender || ""
    property string confirmedContent: ""
    property string submission: ""
    property double scheduleAt: 0
    property bool series: false
    readonly property bool scheduled: submission === "scheduled"
    readonly property bool notSent: ["blocked", "rejected", "held", "subject-required"].includes(submission)
    property string sendProblem: ""
    property int seconds: 0
    readonly property bool frozen: !!submission
    // Reapproval does not release a message the service has held.
    property bool senderInterrupted: false
    readonly property bool missingSender: frozen && !sender
    onMissingSenderChanged: {
        if (!missingSender) return
        seconds = 0
        if (visible && (scheduled || submission === "queued")) {
            senderInterrupted = true
            undoSend.forceActiveFocus(Qt.TabFocusReason)
        }
        if (visible && submission === "uncertain")
            cancelButton.forceActiveFocus(Qt.TabFocusReason)
    }
    function sendAction(action, immediate = false, at = null, repeatAt = []) {
        if (!visible || !connectedDraft || writing || saving || discarding || app.locked || !app.visible) return
        if (action === "dispatch" && senderInterrupted) return
        if ((action === "dispatch" || action === "check-send") && !sender) return
        if (action === "queue" && (!canUseProvider || !sender || conflict || originalFiles)) return
        if (action === "queue" && writingSettings?.warn !== false && !files.length &&
                /\battach(?:ed|ing|ments?)?\b/i.test(subject.text + " " + body.text.split("\n>").shift()) &&
                confirmedContent !== contents() + JSON.stringify([at, repeatAt])) {
            confirmedContent = contents() + JSON.stringify([at, repeatAt])
            sendProblem = at ? qsTr("No file attached. Attach a file or choose the same schedule again.") : qsTr("No file attached. Attach a file or press Send again to continue.")
            return
        }
        seconds = 0
        sendProblem = ""
        saving = writeLocal(action, "", immediate, at, repeatAt)
        if (!saving) sendProblem = qsTr("Account busy. Reopen the draft to review its status.")
    }
    Timer {
        interval: 1000
        repeat: true
        running: editor.visible && editor.submission === "queued" && editor.seconds > 0
        onTriggered: {
            if (editor.app.locked || !editor.app.visible || editor.app.masked) {
                editor.seconds = 0
                return
            }
            if (--editor.seconds === 0) editor.sendAction("dispatch")
        }
    }
    Shortcut {
        sequence: "Ctrl+Z"
        enabled: editor.visible && (editor.scheduled || editor.submission === "queued") && !editor.saving
        onActivated: editor.sendAction("undo-send")
    }
    property bool attaching: false
    property string fileProblem: ""
    function attach(path) {
        if (!connectedDraft || !path || !canUseProvider || app.locked || !app.visible || conflict) return
        fileProblem = ""
        attaching = true
        writing = writeLocal("attach", path)
        if (!writing) {
            attaching = false
            fileProblem = qsTr("Couldn’t add the file. Try again.")
        }
    }
    required property var app
    property var connectedDraft: null
    // A checkpoint belongs to exactly one account. Only an untouched new
    // draft can change owners without transferring stored mail.
    property bool choosingAccount: false
    property bool deleting: false
    property bool conflict: false
    property bool showCc: false
    property bool showBcc: false
    property bool replying: false
    property bool expanded: false
    property string quoted: ""
    readonly property var reader: app.connectedMail.replyPane
    property string replyMessage: ""
    readonly property bool atOriginalMessage: replying && replyMessage === app.connectedMail.openedId &&
        fromId === app.connectedMail.openedAccount && connectedDraft?.generation === app.connectedMail.openedGeneration
    readonly property bool inReader: atOriginalMessage && !expanded && !split && reader.visible &&
        reader.width >= 540 && reader.height >= 520
    function showQuote(below = false) {
        if (!quoted) return
        const cursor = body.cursorPosition
        const prefix = below ? quoted.replace(/^\n\n/, "") + "\n\n" : ""
        body.insert(below ? 0 : body.length, below ? prefix : quoted)
        quoted = ""
        body.cursorPosition = cursor + prefix.length
        body.forceActiveFocus()
    }
    readonly property bool canSave: visible && !externalEditing && !frozen && !saving && !confirmDiscard.visible && (connectedDraft ? !writing && !app.providers.editBusy : app.ready || app.disconnected)
    readonly property bool canUseProvider: !!connectedDraft && canSave && !app.providers.syncing
    property bool minimized: false
    readonly property bool active: visible || minimized
    readonly property string draftTitle: subject.text.trim() || heading
    property Item lastField: null
    Connections {
        target: editor.app
        function onActiveFocusItemChanged() {
            const item = editor.app.activeFocusItem
            if (editor.visible && [recipient, cc, bcc, subject, body].includes(item))
                editor.lastField = item
        }
    }
    function minimize() {
        if (!visible || frozen || saving || discarding || externalEditing || attaching || confirmDiscard.visible) return
        // Keep this exact editor alive, including its undo stack and any
        // checkpoint already in flight. Only dismiss the modal surface.
        minimized = true
        close()
        app.restoreMailFocus()
    }
    function resume() {
        if (!minimized) return
        const previous = lastField
        open()
        minimized = false
        const field = previous?.visible ? previous : body
        field.forceActiveFocus(Qt.TabFocusReason)
    }
    component MinimizeButton: Tool {
        objectName: visible ? "minimizeDraft" : ""
        visible: !editor.frozen && !editor.externalEditing
        iconOnly: true
        glyph: "chevron-down"
        text: qsTr("Minimize draft")
        onClicked: editor.minimize()
    }
    property bool saving: false
    property bool saveFailed: false
    property string recovery: ""
    property string pending: ""
    property bool writing: false
    property bool discarding: false
    readonly property bool hasRecovery: externalEditing || writing || recovery !== ""
    readonly property string wanted: dirty ? contents() : ""
    function resetRecovery() {
        recovery = ""
        pending = ""
        writing = false
        discarding = false
    }
    // Sample periodically so continuous typing cannot postpone recovery forever.
    Timer {
        interval: 500
        repeat: true
        running: editor.active && !editor.frozen && (editor.connectedDraft ? !editor.app.providers.editBusy && !editor.saveFailed : editor.app.ready) && !editor.saving && !editor.discarding
            && !editor.writing && editor.recovery !== editor.wanted
        onTriggered: editor.checkpoint()
    }
    function checkpoint() {
        pending = discarding ? "" : wanted
        if (connectedDraft) {
            writing = writeLocal(pending === "" ? "discard" : "checkpoint")
            if (!writing) recoveryResult(false)
            return
        }
        writing = app.checkpoint(pending === "" ? null : {action: "save", format: format, account: fromId,
            recipient: recipient.text, subject: subject.text, body: body.text,
            target: null, original: null})
        if (!writing) recoveryResult(false)
    }
    function writeLocal(action, path = "", now = false, scheduleAt = null, repeatAt = []) {
        const d = connectedDraft
        return app.providers.draft(fromId, {action, path, sender, now, scheduleAt, repeatAt, afterSend: nextAction.choice, copyFrom: d.copyFrom ?? "", generation: d.generation, id: d.id, revision: d.revision,
            content: {format, files, forward: originalFiles || undefined, identity: selectedIdentity, recipient: recipient.text, cc: cc.text, bcc: bcc.text, subject: subject.text, body: body.text + quoted}})
    }
    Connections {
        target: editor.app.providers
        function onMailReady(operation, account, action, result, failure) {
            const d = editor.connectedDraft
            if (!d || operation !== "draft" || account !== editor.fromId || !editor.active) return
            if (!editor.writing && !editor.saving) return
            if (!failure) d.revision = result.revision
            if (["queue", "undo-send", "cancel-series", "dispatch", "check-send"].includes(action)) {
                editor.saving = false
                editor.seconds = 0
                if (failure) {
                    if (action === "queue") {
                        editor.sendProblem = qsTr("Couldn’t queue. Check recipients, subject, message and account access.")
                        editor.conflict = failure === "stale"
                    } else {
                        editor.submission = "review"
                        editor.sendProblem = action === "check-send" && failure === "stale"
                            ? qsTr("Status changed. Close and reopen Pending to check delivery.")
                            : qsTr("Reopen the draft to check its status before trying again.")
                    }
                    return
                }
                editor.resetRecovery()
                editor.original = editor.contents()
                editor.scheduleAt = result.scheduleAt ?? 0
                editor.series = !!result.series
                editor.submission = result.submission ?? ""
                if (editor.submission === "accepted") {
                    editor.app.notifyAccepted(result.alreadyConfirmed === true)
                    editor.close()
                } else if (editor.notSent) {
                    undoSend.forceActiveFocus(Qt.TabFocusReason)
                } else if (action === "undo-send" || action === "cancel-series") {
                    editor.senderInterrupted = false
                    confirmedContent = ""
                    body.forceActiveFocus(Qt.TabFocusReason)
                } else if (action === "queue" && editor.submission === "queued") {
                    editor.seconds = editor.sender ? (result.undo ?? 10) : 0
                    undoSend.forceActiveFocus(Qt.TabFocusReason)
                }
                return
            }
            editor.conflict = failure === "stale"
            // A stale revision no longer owns its checkpoint. Never discard a
            // newer window’s recovery copy when leaving this editor.
            if (editor.conflict) editor.recovery = ""
            if (action === "attach-forward") {
                editor.includingFiles = false
                editor.writing = false
                if (failure || result.added?.length !== editor.originalFiles.files.length) {
                    if (!editor.conflict)
                        editor.fileProblem = qsTr("Couldn’t add the original files. Check your connection and the 16 MiB limit.")
                } else {
                    // A download may outlast edits to the recipients or text.
                    // Only acknowledge the snapshot that the worker stored.
                    const unchanged = editor.contents() === editor.pending
                    editor.files = editor.files.concat(result.added)
                    editor.originalFiles = null
                    editor.recovery = unchanged ? editor.contents() : editor.pending
                }
                editor.pending = ""
                if (editor.discarding) editor.discard()
                return
            }
            if (action === "attach") {
                editor.attaching = false
                editor.writing = false
                if (failure || !result.added) {
                    editor.fileProblem = qsTr("Couldn’t attach this file. Check for duplicates and the 16 MiB total limit.")
                } else {
                    editor.files = editor.files.concat([result.added])
                    editor.recovery = editor.contents()
                }
                if (editor.discarding) editor.discard()
                return
            }
            if (editor.writing) {
                editor.recoveryResult(!failure)
                return
            }
            editor.saving = false
            editor.saveFailed = !!failure
            if (!failure) {
                editor.resetRecovery()
                editor.close()
            }
        }
    }
    function local(account, generation, draft) {
        seconds = 0
        sendProblem = ""
        scheduleAt = draft?.scheduleAt ?? 0
        series = !!draft?.series
        senderInterrupted = false
        submission = draft?.submission ?? ""
        confirmedContent = ""
        choosingAccount = !draft && app.providers.accounts.length > 1
        savedRevision = draft?.recovered ? 0 : draft?.revision ?? 0
        providerCopy = draft?.copy ?? null
        const value = draft?.content
        files = value?.files ?? []
        originalFiles = value?.forward ?? null
        fileProblem = ""
        connectedDraft = {generation, id: draft?.id ?? app.providers.draftId(), revision: draft?.revision ?? 0}
        saved = null
        draftId = 0
        fromId = account
        nextAction.load(writingSettings?.afterSend)
        // A reply hint may have gone stale since the reader opened. Saved
        // drafts keep their explicit choice even if it is no longer available.
        const choice = draft?.seed && !identities.includes(value?.identity) ? "" : value?.identity
        const preferred = !draft || draft.seed ? sourceAccount?.writing?.defaultFrom : ""
        selectedIdentity = choice || (identities.includes(preferred) ? preferred : "") || sourceAccount?.sender || ""
        heading = draft?.recovered ? qsTr("Recovered local draft") : draft ? qsTr("Edit local draft") : qsTr("New local draft")
        recipient.text = value?.recipient ?? ""
        cc.text = value?.cc ?? ""
        bcc.text = value?.bcc ?? ""
        showCc = !!cc.text
        showBcc = !!bcc.text
        replying = !!draft?.reply
        replyMessage = replying ? app.connectedMail.openedId : ""
        expanded = false
        quoted = replying ? value.body : ""
        subject.text = value?.subject ?? ""
        format = value?.format ?? writingSettings?.format ?? "plain"
        body.text = replying ? "" : value?.body ?? (writingSettings?.signature ? "\n\n" + writingSettings.signature : "")
        body.cursorPosition = 0
        previousFormat = null
        split = false
        deleting = false
        conflict = false
        resetRecovery()
        saveFailed = false
        original = draft?.seed ? JSON.stringify(["plain", account, "", "", "", "", "", []]) : contents()
        if (draft?.seed) heading = draft.seed
        open()
        if (missingSender && (scheduled || submission === "queued")) senderInterrupted = true
        if (notSent || senderInterrupted) undoSend.forceActiveFocus(Qt.TabFocusReason)
        else if (submission === "uncertain") {
            const target = sender ? checkSent : cancelButton
            target.forceActiveFocus(Qt.TabFocusReason)
        }
        else if (!draft || (draft.seed && !draft.reply)) recipient.forceActiveFocus()
        else { body.cursorPosition = 0; body.forceActiveFocus() }
    }
    function recoveryResult(ok) {
        writing = false
        saveFailed = !ok
        if (ok) recovery = pending
        pending = ""
        if (discarding) {
            if (!ok) {
                discarding = false
                confirmDiscard.close()
            } else discard()
        }
    }
    function discard() {
        discarding = true
        if (writing) return
        if (recovery !== "") {
            checkpoint()
            return
        }
        const leave = leaving
        resetRecovery()
        close()
        if (leave) app.close()
    }
    property string format: "rich"
    property bool split: false
    property var previousFormat: null
    readonly property var formats: ["rich", "markdown", "plain"]
    function convert(next) {
        if (next === format) return
        showQuote()
        const value = app.formats.convert(body.text, format, next)
        previousFormat = {format: format, source: body.text, result: value}
        body.selectAll()
        body.remove(0, body.length)
        body.insert(0, value)
        format = next
        body.forceActiveFocus()
    }
    function insertSnippet(source, start = body.selectionStart, end = body.selectionEnd) {
        if (!sourceAccount || body.readOnly || app.locked || app.masked || !visible) return
        const fields = {recipient: recipient.text, subject: subject.text, account: fromId}
        let missing = false
        const text = source.replace(/\{\{([a-z]+)\}\}/g, (token, key) => {
            if (!Object.prototype.hasOwnProperty.call(fields, key) || !fields[key].trim()) {
                missing = true
                return token
            }
            return fields[key]
        })
        if (missing) {
            snippetFeedback.post(qsTr("Fill in the snippet fields before inserting."), true)
            return
        }
        if (start !== end) body.remove(start, end)
        body.insert(start, text)
        body.cursorPosition = start + text.length
        body.forceActiveFocus()
    }
    SnippetSheet {
        id: snippets
        account: editor.sourceAccount
        service: editor.app.providers
        onInsertText: text => editor.insertSnippet(text)
        onNotice: (message, failed) => snippetFeedback.post(message, failed)
    }
    FeedbackToast {
        id: snippetFeedback
        parent: editor.contentItem.parent
        undoName: "dismissComposerFeedback"
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: 96
        width: Math.min(implicitWidth, parent.width - 32)
    }
    Sheet {
        id: compareEdit
        objectName: "externalComparison"
        width: Math.min(720, parent.width - 32)
        contentItem: ColumnLayout {
            spacing: 12
            Ink { styleName: "heading"; text: qsTr("External editor changes") }
            GridLayout {
                Layout.fillWidth: true
                columns: compareEdit.width < 600 ? 1 : 2
                columnSpacing: 14
                Repeater {
                    model: 2
                    ColumnLayout {
                        id: panel
                        required property int index
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        Ink { muted: true; text: index ? qsTr("Current draft") : qsTr("Before editing") }
                        ScrollView {
                            Layout.fillWidth: true
                            Layout.preferredHeight: Math.min(320, compareEdit.parent.height * (compareEdit.width < 600 ? 0.21 : 0.45))
                            TextArea {
                                readOnly: true
                                textFormat: TextEdit.PlainText
                                wrapMode: TextEdit.Wrap
                                color: theme.colors["text-primary"]
                                background: null
                                text: compareEdit.visible ? (panel.index ? body.text : editor.previousFormat?.source ?? "") : ""
                            }
                        }
                    }
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Tool {
                    objectName: "restoreExternalEdit"
                    text: qsTr("Restore original")
                    framed: true
                    enabled: editor.canSave && !editor.conflict && !!editor.previousFormat?.external &&
                        editor.previousFormat?.result === body.text && !editor.app.locked && !editor.app.masked
                    onClicked: {
                        body.text = editor.previousFormat.source
                        editor.previousFormat = null
                        editor.externalError = ""
                        editor.checkpoint()
                        compareEdit.close()
                    }
                }
                Tool {
                    objectName: "keepExternalEdit"
                    text: qsTr("Keep changes")
                    primary: true
                    onClicked: compareEdit.close()
                }
            }
        }
        onClosed: if (editor.visible) body.forceActiveFocus()
    }
    function insertTemplate() {
        const values = {recipient: recipient.text, subject: subject.text, account: fromId}
        const text = writingSettings.template.replace(/\{\{(recipient|subject|account)\}\}/g,
            (token, key) => values[key])
        const pos = body.cursorPosition
        body.insert(pos, text)
        body.cursorPosition = pos + text.length
        body.forceActiveFocus()
    }
    function toggleList() {
        const text = body.text
        const start = text.slice(0, body.selectionStart).lastIndexOf("\n") + 1
        const limit = body.selectionEnd > body.selectionStart && text[body.selectionEnd-1] === "\n" ?
                      body.selectionEnd-1 : body.selectionEnd
        const end = text.indexOf("\n", limit)
        const stop = end < 0 ? text.length : end
        const lines = text.slice(start, stop).split("\n")
        const bullet = format === "markdown" ? "- " : "• "
        const filled = lines.filter(line => line.trim())
        const marked = content => format === "markdown" ? /^[-+*] /.test(content) : content.startsWith(bullet)
        const remove = filled.length > 0 && filled.every(line => marked(line.replace(/^[ \t]*/, "")))
        const next = lines.map(line => {
            if (lines.length > 1 && !line.trim()) return line
            const content = line.replace(/^[ \t]*/, "")
            const indent = line.slice(0, line.length - content.length)
            if (!remove && marked(content)) return line
            return indent + (remove ? content.slice(bullet.length) : bullet + content)
        }).join("\n")
        body.remove(start, stop)
        body.insert(start, next)
        if (lines.length > 1) body.select(start, start + next.length)
        else body.cursorPosition = start + next.length
        body.forceActiveFocus()
    }
    readonly property bool canEmphasize: visible && body.activeFocus && !body.readOnly &&
        !externalEditing && format !== "plain" && !app.locked
    Shortcut {
        sequence: "Ctrl+B"
        enabled: editor.canEmphasize
        onActivated: editor.emphasize(true)
    }
    Shortcut {
        sequence: "Ctrl+I"
        enabled: editor.canEmphasize
        onActivated: editor.emphasize(false)
    }
    function emphasize(bold) {
        let start = body.selectionStart
        let end = body.selectionEnd
        if (format === "markdown" && start !== end) {
            const text = body.selectedText
            const content = text.trim()
            if (!content) return
            start += text.indexOf(content)
            end = start + content.length
        }
        // Underscores inside a word are literal Markdown. Retain them for
        // existing standalone emphasis and use stars for partial words.
        let italic = "_"
        if (!bold && format === "markdown") {
            const left = body.text.slice(0, start)
            const right = body.text.slice(end)
            const wrapped = left.endsWith("*") && right.startsWith("*") &&
                (!left.endsWith("**") || left.endsWith("***"))
            if (wrapped || /[^\s*_]$/.test(left) || /^[^\s*_]/.test(right))
                italic = "*"
        }
        const before = format === "markdown" ? (bold ? "**" : italic) : (bold ? "<b>" : "<i>")
        const after = format === "markdown" ? before : (bold ? "</b>" : "</i>")
        const selected = body.text.slice(start, end)
        if (selected.length >= before.length + after.length &&
            selected.startsWith(before) && selected.endsWith(after) &&
            !selected.slice(before.length, -after.length).includes(after)) {
            body.remove(end - after.length, end)
            body.remove(start, start + before.length)
            body.select(start, end - before.length - after.length)
        } else if (start >= before.length && body.text.slice(start - before.length, start) === before &&
                   body.text.slice(end, end + after.length) === after && !selected.includes(after)) {
            body.remove(end, end + after.length)
            body.remove(start - before.length, start)
            body.select(start - before.length, end - before.length)
        } else {
            body.insert(end, after)
            body.insert(start, before)
            body.select(start + before.length, end + before.length)
        }
        body.forceActiveFocus()
    }
    property string fromId: ""
    property int draftId: 0
    // Keep the original for atomic comparison by the service, even after reconnect.
    property var saved: null
    readonly property bool dirty: active && original !== contents()
    // Close the window, too, once the changes are discarded.
    property bool leaving: false
    property string heading
    property string original
    parent: inReader ? reader : Overlay.overlay
    dim: !inReader
    width: inReader ? parent.width - 48 : Math.min(split ? 1100 : 800, parent.width - 48)
    height: inReader ? Math.min(parent.height - 80, 346 + (showCc ? 44 : 0) + (showBcc ? 44 : 0) + (files.length ? 50 : 0)) : Math.min(680, parent.height - 48)
    y: inReader ? parent.height - height - 16 : Math.round((parent.height - height) / 2)
    padding: 1
    closePolicy: Popup.NoAutoClose
    component HeaderLine: RowLayout {
        id: line
        enabled: !editor.externalEditing && !editor.frozen
        property string label
        Layout.fillWidth: true
        Layout.preferredHeight: 44
        Layout.leftMargin: 16
        Layout.rightMargin: 16
        spacing: 12
        Ink { Layout.preferredWidth: 56; muted: true; text: line.label }
    }
    function contents() {
        return JSON.stringify([format, fromId, recipient.text, subject.text, body.text + quoted, cc.text, bcc.text, files, selectedIdentity, originalFiles])
    }
    function cancel(leave = false) {
        if (externalEditing) return
        leaving = leave
        if (frozen && !saving) {
            seconds = 0
            if (submission === "queued" && !leave) sendAction("undo-send")
            else close()
            return
        }
        if (saving) return
        deleting = false
        if (dirty) confirmDiscard.open()
        else discard()
    }
    onClosed: {
        if (minimized) return
        lastField = null
        compareEdit.close()
        snippets.close()
        snippetFeedback.reset()
        clearSpelling()
        copyReview.close()
        cancelSeries.close()
        repeatReview.close()
        savedRevision = 0
        providerCopy = null
        if (externalEditing) { externalEditing = false; app.formats.stopExternal() }
        externalError = ""
        replying = false
        replyMessage = ""
        quoted = ""
        confirmDiscard.close()
        seconds = 0
        submission = ""
        senderInterrupted = false
        sendProblem = ""
        if (connectedDraft) {
            files = []
            originalFiles = null
            fileProblem = ""
            choosingAccount = false
            selectedIdentity = ""
            connectedDraft = null
            conflict = false
            original = ""
            cc.clear()
            bcc.clear()
            recipient.clear()
            subject.clear()
            body.clear()
            previousFormat = null
        }
    }
    // Edits a saved draft, replies to any other message, or starts empty.
    function edit(m, account) {
        draftId = m?.folder === "drafts" ? m.id : 0
        saved = m
        heading = draftId ? qsTr("Edit draft") : m ? qsTr("Reply") : qsTr("New message")
        fromId = m?.accountId ?? account
        recipient.text = m?.address ?? ""
        subject.text = !m ? "" : draftId || /^re:/i.test(m.subject) ? m.subject : "Re: " + m.subject
        format = draftId ? (m.envelope?.format ?? "plain") : (app.state.draftFormats?.[fromId] ?? "rich")
        previousFormat = null
        split = false
        body.text = draftId ? m.body : ""
        saveFailed = false
        original = contents()
        open()
        if (m) body.forceActiveFocus()
        else recipient.forceActiveFocus()
    }
    function save() {
        if (connectedDraft) {
            if (canSave) {
                if (conflict) {
                    // Preserve the original account generation. If the alias
                    // was replaced, even saving a new copy must fail closed.
                    connectedDraft = {copyFrom: connectedDraft.id, generation: connectedDraft.generation, id: app.providers.draftId(), revision: 0}
                    conflict = false
                }
                saving = writeLocal("save")
                saveFailed = !saving
            }
            return
        }
        if (app.disconnected) {
            app.reconnect()
            return
        }
        saveFailed = false
        const account = fromId
        // A different From account always gets a new draft.
        const editExisting = draftId && saved.accountId === account
        if (!saving && app.ready && app.sendCommand({action: "save", account, format: format,
            target: editExisting ? app.target(saved) : null,
            original: editExisting ? {address: saved.address, subject: saved.subject, body: saved.body} : null,
            recipient: recipient.text, subject: subject.text, body: body.text})) {
            saving = true
        }
    }
    contentItem: ColumnLayout {
        enabled: !editor.attaching && !editor.saving && !editor.discarding
        spacing: 0
        Keys.onEscapePressed: editor.cancel()
        Shortcut {
            sequence: editor.app.commands.save.sequence
            enabled: editor.app.commands.save.enabled && !editor.app.commands.save.nativeKey
            autoRepeat: false
            onActivated: editor.app.commands.save.trigger()
        }
        RowLayout {
            visible: !editor.inReader
            Layout.fillWidth: true
            Layout.preferredHeight: 55
            Layout.leftMargin: 16
            Layout.rightMargin: 8
            Ink {
                Layout.fillWidth: true
                styleName: "heading"
                text: editor.heading
            }
            MinimizeButton {}
        }
        Divider { visible: !editor.inReader }
        HeaderLine {
            label: qsTr("From")
            Select {
                id: identity
                visible: !editor.connectedDraft
                objectName: "draftAccount"
                model: editor.app.accounts
                textRole: "name"
                currentIndex: editor.app.accounts.findIndex(a => a.accountId === editor.fromId)
                onActivated: index => editor.fromId = editor.app.accounts[index].accountId
                hue: editor.app.accounts[currentIndex]?.hue ?? ""
                Accessible.name: qsTr("From")
            }
            Select {
                id: chooseAccount
                objectName: "connectedFrom"
                visible: editor.choosingAccount && enabled
                enabled: editor.choosingAccount && !editor.dirty && !editor.hasRecovery && !editor.saving &&
                         !editor.saveFailed && editor.connectedDraft?.revision === 0
                model: editor.app.providers?.accounts ?? []
                textRole: "account"
                currentIndex: model.findIndex(a => a.account === editor.fromId)
                Accessible.name: qsTr("From")
                hue: editor.app.accountHue(currentText)
                Accessible.description: qsTr("Choose the account before typing. Drafts stay in that account.")
                onActivated: index => {
                    const row = model[index]
                    if (!enabled || !row?.generation || row.account === editor.fromId) return
                    editor.local(row.account, row.generation, null)
                }
            }
            AccountMark {
                objectName: "connectedMark"
                visible: !!editor.connectedDraft && !chooseAccount.visible
                Layout.fillWidth: false
                // Take over the menu's place once the account is settled.
                Layout.leftMargin: editor.choosingAccount ? 12 : 0
                Layout.preferredWidth: editor.choosingAccount ? 188 : -1
                Layout.maximumWidth: editor.width * 0.3
                name: editor.fromId
                hue: editor.app.accountHue(name)
            }
            Select {
                id: addressChoice
                objectName: "connectedIdentity"
                visible: !editor.frozen && (editor.identities.length > 1 || (!!editor.selectedIdentity && !editor.sender && editor.identities.length > 0))
                Layout.preferredWidth: Math.min(240, editor.width * 0.36)
                model: editor.identities
                currentIndex: editor.identities.indexOf(editor.selectedIdentity)
                Accessible.name: qsTr("From address")
                onActivated: index => editor.selectedIdentity = editor.identities[index]
            }
            Ink {
                objectName: "pendingSender"
                visible: !!editor.connectedDraft && !editor.choosingAccount && !addressChoice.visible && !!text
                Layout.maximumWidth: editor.width * 0.4
                text: editor.frozen ? editor.selectedIdentity : editor.sender
                elide: Text.ElideMiddle
            }
            Item { Layout.fillWidth: true }
            Tool {
                objectName: "draftCopy"
                visible: !!editor.sourceAccount?.copySender && editor.savedRevision > 0 && !editor.frozen
                enabled: editor.canUseProvider && !editor.originalFiles && !editor.conflict && !editor.dirty && !editor.hasRecovery
                    && editor.savedRevision === editor.connectedDraft?.revision
                plain: true
                text: qsTr("Provider copy…")
                onClicked: copyReview.open()
            }
            Tool {
                visible: editor.atOriginalMessage && !editor.split
                objectName: "expandReply"
                plain: true
                text: editor.inReader ? qsTr("Expand reply") : qsTr("Back to reader")
                enabled: editor.inReader || (editor.reader.width >= 540 && editor.reader.height >= 520)
                onClicked: { editor.expanded = !editor.expanded; body.forceActiveFocus() }
            }
            MinimizeButton { visible: editor.inReader && !editor.frozen && !editor.externalEditing }
        }
        Divider {}
        HeaderLine {
            label: qsTr("To")
            Field { id: recipient; objectName: "draftTo"; bare: true; Layout.fillWidth: true; Accessible.name: qsTr("To") }
            Tool {
                visible: !!editor.connectedDraft
                plain: true
                objectName: "showCc"
                text: qsTr("Cc")
                current: editor.showCc
                onClicked: { editor.showCc = !!cc.text || !editor.showCc; if (editor.showCc) cc.forceActiveFocus() }
            }
            Tool {
                visible: !!editor.connectedDraft
                plain: true
                objectName: "showBcc"
                text: qsTr("Bcc")
                current: editor.showBcc
                onClicked: { editor.showBcc = !!bcc.text || !editor.showBcc; if (editor.showBcc) bcc.forceActiveFocus() }
            }
        }
        HeaderLine {
            visible: !!editor.connectedDraft && editor.showCc
            label: qsTr("Cc")
            Field { id: cc; objectName: "draftCc"; bare: true; Layout.fillWidth: true; Accessible.name: qsTr("Cc") }
        }
        HeaderLine {
            visible: !!editor.connectedDraft && editor.showBcc
            label: qsTr("Bcc")
            Field { id: bcc; objectName: "draftBcc"; bare: true; Layout.fillWidth: true; Accessible.name: qsTr("Bcc") }
        }
        Divider {}
        HeaderLine {
            visible: !editor.inReader
            label: qsTr("Subject")
            Field { id: subject; objectName: "draftSubject"; bare: true; Layout.fillWidth: true; Accessible.name: qsTr("Subject") }
            SegmentedControl {
                visible: editor.format === "markdown"
                options: [qsTr("Source"), qsTr("Split")]
                names: ["draftSource", "draftSplit"]
                currentIndex: editor.split ? 1 : 0
                onActivated: index => {
                    if (index === currentIndex) return
                    editor.showQuote()
                    editor.split = index === 1
                }
            }
            Select {
                objectName: "draftFormat"
                Accessible.name: qsTr("Message format")
                Layout.preferredWidth: 138
                model: [qsTr("Rich text"), qsTr("Markdown"), qsTr("Plain text")]
                currentIndex: editor.formats.indexOf(editor.format)
                onActivated: index => editor.convert(editor.formats[index])
            }
        }
        Divider {}
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                TextArea {
                    id: body
                    persistentSelection: true
                    readOnly: editor.frozen || editor.externalEditing
                    objectName: "draftBody"
                    Keys.onPressed: event => {
                        if (event.key !== Qt.Key_Space || !(event.modifiers & Qt.ControlModifier)
                            || readOnly || !editor.sourceAccount || editor.conflict) return
                        event.accepted = true
                        const match = text.slice(0, cursorPosition).match(/(?:^|\s)\/([a-z0-9-]+)$/)
                        const snippet = match && editor.sourceAccount.snippets?.find(s => s.name === match[1])
                        if (snippet) editor.insertSnippet(snippet.body, cursorPosition - match[1].length - 1, cursorPosition)
                        else if (!editor.app.providers.busy) snippets.begin(selectedText)
                    }
                    // Qt can emit textChanged when select() only changes the selection.
                    readonly property string spellingText: text
                    onSpellingTextChanged: editor.clearSpelling()
                    padding: 16
                    leftPadding: 16
                    wrapMode: TextEdit.Wrap
                    textFormat: TextEdit.PlainText
                    placeholderText: qsTr("Write a message…")
                    Accessible.name: qsTr("Message")
                    font.pixelSize: editor.app.messageSize
                    color: theme.colors["text-primary"]
                    placeholderTextColor: theme.colors["text-muted"]
                    // Tab moves between controls, as everywhere else.
                    KeyNavigation.priority: KeyNavigation.BeforeItem
                    KeyNavigation.tab: editor.originalFiles ? (includeFiles.visible ? includeFiles : omitFiles) : cancelButton
                    KeyNavigation.backtab: subject
                }
            }
            ScrollView {
                visible: editor.split
                Layout.preferredWidth: editor.width / 2
                Layout.fillHeight: true
                contentWidth: availableWidth
                clip: true
                Text {
                    objectName: "draftPreview"
                    width: parent.width
                    padding: 16
                    wrapMode: Text.Wrap
                    textFormat: Text.RichText
                    font.pixelSize: editor.app.messageSize
                    color: theme.colors["text-primary"]
                    text: editor.visible && editor.split ? editor.app.formats.convert(body.text, editor.format, "preview") : ""
                }
            }
        }
        Rectangle {
            visible: !!editor.originalFiles
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            Layout.preferredHeight: 46
            color: "transparent"
            radius: theme.assets.sizes["radius-md"]
            border.color: theme.colors.divider
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 4
                spacing: 8
                Glyph { name: "file" }
                Ink {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    styleName: "ui-strong"
                    id: originalNames
                    readonly property var originals: editor.originalFiles?.files ?? []
                    readonly property string names: originals.map(file => file.name).join(", ")
                    text: !originals.length ? qsTr("Original files unknown")
                        : originals.length === 1 ? names : qsTr("%1 files · %2").arg(originals.length).arg(names)
                    elide: Text.ElideMiddle
                    HoverHandler { id: fileHover }
                    ToolTip {
                        visible: originalNames.truncated && (fileHover.hovered || includeFiles.visualFocus || omitFiles.visualFocus)
                        delay: 500
                        contentItem: Ink { text: originalNames.names; wrapMode: Text.WrapAnywhere }
                        width: Math.min(420, editor.width - 32)
                    }
                }
                Ink {
                    visible: editor.originalFiles?.files.length === 1 && editor.originalFiles.files[0].size != null
                    muted: true
                    styleName: "small"
                    text: visible ? Qt.locale().formattedDataSize(editor.originalFiles.files[0].size) : ""
                }
                Tool {
                    id: includeFiles
                    objectName: "includeOriginalFiles"
                    Accessible.description: originalNames.names
                    visible: !!editor.originalFiles?.files.length
                    enabled: editor.canUseProvider && !editor.conflict
                    text: editor.includingFiles ? qsTr("Adding…") : qsTr("Include files")
                    framed: true
                    onClicked: editor.includeOriginalFiles()
                }
                Tool {
                    id: omitFiles
                    objectName: "omitOriginalFiles"
                    enabled: !editor.includingFiles && !editor.externalEditing
                    text: qsTr("Leave out")
                    framed: true
                    onClicked: {
                        editor.originalFiles = null
                        editor.fileProblem = ""
                        body.forceActiveFocus()
                    }
                }
            }
        }
        ListView {
            objectName: "draftFiles"
            visible: !!editor.connectedDraft && count > 0
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            Layout.preferredHeight: Math.min(count * 50, editor.height < 550 ? 50 : 100)
            enabled: !editor.externalEditing
            model: editor.files
            clip: true
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property var modelData
                required property int index
                id: fileRow
                width: ListView.view.width
                height: 46
                color: "transparent"
                radius: theme.assets.sizes["radius-md"]
                border.color: theme.colors.divider
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 4
                    spacing: 10
                    Glyph { name: "file" }
                    Ink { Layout.fillWidth: true; styleName: "ui-strong"; text: fileRow.modelData.name; elide: Text.ElideMiddle }
                    Ink { muted: true; styleName: "small"; text: Qt.locale().formattedDataSize(fileRow.modelData.size) }
                    Tool {
                        objectName: "removeFile-" + fileRow.index
                        text: qsTr("Remove %1").arg(fileRow.modelData.name)
                        iconOnly: true
                        glyph: "x"
                        enabled: editor.canSave
                        onClicked: {
                            editor.files = editor.files.filter((f,i) => i !== fileRow.index)
                            editor.fileProblem = ""
                        }
                    }
                }
            }
        }
        RowLayout {
            visible: !!editor.quoted && !editor.frozen && !editor.externalEditing
            Layout.leftMargin: 16
            Tool {
                objectName: "showQuote"
                plain: true
                text: qsTr("Show quoted text")
                onClicked: editor.showQuote()
            }
            Tool {
                objectName: "postBelow"
                plain: true
                text: qsTr("Reply below quote")
                onClicked: editor.showQuote(true)
            }
        }
        RowLayout {
            visible: !!editor.spelling && !editor.app.masked && !editor.app.locked
            Layout.leftMargin: 16
            Layout.rightMargin: 12
            Ink {
                Layout.fillWidth: true
                text: editor.spelling?.offset === -3 ? qsTr("Checking spelling…")
                    : editor.spelling?.offset === -2 ? qsTr("Spelling unavailable")
                    : editor.spelling?.offset === -1 ? qsTr("Spelling check complete")
                    : qsTr("Check selected word")
            }
            Repeater {
                model: editor.spelling?.guesses ?? []
                Tool {
                    required property int index
                    required property string modelData
                    Layout.maximumWidth: editor.width * 0.17
                    objectName: "suggestion-" + index
                    text: modelData
                    framed: true
                    onClicked: editor.correctWord(modelData)
                }
            }
            Tool {
                visible: editor.spelling?.offset >= 0
                objectName: "skipWord"
                text: qsTr("Skip")
                onClicked: editor.correctWord("")
            }
            Tool {
                text: qsTr("Done")
                onClicked: { editor.clearSpelling(); body.forceActiveFocus() }
            }
        }
        RowLayout {
            visible: !editor.frozen && !editor.externalEditing
            Layout.leftMargin: 12
            Tool {
                visible: !!editor.connectedDraft
                objectName: "attachFile"
                glyph: "paperclip"
                iconOnly: true
                text: qsTr("Attach file…")
                enabled: editor.canUseProvider && !editor.conflict
                onClicked: editor.attach(editor.app.providers.pickAttachment())
            }
            Tool {
                visible: !!editor.previousFormat && body.text === editor.previousFormat.result
                objectName: "reviewPreviousEdit"
                text: editor.previousFormat?.external ? qsTr("Review edit…") : qsTr("Undo conversion")
                onClicked: {
                    if (editor.previousFormat.external) {
                        compareEdit.open()
                        return
                    }
                    editor.format = editor.previousFormat.format
                    body.text = editor.previousFormat.source
                    editor.previousFormat = null
                    body.forceActiveFocus()
                }
            }
            Tool {
                objectName: "externalEdit"
                visible: !!editor.connectedDraft && editor.app.formats.externalAvailable
                enabled: editor.canSave && !editor.conflict && editor.recovery === editor.wanted
                iconOnly: true
                glyph: "square-pen"
                text: qsTr("Edit body externally")
                onClicked: editor.externalEdit()
            }
            Tool {
                objectName: "draftSnippets"
                visible: !!editor.sourceAccount
                enabled: visible && !editor.conflict && !editor.app.providers?.busy
                text: qsTr("Snippets…")
                glyph: "layers"
                iconOnly: true
                onClicked: snippets.begin(body.selectedText)
            }
            Tool {
                objectName: "insertTemplate"
                visible: !!editor.writingSettings?.template
                text: qsTr("Insert template")
                glyph: "file"
                iconOnly: true
                onClicked: editor.insertTemplate()
            }
            Tool { objectName: "draftBold"; iconOnly: true; glyph: "bold"; text: qsTr("Bold"); enabled: editor.format !== "plain"; onClicked: editor.emphasize(true) }
            Tool { iconOnly: true; glyph: "italic"; text: qsTr("Italic"); enabled: editor.format !== "plain"; onClicked: editor.emphasize(false) }
            Tool { objectName: "draftList"; iconOnly: true; glyph: "list"; text: qsTr("Toggle list"); onClicked: editor.toggleList() }
            Tool {
                objectName: "draftSpell"
                visible: !!editor.app.formats?.spellingAvailable
                enabled: body.length > 0 && !editor.spelling
                text: qsTr("Check spelling")
                iconOnly: true
                glyph: "check"
                onClicked: editor.checkNext(0)
            }
            Tool {
                objectName: "draftTogglePreview"
                visible: editor.inReader || editor.format !== "markdown"
                text: editor.split ? qsTr("Source only") : qsTr("Split preview")
                onClicked: { editor.showQuote(); editor.split = !editor.split }
            }
        }
        Divider {}
        RowLayout {
            Layout.margins: 12
            Layout.leftMargin: 16
            spacing: 8
            Ink {
                Layout.fillWidth: true
                id: draftStatus
                objectName: "draftStatus"
                Accessible.role: Accessible.StaticText
                Accessible.name: text
                // Keep typing, autosave and the send countdown silent.
                readonly property bool needsReview: editor.missingSender || !!editor.externalError || !!editor.sendProblem ||
                    !!editor.fileProblem || editor.conflict || editor.saveFailed ||
                    ["held", "subject-required", "blocked", "rejected", "uncertain"].includes(editor.submission)
                onTextChanged: Qt.callLater(announceProblem)
                function announceProblem() {
                    if (visible && needsReview && editor.visible && !editor.app.masked && !editor.app.locked)
                        draftStatus.Accessible.announce(text)
                }
                styleName: "small"
                muted: true
                wrapMode: Text.Wrap
                text: editor.externalEditing ? qsTr("Waiting for external editor…") : editor.externalError || editor.sendProblem || (editor.missingSender && editor.submission === "uncertain" ?
                    qsTr("Delivery unknown. Restore the original sender to check Sent.")
                    : editor.senderInterrupted && editor.scheduled ? qsTr("Sender changed. Cancel the schedule to review this draft.")
                    : editor.senderInterrupted && editor.submission === "queued" ? qsTr("Sender changed. Undo send to review this draft.")
                    : editor.scheduled ? qsTr("Scheduled for %1. Close to allow delivery.").arg(new Date(editor.scheduleAt * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat)) : editor.submission === "queued" ?
                    (editor.seconds ? qsTr("Sending from %1 in %2 s").arg(editor.sender).arg(editor.seconds) : qsTr("Queued. Review before sending."))
                    : editor.submission === "held" ? qsTr("Held for review. Edit the draft before sending again.")
                    : editor.submission === "subject-required" ? qsTr("Subject required. Edit the draft to add one.")
                    : editor.submission === "blocked" ? qsTr("Not sent. Check your connection and sending account.")
                    : editor.submission === "rejected" ? qsTr("The server rejected this message. Review the addresses and content.")
                    : editor.submission === "uncertain" ? qsTr("Acceptance unknown. Check Sent before sending another copy.")
                    : editor.fileProblem || (!editor.connectedDraft && editor.app.disconnected ? qsTr("Disconnected. Keep this draft open and reconnect.")
                    : editor.conflict ? qsTr("Draft or account changed. Save a copy or keep this window open.")
                    : editor.saveFailed ? qsTr("Couldn’t save. Your draft is still open.")
                    : editor.includingFiles ? qsTr("Adding original files…")
                    : editor.saving || editor.writing ? qsTr("Saving…")
                    : editor.originalFiles && !editor.originalFiles.files.length ? qsTr("Check for files in the original message or leave them out.")
                    : editor.originalFiles ? qsTr("Review original files before sending.")
                    : editor.sender && editor.app.providers.syncing ? qsTr("You can save this draft. Sending waits for sync to finish.")
                    : editor.dirty && editor.recovery === editor.wanted ? (editor.senderHelp ?
                        qsTr("Recovery copy saved. %1").arg(editor.senderHelp) : qsTr("Recovery copy saved"))
                    : editor.senderHelp ? editor.senderHelp
                    : editor.sender ? qsTr("From %1").arg(editor.sender)
                    : qsTr("Drafts stay on this device. No mail will be sent.")))
            }
            Tool {
                objectName: "deleteLocalDraft"
                enabled: editor.canUseProvider
                visible: !editor.frozen && !!editor.connectedDraft?.revision && !editor.dirty && !editor.writing && !editor.conflict
                iconOnly: true
                glyph: "trash-2"
                text: qsTr("Delete local draft…")
                onClicked: { editor.deleting = true; confirmDiscard.open() }
            }
            Tool {
                id: cancelButton
                objectName: "closeDraft"
                framed: true
                text: editor.externalEditing ? qsTr("Stop editor") : editor.frozen ? qsTr("Close") : qsTr("Cancel")
                onClicked: if (editor.externalEditing) editor.app.formats.stopExternal(); else if (editor.frozen) editor.close(); else editor.cancel()
            }
            Tool {
                id: undoSend
                objectName: "undoConnectedSend"
                visible: editor.scheduled || editor.submission === "queued" || editor.notSent
                text: editor.notSent ? qsTr("Edit draft") : editor.scheduled ? qsTr("Cancel schedule") : qsTr("Undo send")
                framed: true
                onClicked: editor.series && editor.scheduled ? cancelSeries.open() : editor.sendAction("undo-send")
            }
            Tool {
                objectName: "sendNowConnected"
                visible: editor.submission === "queued" && !!editor.sender && !editor.senderInterrupted
                text: qsTr("Send now")
                primary: true
                onClicked: editor.sendAction("dispatch", true)
            }
            Tool {
                id: checkSent
                objectName: "checkConnectedSend"
                visible: editor.submission === "uncertain" && !!editor.sender
                text: qsTr("Check Sent")
                framed: true
                onClicked: editor.sendAction("check-send")
            }
            Tool {
                objectName: "saveDraft"
                visible: !editor.frozen
                primary: !editor.sender
                framed: !!editor.sender
                action: editor.app.commands.save
                showKeys: false
            }
            Tool {
                id: sendButton
                objectName: "sendConnected"
                visible: !!editor.connectedDraft && !editor.frozen
                enabled: !!editor.sender && editor.canUseProvider && !editor.originalFiles && !editor.conflict &&
                    !!recipient.text.trim() && !!subject.text.trim() && !!body.text.trim()
                Accessible.description: editor.senderHelp
                primary: !!editor.sender
                framed: !editor.sender
                glyph: "send"
                text: qsTr("Send")
                onClicked: editor.sendAction("queue")
            }
            Tool {
                visible: sendButton.visible && !!editor.sender
                enabled: sendButton.enabled
                objectName: "scheduleSend"
                glyph: "chevron-down"
                iconOnly: true
                text: qsTr("Send options and schedule")
                onClicked: schedule.open()
                Popup {
                    id: schedule
                    width: Math.min(360, editor.width - 24)
                    x: parent.width - width
                    y: -height - 4
                    modal: true
                    dim: false
                    focus: true
                    padding: 12
                    background: Raised {}
                    property date today
                    function morning(days) {
                        return new Date(today.getFullYear(), today.getMonth(), today.getDate() + days, 8)
                    }
                    function choose(when) {
                        close()
                        editor.sendAction("queue", false, Math.floor(when.getTime() / 1000))
                    }
                    onAboutToShow: {
                        today = new Date()
                        custom.clear()
                    }
                    onOpened: tomorrow.forceActiveFocus(Qt.TabFocusReason)
                    contentItem: ColumnLayout {
                        spacing: 6
                        Ink { styleName: "heading"; text: qsTr("After sending") }
                        AfterSendSelect {
                            id: nextAction
                            objectName: "nextSendAction"
                            Layout.fillWidth: true
                        }
                        Tool {
                            objectName: "sendWithAction"
                            text: qsTr("Send with this choice")
                            onClicked: { schedule.close(); editor.sendAction("queue") }
                        }
                        Divider {}
                        Ink { styleName: "heading"; text: qsTr("Schedule") }
                        Tool {
                            id: tomorrow
                            objectName: "scheduleTomorrow"
                            text: qsTr("Tomorrow morning · %1").arg(Qt.formatDateTime(schedule.morning(1), "ddd h:mm AP"))
                            onClicked: schedule.choose(schedule.morning(1))
                        }
                        Tool {
                            readonly property date monday: schedule.morning(8 - (schedule.today.getDay() || 7))
                            text: qsTr("Monday morning · %1").arg(Qt.formatDateTime(monday, "MMM d, h:mm AP"))
                            onClicked: schedule.choose(monday)
                        }
                        RowLayout {
                            Field {
                                id: custom
                                objectName: "scheduleCustom"
                                Layout.fillWidth: true
                                Accessible.name: qsTr("Local date and time")
                                placeholderText: qsTr("YYYY-MM-DD HH:MM")
                                readonly property date when: Date.fromLocaleString(Qt.locale("C"), text, "yyyy-MM-dd HH:mm")
                                onAccepted: if (pick.enabled) pick.clicked()
                            }
                            Tool {
                                id: pick
                                objectName: "schedulePick"
                                text: qsTr("Schedule")
                                framed: true
                                enabled: !!custom.text && Qt.formatDateTime(custom.when, "yyyy-MM-dd HH:mm") === custom.text
                                    && custom.when - schedule.today >= 60000 && custom.when - schedule.today <= 366 * 86400000
                                onClicked: schedule.choose(custom.when)
                            }
                        }
                        Tool {
                            objectName: "scheduleRepeat"
                            text: qsTr("Repeat daily or weekly…")
                            onClicked: { schedule.close(); repeatReview.begin() }
                        }
                        Divider {}
                        Ink {
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            muted: true
                            styleName: "small"
                            text: qsTr("Plunder sends locally at the next mail check. Keep this computer awake and online with the mailbox open and unlocked. Close drafts and Preferences first.")
                        }
                    }
                }
            }
        }
    }
    Sheet {
        id: repeatReview
        objectName: "repeatReview"
        property double openedAt: 0
        readonly property var dates: {
            const start = Date.fromLocaleString(Qt.locale("C"), firstDate.text, "yyyy-MM-dd HH:mm")
            if (!firstDate.text || isNaN(start.getTime()) || Qt.formatDateTime(start, "yyyy-MM-dd HH:mm") !== firstDate.text) return []
            const times = []
            for (let i = 0; i < copies.currentIndex + 2; ++i) {
                const when = new Date(start.getTime())
                when.setDate(start.getDate() + i * (interval.currentIndex ? 7 : 1))
                if (when.getHours() !== start.getHours() || when.getMinutes() !== start.getMinutes() ||
                        when.getTime() - openedAt < 60000 || when.getTime() - openedAt > 366 * 86400000) return []
                times.push(Math.floor(when.getTime() / 1000))
            }
            return times
        }
        function begin() {
            openedAt = Date.now()
            firstDate.text = Qt.formatDateTime(schedule.morning(1), "yyyy-MM-dd HH:mm")
            copies.currentIndex = 0
            interval.currentIndex = 1
            open()
        }
        onOpened: firstDate.forceActiveFocus(Qt.TabFocusReason)
        Connections {
            target: editor.app
            function onLockedChanged() {
                if (editor.app.locked) {
                    repeatReview.close()
                    cancelSeries.close()
                    schedule.close()
                }
            }
        }
        contentItem: ColumnLayout {
            spacing: 10
            Ink { styleName: "heading"; text: qsTr("Repeat delivery") }
            Ink { visible: !!nextAction.choice; text: qsTr("After each send · %1").arg(nextAction.currentText) }
            Ink { Layout.fillWidth: true; text: qsTr("From %1 to %2").arg(editor.sender).arg(recipient.text); elide: Text.ElideRight }
            Field {
                id: firstDate
                objectName: "repeatFirstDate"
                Layout.fillWidth: true
                Accessible.name: qsTr("First send in local time")
                placeholderText: qsTr("YYYY-MM-DD HH:MM")
            }
            RowLayout {
                Select {
                    id: interval
                    Layout.fillWidth: true
                    Layout.minimumWidth: 90
                    Accessible.name: qsTr("Repeat interval")
                    model: [qsTr("Daily"), qsTr("Weekly")]
                }
                Select {
                    id: copies
                    Layout.fillWidth: true
                    Layout.minimumWidth: 100
                    Accessible.name: qsTr("Total sends")
                    model: [qsTr("2 sends"), qsTr("3 sends"), qsTr("4 sends")]
                }
            }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: repeatReview.dates.length ? repeatReview.dates.map(t => Qt.formatDateTime(new Date(t * 1000), "ddd, MMM d yyyy · h:mm AP")).join("\n") :
                    qsTr("Choose valid local times at least a minute ahead and within one year.")
            }
            Ink {
                Layout.fillWidth: true
                muted: true
                wrapMode: Text.Wrap
                text: qsTr("All listed dates use the current recipients and attachments. Keep Plunder open, unlocked and online. Missed sends run at the next mail check.")
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Tool { text: qsTr("Cancel"); onClicked: repeatReview.close() }
                Tool {
                    primary: true
                    objectName: "approveRepeats"
                    text: qsTr("Schedule all")
                    enabled: sendButton.enabled && !!editor.sender && repeatReview.dates.length >= 2
                    onClicked: {
                        const times = repeatReview.dates
                        repeatReview.close()
                        editor.sendAction("queue", false, times[0], times.slice(1))
                    }
                }
            }
        }
    }
    Sheet {
        id: cancelSeries
        contentItem: ColumnLayout {
            spacing: 12
            Ink { styleName: "heading"; text: qsTr("Cancel scheduled mail") }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("Canceled copies stay in Drafts. Messages already sending or awaiting confirmation are unchanged.")
            }
            Tool { text: qsTr("Keep schedule"); onClicked: cancelSeries.close() }
            Tool {
                text: qsTr("Cancel only this copy")
                onClicked: { cancelSeries.close(); editor.sendAction("undo-send") }
            }
            Tool {
                objectName: "cancelRemaining"
                text: qsTr("Cancel all scheduled copies")
                onClicked: { cancelSeries.close(); editor.sendAction("cancel-series") }
            }
        }
    }
    Sheet {
        id: copyReview
        objectName: "copyReview"
        property bool pending: false
        property string feedback: ""
        readonly property bool checking: !!editor.providerCopy &&
            (!editor.providerCopy.confirmed || editor.providerCopy.revision === editor.savedRevision)
        readonly property bool complete: !!recipient.text.trim() && !!subject.text.trim() && !!body.text.trim()
        closePolicy: pending ? Popup.NoAutoClose : Popup.CloseOnEscape
        onOpened: {
            feedback = ""
            closeCopy.forceActiveFocus(Qt.TabFocusReason)
        }
        onClosed: {
            feedback = ""
            pending = false
        }
        Connections {
            target: editor.app.providers
            function onMailReady(operation, account, action, result, failure) {
                if (!copyReview.pending || operation !== "draft" || account !== editor.fromId ||
                    !["publish-copy", "check-copy"].includes(action)) return
                copyReview.pending = false
                if (failure || result.id !== editor.connectedDraft?.id || result.revision !== editor.savedRevision) {
                    copyReview.feedback = qsTr("Couldn’t confirm the copy. Reopen this draft and check provider Drafts before retrying.")
                    return
                }
                const confirmed = result.copyState === "confirmed"
                editor.providerCopy = {revision: result.copyRevision, confirmed}
                copyReview.feedback = confirmed ? (result.copyRevision === editor.savedRevision
                    ? qsTr("Provider copy confirmed. Your local draft is unchanged.")
                    : qsTr("An earlier copy was confirmed. You can create a separate copy of this version."))
                    : result.copyState === "conflict" ? qsTr("The provider draft changed or disappeared. Review Drafts and Sent. No copy was created.")
                    : qsTr("Upload unconfirmed. Check again before creating another copy.")
                closeCopy.forceActiveFocus(Qt.TabFocusReason)
            }
        }
        Connections {
            target: editor.app
            function onLockedChanged() { if (editor.app.locked) copyReview.close() }
        }
        contentItem: ColumnLayout {
            spacing: 16
            Ink { styleName: "heading"; text: qsTr("Provider draft copy") }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: copyReview.checking ? qsTr("Check Drafts for the previous copy on %1.").arg(editor.fromId)
                    : qsTr("Upload a separate draft for %1, including Cc, Bcc and attachments? Nothing will be sent. Editing, deleting or sending locally leaves the provider copy in Drafts.").arg(editor.copySender)
            }
            Ink {
                objectName: "copyStatus"
                Layout.fillWidth: true
                muted: true
                wrapMode: Text.Wrap
                text: copyReview.pending ? qsTr("Contacting provider…") : copyReview.feedback ||
                    (!copyReview.checking && !copyReview.complete ? qsTr("Save a To address, subject and message first.") : "")
                visible: !!text
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Tool {
                    id: closeCopy
                    objectName: "closeCopy"
                    framed: true
                    enabled: !copyReview.pending
                    text: qsTr("Close")
                    onClicked: copyReview.close()
                }
                Tool {
                    objectName: "confirmCopy"
                    primary: true
                    text: copyReview.checking ? qsTr("Check copy") : qsTr("Create copy")
                    enabled: !copyReview.pending && editor.canUseProvider && !editor.dirty && !editor.conflict
                        && !!editor.sourceAccount?.copySender && (copyReview.checking || copyReview.complete)
                    onClicked: {
                        const d = editor.connectedDraft
                        if (!d || d.revision !== editor.savedRevision || editor.app.locked || editor.app.masked) return
                        copyReview.pending = editor.app.providers.draft(editor.fromId, {
                            action: copyReview.checking ? "check-copy" : "publish-copy",
                            sender: editor.copySender, generation: d.generation, id: d.id, revision: d.revision,
                            previousRevision: editor.providerCopy?.revision ?? null
                        })
                        if (!copyReview.pending) copyReview.feedback = qsTr("Account busy. Try again shortly.")
                    }
                }
            }
        }
    }
    Sheet {
        id: confirmDiscard
        objectName: "confirmDiscard"
        onOpened: keep.forceActiveFocus(Qt.TabFocusReason)
        onClosed: editor.leaving = false
        contentItem: ColumnLayout {
            spacing: 16
            Ink { Layout.fillWidth: true; text: editor.deleting ? qsTr("Delete this local draft?") : qsTr("Discard changes to this draft?"); styleName: "heading" }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 8
                Tool {
                    objectName: "discardDraft"
                    framed: true
                    ink: theme.colors["status-danger"]
                    text: editor.deleting ? qsTr("Delete draft") : qsTr("Discard changes")
                    enabled: !editor.discarding
                    onClicked: {
                        if (!editor.deleting) editor.discard()
                        else {
                            confirmDiscard.close()
                            editor.saving = editor.writeLocal("delete")
                            editor.saveFailed = !editor.saving
                        }
                    }
                }
                Tool { id: keep; objectName: "keepEditing"; enabled: !editor.discarding; primary: true; text: qsTr("Keep editing"); onClicked: confirmDiscard.close() }
            }
        }
    }
}
