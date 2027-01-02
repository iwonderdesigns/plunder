import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

// Keep live headers out of the editable sample model, including its shortcuts.
Pane {
    id: live
    required property var app
    required property var composer
    readonly property alias replyPane: readerPane
    property string generation: ""
    property bool drafts: false
    property bool localEditor: false
    Connections {
        target: live.composer
        function onOpened() {
            live.localEditor = !!live.composer.connectedDraft
        }
        function onClosed() {
            if (!live.localEditor) return
            live.localEditor = false
            if (live.composer.minimized) return
            if (live.visible) {
                live.refreshDue = true
                live.service.refresh()
            }
        }
    }
    function showDrafts(enabled) {
        if (busy || syncing) return
        listSelection = ""
        selectOnRefill = false
        picked = []
        field.clear()
        choosingScope = false
        queryError = false
        searchOrigin = null
        savedKey = ""
        onlyUnread = false
        query = ""
        drafts = enabled
        headers = []
        openedId = ""
        body = ""
        request("headers", "0")
    }
    function localRequest(action, value) {
        operation = "draft"
        problem = ""
        const owner = action === "open" ? openedAccount : account
        const version = action === "open" ? openedGeneration : generation
        if (!service.draft(owner, Object.assign({action, generation: version}, value))) {
            operation = ""
            problem = describe("busy")
        }
    }
    readonly property var service: app.providers
    property string account: ""
    readonly property bool unified: account === "*"
    property string openedAccount: ""
    property string openedGeneration: ""
    property var headers: []
    property int offset: 0
    property int total: 0
    property bool writable: false
    property var picked: []
    property var batches: []
    property var snapshot: new Set()
    function targetKey(m) { return JSON.stringify([m.account, m.generation, m.id]) }
    property bool stoppingBatch: false
    onPickedChanged: if (!picked.length) snapshot = new Set()
    property int confirmed: 0
    property int batchSize: 0
    property string pendingNotice: ""
    readonly property string latestBatch: reversible[0]?.undo?.batch ?? ""
    onLatestBatchChanged: if (bulkToast.visible && bulkToast.batch !== latestBatch) bulkToast.hide()
    onSelectingChanged: {
        if (selecting) bulkToast.hide()
        else if (refreshDue) Qt.callLater(ensure)
    }
    Toast {
        id: bulkToast
        parent: live
        z: 5
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.rightMargin: 24
        anchors.bottomMargin: 88
        width: Math.min(implicitWidth, parent.width - 48)
        property string batch: ""
        undoText: qsTr("Undo %1").arg(live.undoCount)
        undoName: "bulkToastUndo"
        undoEnabled: live.canUndoBulk && batch === live.latestBatch
        onUndo: {
            hide()
            live.undoBulk()
        }
    }
    Toast {
        objectName: "macroProgress"
        undoName: "macroProgressUndo"
        parent: live
        z: 5
        anchors.right: bulkToast.right
        anchors.bottom: bulkToast.bottom
        width: Math.min(implicitWidth, parent.width - 48)
        visible: live.macroBatch && live.editingBatch && !bulkToast.visible && !feedback.visible
        text: qsTr("Applying macro · %1 of %2 complete").arg(live.confirmed + live.batchProcessed).arg(live.batchSize)
    }
    function announceBatch() {
        const token = pendingNotice
        pendingNotice = ""
        if (!token || token !== latestBatch || !visible || !undoCount || !undoLabel || selecting) return
        bulkToast.batch = token
        bulkToast.show(qsTr("%1 · %2 of %3 reversible").arg(undoLabel).arg(undoCount).arg(batchSize), true)
    }
    readonly property var reversible: (service?.accounts ?? []).filter(row => row.undo?.ids?.length && row.generation)
    readonly property int undoCount: reversible.reduce((n,row) => n + row.undo.ids.length, 0)
    readonly property string undoLabel: {
        switch (reversible[0]?.undo?.action) {
        case "inbox": return qsTr("Archive")
        case "unread": return qsTr("Mark as read")
        case "read": return qsTr("Mark as unread")
        case "unstar": return qsTr("Star")
        case "star": return qsTr("Remove star")
        default: return ""
        }
    }
    readonly property bool canUndoBulk: visible && !busy && !service?.editBusy &&
        !selecting && !drafts && !localEditor && !!latestBatch && !!undoLabel &&
        reversible.every(r => (unified || r.account === account) &&
            r.undo.batch === latestBatch && r.undo.action === reversible[0].undo.action)
    readonly property string undoTitle: qsTr("Undo %1 (%2) · %3").arg(undoLabel).arg(undoCount)
        .arg(reversible.map(r => r.account).join(", "))
    function undoBulk() {
        if (!canUndoBulk) return
        const groups = []
        for (const row of reversible) {
            const receipt = row.undo
            for (let i = 0; i < receipt.ids.length; i += 100) {
                groups.push({account: row.account, change: {generation: row.generation,
                    action: receipt.action, undoBatch: receipt.batch, ids: receipt.ids.slice(i, i + 100)}})
            }
        }
        startBatch(groups, undoCount)
    }
    property int anchorIndex: -1
    readonly property bool selecting: picked.length > 0
    readonly property bool allOnPage: selecting && headers.every(m => isPicked(m))
    readonly property bool editingBatch: batches.length > 0
    readonly property bool batchWritable: selecting && picked.every(m => m.writable && !m.pending)
    readonly property bool batchArchive: batchWritable && picked.every(m => m.inbox && !m.trash && (m.gmail || m.canArchive))
    // Explain a blocked selection without silently dropping any targets.
    readonly property string archiveBlock: {
        const rows = selecting ? picked : archiveTarget ? [archiveTarget] : []
        const blocked = rows.find(m => !m.writable || m.pending ||
            (!m.gmail && !m.canArchive) || m.trash || (selecting && !m.inbox))
        if (!blocked || drafts || editingBatch) return ""
        const owner = service?.accounts.find(a => a.account === blocked.account)
        if (blocked.pending) return qsTr("A change is pending. Sync the account before archiving.")
        if (owner?.status === "revoked" || owner?.status === "disconnected")
            return qsTr("Sign in to %1 to archive messages.").arg(blocked.account)
        if (selecting && (!blocked.inbox || blocked.trash))
            return qsTr("Select only Inbox messages to archive them together.")
        if (blocked.trash || (!blocked.inbox && folder !== "archive" && !blocked.gmail && !blocked.canArchive)) return ""
        if (!blocked.writable)
            return qsTr("%1 is read-only. Choose Allow edits in Accounts to move messages.").arg(blocked.account)
        if (owner?.archiveHelp === "show-all-mail")
            return qsTr("In Gmail settings, show All Mail in IMAP, then sync %1.").arg(blocked.account)
        if (owner?.archiveHelp === "check-archive")
            return qsTr("Check the Archive folder and IMAP MOVE support for %1.").arg(blocked.account)
        return qsTr("No archive destination for %1. Sync to refresh folders.").arg(blocked.account)
    }
    // Archive needs only a header. Never infer a target from an unfocused
    // list, a different open message or a page being replaced by a filter.
    readonly property var archiveTarget: {
        if (drafts || selecting || editingBatch || !current?.generation || !current.id || !current.account) return null
        if (hasQueuedEdits) {
            // Cross-folder views may retain a moved row. Repeated E must
            // never restore the message we just archived.
            if (!canNavigate || !pendingMove || pendingMove.groups.some(g => g.key === targetKey(current))) return null
        } else if (pendingMove || (operation && operation !== "read" &&
                   !(operation === "headers" && refreshingPage))) return null
        if (!openedId) return list.activeFocus ? current : null
        return current.id === openedId && current.account === openedAccount &&
            current.generation === openedGeneration ? current : null
    }
    readonly property bool canRequestArchive: selecting ? canRequestBatchArchive :
        !!archiveTarget && (canArchive || !!archiveBlock)
    readonly property bool canRequestBatchArchive: !busy && !service?.editBusy && selecting &&
        (batchArchive || !!archiveBlock)
    readonly property bool batchTrash: batchWritable && picked.every(m => !m.trash && (m.gmail || m.canTrash))
    function matches(a, b) {
        return a.account === b.account && a.id === b.id && a.generation === b.generation
    }
    function isPicked(row) { return picked.some(m => matches(m, row)) }
    readonly property bool canSelect: canNavigate && !pendingMove && !activeWriter && !drafts && headers.length > 0
    readonly property bool canSelectAll: canSelect && list.visible && !field.activeFocus && !news.activeFocus
    function prepareSelection() {
        if (operation === "read") stopReading()
        listSelection = ""
        openedId = ""
        body = ""
        problem = ""
    }
    function selectRow(index, range, checkbox = false) {
        if (!canSelect || !headers[index]) return
        const target = headers[index]
        if (!selecting) {
            anchorIndex = Math.max(0, list.currentIndex)
            if (!checkbox && !range && current && index !== anchorIndex && (messageOpen || listSelection))
                picked = [current]
        }
        prepareSelection()
        if (range) picked = headers.slice(Math.min(index, anchorIndex), Math.max(index, anchorIndex) + 1)
        else {
            anchorIndex = index
            picked = isPicked(target) ? picked.filter(m => !matches(m,target)) : picked.concat([target])
        }
        list.currentIndex = index
        list.positionViewAtIndex(index,ListView.Contain)
        reveal()
    }
    function selectMatches() {
        if (busy || service.editBusy || drafts || !selecting || total > 5000) return
        problem = ""
        if (service.browse(account, Object.assign(browseOptions(0), {selection: true})))
            operation = "selection"
    }
    function selectPage() {
        if (!canSelect) return
        if (!allOnPage) {
            prepareSelection()
            anchorIndex = list.currentIndex
            // Keep any off-page results already selected through Select all matches.
            const page = new Set(headers.map(m => targetKey(m)))
            picked = headers.concat(picked.filter(m => !page.has(targetKey(m))))
        }
        reveal()
    }
    function bulk(action, tag = "") {
        if (action === "archive" && canRequestBatchArchive && !batchArchive) {
            feedback.post(archiveBlock, true)
            return
        }
        if (busy || !selecting || service.editBusy || (action !== "label" && !batchWritable)) return
        if ((action === "archive" && !batchArchive) || (action === "trash" && !batchTrash)) return
        const groups = []
        const token = service.draftId()
        for (const row of picked) {
            let group = groups.find(g => g.account === row.account && g.change.ids.length < 100)
            if (!group) {
                group = {account: row.account, change: {generation: row.generation, ids: []}}
                if (action === "label") group.change.label = tag
                else {
                    group.change.action = action
                    group.change.batch = token
                }
                groups.push(group)
            }
            if (!row.generation || group.change.generation !== row.generation || (!snapshot.has(targetKey(row)) && !headers.some(m => matches(m,row)))) {
                problem = qsTr("Selection changed. Reload the list and select again.")
                return
            }
            group.change.ids.push(row.id)
        }
        startBatch(groups, picked.length)
    }
    property bool macroBatch: false
    function startBatch(groups, count) {
        macroBatch = groups[0].change.action === "macro"
        feedback.reset()
        stoppingBatch = false
        pendingNotice = groups[0].change.batch ?? ""
        batchSize = count
        batches = groups
        picked = []
        anchorIndex = -1
        confirmed = 0
        problem = ""
        nextBatch()
        if (editingBatch && !groups[0].change.undoBatch) previewMove(groups)
    }
    function nextBatch() {
        const group = batches[0]
        batchProcessed = 0
        if (!submitEdit(group.account, group.change)) finishBatch(true)
    }
    function finishBatch(failed, confirmedIndexes = []) {
        editError = failed ? qsTr("Confirmed %1 of %2. Sync to check the remaining messages before retrying.").arg(confirmed + batchProcessed).arg(batchSize) : ""
        if (!failed && stoppingBatch && confirmed < batchSize)
            editError = qsTr("Stopped after %1 of %2. Remaining messages were skipped.").arg(confirmed).arg(batchSize)
        if (macroBatch) {
            if (failed)
                editError = qsTr("Macro stopped. Confirmed %1 of %2. Earlier steps may have completed. Sync before retrying.").arg(confirmed + batchProcessed).arg(batchSize)
            else if (confirmed === batchSize && !pendingNotice)
                feedback.post(qsTr("Macro applied to %1 messages").arg(confirmed), false)
            macroBatch = false
        }
        finishMove(failed || stoppingBatch, confirmedIndexes)
        batches = []
        picked = []
        refreshDue = true
        service.refresh()
    }
    // A cached account may predate IMAP role discovery. Let the first
    // page render, then check each eligible connection only once per window.
    property var checkedArchives: []
    readonly property var archiveCandidate: service?.accounts.find(a =>
        a.provider === "imap" && a.status === "connected" && a.writable && a.generation &&
        a.archiveHelp && a.policy?.mode !== "manual" &&
        !checkedArchives.includes(JSON.stringify([a.account, a.generation])))
    Timer {
        interval: 350
        running: live.visible && live.app.visible && !live.app.locked && !live.app.settingsOpen &&
                 !live.localEditor && !live.popupOpen && !live.busy && !live.selecting &&
                 !live.service?.busy && !!live.archiveCandidate
        onTriggered: {
            const a = live.archiveCandidate
            if (a && live.service.discoverArchive(a.account, a.generation))
                live.checkedArchives = live.checkedArchives.concat(JSON.stringify([a.account, a.generation]))
        }
    }
    property string editError: ""
    property string operation: ""
    property int processed: 0
    property int batchProcessed: 0
    property bool restartRead: false
    property bool refreshDue: false
    property string problem: ""
    onProblemChanged: if (problem && visible) feedback.post(problem, true)
    FeedbackToast {
        id: feedback
        objectName: "liveProblem"
        parent: live
        z: 5
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.rightMargin: 24
        anchors.bottomMargin: 88
        width: Math.min(implicitWidth, parent.width - 48)
        paused: bulkToast.visible
    }
    property string status: ""
    onStatusChanged: {
        if (visible && ["disconnected", "revoked"].includes(status))
            feedback.post(qsTr("Sign in again to sync. Downloaded mail is still available."), true)
    }
    property string replyAddress: ""
    property string copies: ""
    property string replyIdentity: ""
    property bool showAddress: false
    readonly property int position: list.currentIndex
    // Foreground downloads and mailbox writes have independent lifetimes.
    readonly property bool activeWriter: editingBatch || runningMacro || hasQueuedEdits
    readonly property bool readerBusy: !!operation || !!service?.foregroundBusy
    readonly property bool canNavigate: !operation || operation === "read"
    function step(delta) {
        if (!canNavigate) return
        const index = list.currentIndex + delta
        if (index < 0 || index >= list.count) return
        if (selecting || drafts || (narrow && !openedId)) {
            listSelection = ""
            list.currentIndex = index
            list.positionViewAtIndex(index, ListView.Contain)
            reveal()
        } else read(index)
    }
    property string body: ""
    property var files: []
    property var newsletterData: null
    property string htmlUrl: ""
    property bool refreshHtml: false
    property int imageCount: 0
    property int shownImages: 0
    property bool loadingImages: false
    function loadImages(once) {
        if (!htmlUrl || !imageCount || shownImages || readerBusy || !visible || app.locked || !openedId) return
        loadingImages = true
        operation = "read"
        processed = 0
        problem = ""
        if (!service.requestImages(openedAccount, openedId, openedGeneration, once)) {
            operation = ""
            loadingImages = false
            if (once) problem = describe("busy")
        }
    }
    function releaseDocument() {
        if (htmlUrl) service.releaseHtml(htmlUrl)
        htmlUrl = ""
        imageCount = 0
        shownImages = 0
        loadingImages = false
        refreshHtml = false
    }
    Component.onDestruction: if (service) releaseDocument()
    property bool extracted: false
    property bool legacy: false
    property int savingPart: 0
    property int savedPart: 0
    property bool picking: false
    onBodyChanged: if (!body) {
        awaitingDisplay = false
        files = []
        releaseDocument()
        newsletterData = null
        extracted = false
        legacy = false
        savedPart = 0
        savingPart = 0
    }
    WebDavSheet {
        id: webDav
        mailbox: live
        onFinished: (message, failed) => feedback.post(message, failed)
    }
    Sheet {
        id: thumbnail
        objectName: "liveAttachmentPreview"
        property string filename: ""
        property int part: 0
        function show(file) {
            if (!live.openedId || live.app.locked || live.readerBusy) return
            filename = file.name
            part = file.part
            live.operation = "preview-part"
            if (!live.service.previewPart(live.openedAccount, {id: live.openedId,
                    generation: live.openedGeneration, part})) {
                live.operation = ""
                feedback.post(live.describe("busy"), true)
            }
        }
        onClosed: photo.source = ""
        Connections {
            target: live.app
            function onLockedChanged() { if (live.app.locked) thumbnail.close() }
        }
        contentItem: ColumnLayout {
            spacing: 12
            Ink { Layout.fillWidth: true; text: thumbnail.filename; styleName: "heading"; elide: Text.ElideMiddle }
            Image {
                id: photo
                objectName: "attachmentThumbnail"
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(320, thumbnail.parent.height - 180)
                fillMode: Image.PreserveAspectFit
                cache: false
                Accessible.name: thumbnail.filename
            }
            Tool { Layout.alignment: Qt.AlignRight; text: qsTr("Close"); framed: true; onClicked: thumbnail.close() }
        }
    }
    function saveFile(file) {
        if (!openedId || readerBusy || picking) return
        const id = openedId, owner = openedAccount, version = openedGeneration
        picking = true
        const path = service.exportPath(file.name)
        picking = false
        if (!path || !visible || !app.visible || app.locked || openedId !== id ||
                owner !== openedAccount || version !== openedGeneration) return
        operation = "save-part"
        processed = 0
        problem = ""
        savingPart = file.part
        if (!service.savePart(owner, {id, generation: version, path, part: file.part})) {
            operation = ""
            savingPart = 0
            problem = describe("busy")
        }
    }
    readonly property bool canRespond: !composer.minimized && !selecting && !drafts && !!body && !!openedId &&
        current?.id === openedId && current.account === openedAccount && current.generation === openedGeneration
    function respond(kind) {
        if (!canRespond) return
        const forward = kind === "forward"
        const subject = current.subject ?? ""
        const prefix = forward ? (/^fwd:/i.test(subject) ? "" : "Fwd: ") : (/^re:/i.test(subject) ? "" : "Re: ")
        localEditor = true
        composer.local(openedAccount, openedGeneration, {
            reply: !forward,
            seed: forward ? qsTr("Forward") : kind === "all" ? qsTr("Reply all") : qsTr("Reply"),
            content: { recipient: forward ? "" : replyAddress, cc: kind === "all" ? copies : "",
                identity: forward ? "" : replyIdentity,
                forward: forward && (files.length || legacy || current.attachment)
                    ? {id: openedId, generation: openedGeneration, files} : null,
                format: "plain", subject: prefix + subject,
                body: "\n\n" + body.split("\n").map(line => "> " + line).join("\n") }
        })
    }
    readonly property alias rowView: list
    function completionText(message) {
        const when = Qt.formatDateTime(new Date(message.completed * 1000), "MMM d, h:mm AP")
        const label = message.byReply ? qsTr("Reply received · %1").arg(when) : qsTr("Completed · %1").arg(when)
        return message.completionCount > 1 ? qsTr("%1 · %2 times").arg(label).arg(message.completionCount) : label
    }
    // What a list row shows for a stored header.
    function rowMessage(modelData) {
        if (!modelData) return null
        return Object.assign({}, modelData, {
            location: (folder === "all" || inThread) && !drafts
                ? (modelData.trash ? qsTr("Trash") : modelData.inbox ? qsTr("Inbox") : "") : "",
            unread: !!modelData.unread && !live.viewed(modelData),
            attachment: !!modelData.attachment || (modelData.account === live.openedAccount &&
                modelData.id === live.openedId && live.files.length > 0),
            time: modelData.completed ? live.day(modelData.completed) || live.clock(modelData.completed) :
                  live.day(modelData.received) || live.clock(modelData.received),
            preview: modelData.filenames || (modelData.completed ? live.completionText(modelData) :
                     modelData.waiting ? qsTr("Waiting for reply · %1").arg(Qt.formatDateTime(new Date(modelData.reminder*1000),"MMM d, h:mm AP")) :
                     modelData.reminder ? qsTr("Follow up · %1").arg(Qt.formatDateTime(new Date(modelData.reminder*1000),"MMM d, h:mm AP")) :
                     modelData.wake ? qsTr("Snoozed until %1").arg(Qt.formatDateTime(new Date(modelData.wake*1000),"MMM d, h:mm AP")) :
                     modelData.submission === "scheduled" && modelData.scheduleAt ?
                        (modelData.seriesTotal ? qsTr("%1 of %2 · ").arg(modelData.position).arg(modelData.seriesTotal) : "") +
                        Qt.formatDateTime(new Date(modelData.scheduleAt * 1000), "MMM d, h:mm AP") + " · " + modelData.account :
                     modelData.submission === "scheduled" ? qsTr("Scheduled · %1").arg(modelData.account) :
                     modelData.submission === "queued" ? qsTr("Queued · %1").arg(modelData.account) :
                     modelData.submission === "held" ? qsTr("Held for review · %1").arg(modelData.account) :
                     modelData.submission === "subject-required" ? qsTr("Subject required · %1").arg(modelData.account) :
                     modelData.submission === "blocked" ? qsTr("Not sent · %1").arg(modelData.account) :
                     modelData.submission === "rejected" ? qsTr("Rejected · %1").arg(modelData.account) :
                     modelData.submission === "uncertain" ? qsTr("Check Sent · %1").arg(modelData.account) :
                     modelData.recovered ? qsTr("Recovery copy") : modelData.preview ?? "")
        })
    }
    property string openedId: ""
    // A list-only window can select a replacement without opening its body.
    property string listSelection: ""
    property bool selectOnRefill: false
    readonly property var current: {
        const row = headers[list.currentIndex]
        return row?.unread && viewed(row) ? Object.assign({}, row, {unread: false}) : row ?? null
    }
    readonly property bool narrow: app.narrow
    readonly property bool listShown: !narrow || !openedId
    readonly property bool messageOpen: !!openedId && !selecting && !drafts
    readonly property bool readingNow: operation === "read" || !listShown
    readonly property bool showsActivity: busy || syncing
    readonly property string viewName: inThread ? qsTr("Conversation") : folder === "all" && unified ?
        (app.focusedAccount ? qsTr("Focused mail") : qsTr("All downloaded mail")) : folder === "notification" ? qsTr("New mail") : app.views.find(v => v.key === route)?.name ?? account
    // Times read like the sample mailbox: a clock today, then a day, then a date.
    property double today: midnight()
    function midnight(offset = 0) {
        const now = new Date()
        return new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset).getTime()
    }
    function day(seconds) {
        const date = new Date(seconds * 1000)
        const start = new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime()
        if (start === today) return ""
        if (start === midnight(-1)) return qsTr("Yesterday")
        return Qt.formatDateTime(date, date.getFullYear() === new Date(today).getFullYear() ? "MMM d" : "MMM d, yyyy")
    }
    function clock(seconds) { return Qt.formatDateTime(new Date(seconds * 1000), "h:mm AP") }
    readonly property bool syncing: !!service?.syncing
    readonly property bool busy: !!operation || !!pendingMove || activeWriter
    readonly property int checkedHeaders: service?.checkedHeaders ?? 0
    readonly property string syncStatus: {
        const detail = service?.syncDetail
        const name = detail?.generation ? service.accounts.find(a => a.generation === detail.generation)?.account : ""
        const count = detail?.generation ? (detail.checked ?? 0) : checkedHeaders
        let status = count === 1 ? qsTr("Checked 1 header") :
            count ? qsTr("Checked %1 headers").arg(count) : qsTr("Syncing…")
        if (detail?.estimate > count) {
            status = qsTr("Checked %1 of about %2 headers").arg(count).arg(detail.estimate)
            if (detail.minutes > 0)
                status += qsTr(" · about %1 min left").arg(detail.minutes)
        }
        return name ? qsTr("%1 · %2").arg(name).arg(status) : status
    }
    // The background worker keeps the view from the start of this sync.
    // Ignore its pages while browsing another account, folder, filter or offset.
    property string syncViewKey: ""
    // Streamed pages have no edit revision. After a move settles, use the
    // rest of this sync's notifications to read the latest committed page.
    property bool refreshSyncPages: false
    onSyncingChanged: {
        syncViewKey = syncing ? JSON.stringify(syncView()) : ""
        refreshSyncPages = false
    }
    property var notificationTargets: []
    property bool openNotification: false
    function browseOptions(start) {
        const options = {folder, query:inThread ? JSON.stringify(threadSource) : query, unread: onlyUnread, offset: start}
        if (folder === "notification") options.targets = notificationTargets
        return options
    }
    function syncView() {
        if (!visible || !account || drafts || selecting) return {}
        // Never let a normal streamed inbox page replace a notification batch.
        if (folder === "notification") return {account, folder: "inbox", query: "", unread: false, offset: 0}
        return Object.assign({account}, browseOptions(offset))
    }
    padding: 0
    background: Rectangle {
        color: theme.colors["surface-window"]
        TitleDrag { app: live.app }
    }

    property string folder: "all"
    readonly property bool editingNote: privateNote.visible && privateNote.dirty
    PrivateNoteSheet {
        id: privateNote
        mailbox: live
        onFinished: (message, failed) => feedback.post(message, failed)
    }
    DraftReviewSheet {
        id: draftReview
        mailbox: live
        onFinished: (message, failed) => feedback.post(message, failed)
    }
    MacroSheet {
        id: macros
        mailbox: live
        onNotice: (text, error) => feedback.post(text, error)
    }
    SmartFoldersSheet {
        id: smart
        mailbox: live
        onApplyFilter: (query, unread) => {
            field.text = query
            live.filter(unread)
        }
    }
    property string savedKey: ""
    readonly property var savedFolder: savedKey && folder === "all" && !drafts ?
        app.savedFolders.find(f => f.key === savedKey && f.account === account &&
            f.filter.query === query && f.filter.unread === onlyUnread) : null
    // Keep the picker in place as focus passes from the field to the button.
    property bool choosingScope: false
    property bool queryError: false
    property var searchOrigin: null
    property var threadSource: null
    property var threadOrigin: null
    property var restoreCursor: null
    readonly property bool inThread: folder === "conversation" && !drafts
    readonly property bool canExpand: folder !== "all" || (!unified && (service?.accounts.length ?? 0) > 1)
    readonly property string scopeName: folder !== "all" ? viewName : !unified ? qsTr("All mail · %1").arg(account)
        : app.focusedAccount ? qsTr("Focused mail") : qsTr("All downloaded mail")
    function identity(row) {
        return row ? {account:row.account, generation:row.generation, id:row.id} : null
    }
    function currentLocation() {
        return {account, folder, scopeName, savedKey, query, unread:onlyUnread, offset, targets:notificationTargets,
                cursor:identity(current), origin:searchOrigin}
    }
    function returnTo(place) {
        if (place) begin(place.account, place.folder, place.targets, true, place)
    }
    function expandSearch() {
        const origin = searchOrigin ?? Object.assign(currentLocation(), {query:"", unread:false, savedKey:"", offset:query ? 0 : offset})
        const name = service.accounts.length === 1 && !app.focusedAccount ? service.accounts[0].account : "*"
        begin(name, "all", [], false, {query:field.text.trim(), unread:onlyUnread, origin})
    }
    function clearSearch() {
        choosingScope = false
        if (searchOrigin) returnTo(searchOrigin)
        else {
            field.clear()
            filter(false)
        }
        reveal()
    }
    // begin() cancels a refresh of this page. A new filter or page, however,
    // is replacing the rows and must finish before they can be used.
    readonly property bool canOpenConversation: !inThread && !activeWriter && !selecting &&
        (canNavigate || (operation === "headers" && refreshingPage))
    function conversation(row) {
        if (!row || !canOpenConversation) return
        const origin = currentLocation()
        origin.cursor = identity(row)
        begin(account, "conversation", [], false, {source:identity(row), threadOrigin:origin})
    }
    function rowAvailable(row, localLabel = false) {
        return !!row?.id && !!row.generation && !drafts && !selecting && !editingBatch &&
            (canNavigate || (operation === "headers" && refreshingPage)) &&
            (!hasQueuedEdits || !!pendingMove) && !pendingMove?.groups.some(g => g.key === targetKey(row) &&
                !(localLabel && ["star", "unstar"].includes(g.change.action)))
    }
    function rowWritable(row) { return rowAvailable(row) && !!row.writable && !row.pending }
    readonly property bool canStarTarget: rowWritable(archiveTarget)
    function starRow(row) {
        if (rowWritable(row)) enqueueEdit(row, {action:row.starred ? "unstar" : "star"})
    }
    property var menuTarget: null
    readonly property var menuRow: menuTarget ? headers.find(m => matches(m, menuTarget)) : null
    function showRowMenu(row, point) {
        if (drafts || selecting || !row) return
        menuTarget = identity(row)
        rowActions.popup(point.x, point.y)
    }
    function menuEdit(action) {
        if (rowWritable(menuRow)) enqueueEdit(menuRow, {action})
    }
    ActionMenu {
        id: rowActions
        objectName: "rowActions"
        ActionItem {
            text: live.menuRow?.starred ? qsTr("Remove star") : qsTr("Star message")
            glyph: "star"
            enabled: live.rowWritable(live.menuRow)
            onTriggered: live.starRow(live.menuRow)
        }
        ActionItem {
            readonly property bool unread: !!live.menuRow?.unread && !live.viewed(live.menuRow)
            text: unread ? qsTr("Mark as read") : qsTr("Mark as unread")
            glyph: "mail"
            enabled: live.rowWritable(live.menuRow)
            onTriggered: live.menuEdit(unread ? "read" : "unread")
        }
        ActionItem {
            objectName: "rowMove"
            text: qsTr("Move to…")
            glyph: "folder"
            enabled: live.rowWritable(live.menuRow) && !!(live.menuRow.gmail || live.menuRow.canTrash ||
                     (live.menuRow.canArchive && !live.menuRow.trash))
            onTriggered: moveMenu.popup(rowActions.x, rowActions.y)
        }
        ActionItem {
            text: qsTr("Local label…")
            glyph: "tag"
            enabled: live.rowAvailable(live.menuRow, true)
            onTriggered: rowLabels.popup(rowActions.x, rowActions.y)
        }
        ActionItem {
            objectName: "rowConversation"
            text: qsTr("Show conversation")
            visible: !live.inThread && (live.menuRow?.conversationCount ?? 0) > 1
            height: visible ? implicitHeight : 0
            enabled: visible && live.canOpenConversation
            onTriggered: live.conversation(live.menuRow)
        }
    }
    ActionMenu {
        id: moveMenu
        objectName: "moveMessage"
        ActionItem { text: qsTr("Syncs with account"); enabled: false }
        ActionItem {
            text: live.menuRow?.inbox ? qsTr("Archive") : qsTr("Inbox")
            glyph: live.menuRow?.inbox ? "archive" : "inbox"
            enabled: live.rowWritable(live.menuRow) && !live.menuRow.trash && !!(live.menuRow.gmail || live.menuRow.canArchive)
            onTriggered: live.menuEdit(live.menuRow.inbox ? "archive" : "inbox")
        }
        ActionItem {
            text: live.menuRow?.trash ? qsTr("Remove from Trash") : qsTr("Trash")
            glyph: live.menuRow?.trash ? "undo-2" : "trash-2"
            enabled: live.rowWritable(live.menuRow) && !!(live.menuRow.gmail || live.menuRow.canTrash)
            onTriggered: live.menuEdit(live.menuRow.trash ? "untrash" : "trash")
        }
    }
    ActionMenu {
        id: rowLabels
        ActionItem { text: qsTr("Only on this device"); enabled: false }
        Repeater {
            model: live.app.labels
            ActionItem {
                required property var modelData
                text: modelData.name
                glyph: "tag"
                glyphInk: theme.colors["hue-" + modelData.hue]
                enabled: live.rowAvailable(live.menuRow, true)
                chosen: live.menuRow?.label === modelData.name
                onTriggered: live.enqueueEdit(live.menuRow, {label:modelData.name})
            }
        }
        ActionItem {
            text: qsTr("Remove local label")
            enabled: live.rowAvailable(live.menuRow, true) && !!live.menuRow.label
            onTriggered: live.enqueueEdit(live.menuRow, {label:""})
        }
    }
    property string query: ""
    property bool onlyUnread: false
    readonly property bool searchFocused: field.activeFocus
    readonly property bool completedView: folder === "follow-ups-completed"
    readonly property bool waitingView: folder === "waiting-for"
    readonly property bool notesView: ["notes", "tasks", "tasks-done"].includes(folder)
    readonly property bool attachmentView: ["attachments","attachments-images","attachments-local"].includes(folder)
    readonly property string route: savedFolder ? savedKey : folder === "inbox" ? "provider:*" : attachmentView ? "live:attachments" : notesView ? "live:notes" : completedView || waitingView ? "live:follow-ups" : unified ? "live:" + folder : "provider:" + account
    readonly property bool canEdit: canLabel && !!current?.writable && !current.pending
    readonly property bool canArchive: !!archiveTarget?.writable && !archiveTarget.pending &&
        (!!archiveTarget.gmail || !!archiveTarget.canArchive) && !archiveTarget.trash
    readonly property bool canTrash: rowWritable(archiveTarget) && (!!archiveTarget.gmail || !!archiveTarget.canTrash) && !archiveTarget.trash
    readonly property var sender: unified ? (current ?? service?.accounts[0]) : {account, generation}
    readonly property bool canCompose: !selecting && !!sender?.generation && operation !== "draft" && !composer.minimized
    function newDraft() {
        if (!canCompose) return
        localEditor = true
        composer.local(sender.account, sender.generation, null)
    }
    readonly property var reminderAccount: service?.accounts.find(a =>
        a.account === openedAccount && a.generation === openedGeneration)
    readonly property string reminderScope: reminderAccount?.reminderScope ?? ""
    property var announcedReminders: []
    Sheet {
        id: followUp
        objectName: "liveFollowUpSheet"
        property var commands: []
        readonly property var command: commands[tracking.currentIndex - 1] ?? null
        property var message: null
        property string scope: ""
        readonly property bool ready: !!message && live.canLabel && !live.service.busy &&
            live.matches(live.current, message) && live.reminderScope === scope &&
            live.current.reminder === message.reminder && !live.app.locked && live.visible &&
            (!command || (live.current.label === message.label && live.reminderAccount?.followUpCommands?.some(
                c => c.id === command.id && c.label === command.label && c.waiting === command.waiting && c.route === command.route)))
        function begin() {
            if (!live.canLabel || !live.reminderScope) return
            message = live.current
            scope = live.reminderScope
            commands = live.reminderAccount?.followUpCommands ?? []
            tracking.currentIndex = 0
            waiting.checked = !!message.waiting
            delay.currentIndex = 0
            open()
        }
        function save(seconds) {
            if (!ready) return
            const request = {action:"follow-up", generation:message.generation, id:message.id,
                scope, waiting:waiting.checked, previous:message.reminder ?? 0, due:seconds ? Math.floor(Date.now()/1000)+seconds : 0}
            if (command && seconds) {
                request.command = command
                request.previousLabel = message.label ?? ""
                request.waiting = command.waiting
                request.approved = true
            }
            close()
            live.operation = "manage"
            live.service.manage(live.openedAccount, request)
        }
        onOpened: delay.forceActiveFocus(Qt.TabFocusReason)
        onClosed: message = null
        Connections {
            target: live.app
            function onLockedChanged() { if (live.app.locked) followUp.close() }
        }
        contentItem: ColumnLayout {
            spacing: 12
            Ink { styleName: "heading"; text: qsTr("Follow up") }
            Ink { Layout.fillWidth: true; text: followUp.message?.subject || qsTr("(No subject)") }
            Ink {
                Layout.fillWidth: true
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Allow Follow-ups to use this message’s sender, subject and date once to save a local reminder for %1. The message stays in place.").arg(followUp.message?.account ?? "")
            }
            Ink {
                Layout.fillWidth: true
                visible: !!followUp.message?.completed
                wrapMode: Text.Wrap
                text: visible && followUp.message ? qsTr("%1. Previously due %2.").arg(live.completionText(followUp.message))
                    .arg(Qt.formatDateTime(new Date(followUp.message.previousDue * 1000), "MMM d, yyyy, h:mm AP")) : ""
            }
            Ink {
                visible: !!followUp.message?.reminder
                text: qsTr("Current reminder · %1").arg(Qt.formatDateTime(new Date((followUp.message?.reminder ?? 0)*1000),"MMM d, h:mm AP"))
            }
            Select {
                id: tracking
                objectName: "followUpCommand"
                visible: followUp.commands.length > 0
                Accessible.name: qsTr("Tracking command")
                Layout.fillWidth: true
                model: [qsTr("Reminder only")].concat(followUp.commands.map(c => qsTr("Track · %1").arg(c.label)))
            }
            Select {
                id: delay
                Accessible.name: qsTr("Remind me")
                Layout.fillWidth: true
                model: [qsTr("In one hour"), qsTr("In 24 hours"), qsTr("In one week")]
            }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                visible: !!followUp.command
                text: visible && followUp.command ? (followUp.message?.label
                    ? qsTr("Replace %1 with %2 and add to Waiting for on this computer.").arg(followUp.message.label).arg(followUp.command.label)
                    : qsTr("Apply %1 and add to Waiting for on this computer.").arg(followUp.command.label)) : ""
            }
            RowLayout {
                visible: !followUp.command
                Layout.fillWidth: true
                Ink { Layout.fillWidth: true; text: qsTr("Show in Waiting for") }
                SettingSwitch {
                    id: waiting
                    Layout.preferredWidth: 44
                    objectName: "trackWaiting"
                    Accessible.name: qsTr("Show in Waiting for")
                }
            }
            RowLayout {
                Tool {
                    visible: !!followUp.message?.reminder && !followUp.command
                    enabled: followUp.ready
                    text: qsTr("Mark complete")
                    onClicked: followUp.save(0)
                }
                Item { Layout.fillWidth: true }
                Tool { text: qsTr("Cancel"); onClicked: followUp.close() }
                Tool {
                    objectName: "liveSetReminder"
                    primary: true
                    enabled: followUp.ready
                    text: followUp.command ? qsTr("Apply and remind") : qsTr("Set reminder")
                    onClicked: followUp.save([3600,86400,604800][delay.currentIndex])
                }
            }
        }
    }
    readonly property bool popupOpen: rowActions.visible || moveMenu.visible || rowLabels.visible || scopeMenu.visible || macros.visible || webDav.visible || thumbnail.visible || privateNote.visible || draftReview.visible || followUp.visible || smart.visible || labels.visible || more.visible || later.visible || picking
    Timer {
        interval: 30000
        running: live.visible && live.app.visible && !live.app.locked
        repeat: true
        onTriggered: {
            live.today = live.midnight()
            if (live.busy || live.service.busy || live.localEditor || live.selecting || live.popupOpen) return
            const due = live.app.unifiedAccounts.filter(a => a.nextReminder && a.nextReminder <= Date.now()/1000)
                .map(a => JSON.stringify([a.account, a.generation, a.nextReminder]))
            if (!live.app.mailJob && due.some(key => !live.announcedReminders.includes(key)))
                feedback.post(qsTr("A reminder is due. Open Follow-ups to review it."), false)
            live.announcedReminders = due
            if (live.service.accounts.some(a => a.nextWake && a.nextWake <= Date.now()/1000))
                live.service.refresh()
        }
    }
    function snooze(seconds) {
        if (busy || syncing || !canLabel || !current.inbox || current.trash) return
        operation = "manage"
        service.manage(openedAccount,{action:"snooze",generation:openedGeneration,id:openedId,
            previous:current.wake ?? 0, due: seconds ? Math.floor(Date.now()/1000)+seconds : 0})
    }
    readonly property bool canLabel: !!openedId && !!current && !editingBatch &&
        openedId === current.id && openedAccount === current.account && openedGeneration === current.generation &&
        (hasQueuedEdits ? !!pendingMove && !operation && !pendingMove.groups.some(g => g.key === targetKey(current))
                   : !busy && !service?.editBusy)
    // A local label can follow a pending star on the same message. Keep
    // the stricter canLabel guard for other reader operations and moves.
    readonly property bool canApplyLabel: messageOpen && rowAvailable(current, true) &&
        openedId === current.id && openedAccount === current.account && openedGeneration === current.generation
    function label(name) {
        if (selecting) { bulk("label", name); return }
        if (canApplyLabel) enqueueEdit(current, {label: name})
    }
    function perform(action) {
        if (action === "archive" || action === "restore") {
            if (selecting) bulk("archive")
            else if (canArchive) archive(archiveTarget)
            else if (canRequestArchive) feedback.post(archiveBlock, true)
            return
        }
        if (action === "star") { starRow(archiveTarget); return }
        if (action === "trash" && canTrash) { enqueueEdit(archiveTarget, {action}); return }
        if (!canEdit) return
        if (action === "read") edit(current.unread ? "read" : "unread")
    }
    function reveal() {
        if (!visible || !app.navigating) return
        if (narrow && openedId) article.read()
        else list.forceActiveFocus(Qt.TabFocusReason)
    }
    function search() {
        if (drafts || busy) return
        if (inThread) returnTo(threadOrigin)
        if (narrow) { openedId = ""; body = "" }
        field.forceActiveFocus(Qt.ShortcutFocusReason)
        field.selectAll()
    }
    function filter(unread) {
        if (busy) return
        onlyUnread = unread
        query = field.text.trim()
        if (folder === "notification" && query) {
            folder = "inbox"
            notificationTargets = []
        }
        request("headers", "0")
    }
    // Coalesce fast commits without postponing the first page until sync ends.
    function committedPage() {
        if (visible && !drafts && !selecting && !pageRefresh.running) pageRefresh.start()
    }
    Timer {
        id: pageRefresh
        interval: 150
        onTriggered: {
            if (!live.syncing || live.drafts || live.selecting || live.app.locked) return
            live.refreshDue = true
            live.ensure()
        }
    }
    function ensure() {
        if (!visible || !app.visible || app.settingsOpen || !service || service.foregroundBusy || (drafts && syncing) || busy || localEditor) return
        if (!account && service.accounts.length && app.restoreConnectedTabs()) return
        if (!account || (!unified && (!service.accounts.some(a => a.account === account) ||
                (folder === "inbox" && !drafts && !selecting && (service.accounts.length > 1 || app.focusedAccount))))) {
            if (service.accounts.length) begin("*")
        } else if (refreshDue && !selecting) {
            refreshDue = false
            request("headers", String(offset), true)
        }
    }
    function begin(name, view = name === "*" ? "inbox" : "all", targets = [], batch = false, state = null) {
        clear(true)
        notificationTargets = targets
        openNotification = !batch && targets.length === 1
        // Keep single-account Sync available in Inbox. Selecting the
        // account itself still opens its full cache and smart folders.
        account = name === "*" && view === "inbox" && service.accounts.length === 1 && !app.focusedAccount
            ? service.accounts[0].account : name
        folder = view
        threadSource = state?.source ?? null
        threadOrigin = state?.threadOrigin ?? null
        query = state?.query ?? ""
        field.text = query
        onlyUnread = !!state?.unread
        offset = state?.offset ?? 0
        savedKey = state?.savedKey ?? ""
        searchOrigin = state?.origin ?? null
        restoreCursor = state?.cursor ?? null
        drafts = view === "drafts" || view === "pending"
        app.rememberConnectedTab()
        refreshDue = true
        ensure()
    }
    property bool refreshingPage: false
    function request(action, arg, keepOpen = false) {
        if (busy) return
        if (action === "headers") {
            picked = []
            anchorIndex = -1
            if (!keepOpen) selectOnRefill = false
        }
        problem = ""
        processed = 0
        if (drafts && action === "headers") {
            localRequest("list", {offset: Number(arg), pending: folder === "pending"})
            return
        }
        if (action === "sync") {
            if (!service.sync(account, syncView())) problem = describe("busy")
            return
        }
        refreshingPage = action === "headers" && keepOpen
        operation = action
        // Only a background reload should follow the open message to a
        // different page. Paging and filtering explicitly choose their offset.
        const follow = keepOpen && openedId && openedGeneration
        let started
        if (action === "headers" && (follow || folder !== "all" || query || onlyUnread)) {
            const options = browseOptions(Number(arg))
            if (follow)
                options.anchor = {account: openedAccount, generation: openedGeneration, id: openedId}
            started = service.browse(account, options)
        } else {
            started = service.mail(action, action === "read" ? openedAccount : account, arg, openedGeneration)
        }
        if (!started) {
            operation = ""
            problem = qsTr("Another account operation is running. Try again shortly.")
        }
    }
    // A completed move can invalidate the source UID. Explicit read state
    // also takes precedence over any automatic read queued during sync.
    property bool runningMacro: false
    property var pendingReadOverride: null
    function submitEdit(owner, change) {
        if (!service.edit(owner, change)) return false
        const ids = (change.ids ?? []).filter((_,i) => {
            const action = change.actions?.[i] ?? change.action
            if (action === "macro") return change.macro.steps.some(s => ["read","unread","archive"].includes(s))
            return !!action && !["star", "unstar"].includes(action)
        })
        pendingReadOverride = ids.length ? {owner, generation: change.generation, ids} : null
        return true
    }
    // Keep one page for rollback and ignore
    // sync pages until the edit settles. IMAP may assign a new destination ID.
    property var pendingMove: null
    function selectNeighbor(showReader) {
        selectOnRefill = !current && total > 0
        listSelection = current && !showReader ? targetKey(current) : ""
        // Switch directly between messages. Clearing openedId in between
        // hides the narrow reader and destroys its formatted document view.
        if (current && showReader) openCurrent()
        else {
            openedId = ""
            body = ""
        }
    }
    function previewMove(groups) {
        const action = groups[0].change.action
        const moves = ["archive", "inbox", "trash", "untrash"].includes(action)
        if (!hasQueuedEdits && !moves) return
        pendingMove = pendingMove ? Object.assign({}, pendingMove, {
            groups: pendingMove.groups.concat(groups)
        }) : {headers, total, position, groups}
        picked = []
        anchorIndex = -1
        if (moves || action === "star" || action === "unstar") projectMove(pendingMove.groups)
        reveal()
    }
    function projectMove(groups) {
        const before = pendingMove
        const removed = new Set()
        const patches = new Map()
        for (const group of groups) {
            const action = group.change.action
            if (action === "star" || action === "unstar") {
                for (const id of group.change.ids)
                    patches.set(targetKey({account:group.account, generation:group.change.generation, id}), {starred:action === "star"})
                continue
            }
            if (!["archive", "inbox", "trash", "untrash"].includes(action)) continue
            // All mail and cross-folder views can still contain a moved message.
            const leaves = action === "archive" ? ["inbox", "snoozed"].includes(folder)
                : action === "inbox" ? folder === "archive"
                : action === "untrash" ? folder === "trash"
                : ["inbox", "snoozed", "archive", "stars", "sent"].includes(folder) || folder.startsWith("label:")
            const patch = action === "archive" || action === "inbox" ? {inbox: action === "inbox"} : {trash: action === "trash"}
            for (const id of group.change.ids) {
                const key = targetKey({account: group.account, generation: group.change.generation, id})
                if (leaves) removed.add(key)
                else patches.set(key, patch)
            }
        }
        const cursor = current
        const showReader = !narrow || !!openedId
        // A range can also remove rows above the cursor.
        const fallback = editingBatch && cursor
            ? headers.slice(0, position).filter(row => !removed.has(targetKey(row))).length
            : position < 0 ? before.position : position
        headers = before.headers.filter(row => !removed.has(targetKey(row))).map(row => {
            const patch = patches.get(targetKey(row))
            return patch ? Object.assign({}, row, patch) : row
        })
        // A refreshed page may already exclude some confirmed edits. Only
        // subtract rows still present, except for explicit off-page batches.
        const hidden = editingBatch ? removed.size : before.headers.length - headers.length
        total = Math.max(0, before.total - hidden)
        const index = cursor ? headers.findIndex(row => matches(row, cursor)) : -1
        list.currentIndex = index >= 0 ? index : Math.min(fallback, headers.length - 1)
        if (list.currentIndex >= 0) list.positionViewAtIndex(list.currentIndex, ListView.Contain)
        if ((cursor && index < 0) || selectOnRefill) selectNeighbor(showReader)
    }
    function finishMove(rollback, confirmedIndexes = []) {
        if (!pendingMove) return
        // Only completed groups are confirmed. Refresh resolves partial writes.
        if (rollback) {
            const done = editingBatch ? pendingMove.groups.length - batches.length : 0
            const groups = pendingMove.groups.slice(0, done)
            const partial = pendingMove.groups[done]
            if (partial && confirmedIndexes.length) {
                const ids = confirmedIndexes.map(i => partial.change.ids[i])
                groups.push({account:partial.account, change:Object.assign({}, partial.change, {ids})})
            }
            projectMove(groups)
        }
        pendingMove = null
    }
    // A body download or background page can yield immediately. Let an
    // automatic mark-read finish, then submit this exact account-scoped ID
    // before starting any further reads, even if the cursor has moved.
    property var editQueue: []
    property int editsInFlight: 0
    readonly property bool sendingEdits: editsInFlight > 0
    property bool readingEditPage: false
    property int editRetries: 0
    Timer {
        id: retryEdit
        onTriggered: live.sendEdits()
    }
    readonly property bool hasQueuedEdits: editQueue.length > 0
    readonly property string editProgress: editQueue.length === 1 ? qsTr("1 change pending")
        : qsTr("%1 changes pending").arg(editQueue.length)
    function archive(row) {
        enqueueEdit(row, {action:row.inbox ? "archive" : "inbox"})
    }
    function enqueueEdit(row, change) {
        const group = {key: targetKey(row), account: row.account,
            change: Object.assign({generation:row.generation, ids:[row.id]}, change)}
        // Flags and edits to other rows can use the writer without interrupting
        // a reader. Only moving the open message invalidates its download.
        const movingReader = operation === "read" && openedId === row.id && openedAccount === row.account &&
            openedGeneration === row.generation && ["archive", "inbox", "trash", "untrash"].includes(change.action)
        const cancelRead = (movingReader && !restartRead) || operation === "headers"
        if (movingReader || cancelRead) {
            restartRead = false
            loadingImages = false
            operation = ""
        }
        problem = ""
        editQueue = editQueue.concat([group])
        previewMove([group])
        // A cross-folder view may retain the row whose download was cancelled.
        if (movingReader && !body && !restartRead) openedId = ""
        if (!headers.length && total > 0) refreshDue = true
        if (cancelRead) service.cancel()
        sendEdits()
    }
    function sendEdits() {
        if (!hasQueuedEdits || sendingEdits || readingEditPage || retryEdit.running || service.writerBusy) return
        const group = editQueue[0]
        // Send the first click immediately. Combine consecutive compatible
        // clicks that accumulated while its session was busy.
        const ids = []
        const actions = []
        for (const next of editQueue) {
            if (ids.length === 100 || next.account !== group.account ||
                next.change.label !== group.change.label || next.change.generation !== group.change.generation) break
            ids.push(next.change.ids[0])
            actions.push(next.change.action)
        }
        editsInFlight = ids.length
        const change = group.change.label !== undefined && ids.length === 1
            ? {id:ids[0], generation:group.change.generation, label:group.change.label}
            : Object.assign({}, group.change, {ids})
        if (actions.some(action => action !== actions[0])) {
            change.action = "mixed"
            change.actions = actions
        }
        if (!submitEdit(group.account, change)) finishEdits("busy", [])
    }
    function mergeEditPage(page) {
        if (!pendingMove || page.offset !== offset) return
        if (openedId && (!current || !page.headers.some(m => matches(m, current)))) return
        // Replace the base, then render once with both queued and confirmed
        // moves applied. A stale page must never flash an archived row.
        pendingMove.headers = page.headers
        pendingMove.total = page.total
        projectMove(pendingMove.groups)
    }
    function finishEdits(error, confirmedIndexes) {
        const sent = editsInFlight
        editsInFlight = 0
        // The provider lock is acquired before executing an edit. Retry
        // contention only, never an uncertain network result.
        if (error === "busy" && !confirmedIndexes.length && editRetries < 3) {
            retryEdit.interval = 200 * (1 << editRetries++)
            retryEdit.start()
            return
        }
        editRetries = 0
        if (error) {
            // Retain confirmed edits and every later intent on the same page.
            if (pendingMove) {
                const failed = new Set(editQueue.slice(0, sent)
                    .filter((g, i) => !confirmedIndexes.includes(i)).map(g => g.key))
                pendingMove.groups = pendingMove.groups.filter(g => !failed.has(g.key))
                projectMove(pendingMove.groups)
            }
            const reason = error === "invalid" ? "" : " " + describe(error)
            feedback.post(qsTr("Change not confirmed. Sync the account to check the result.") + reason, true)
        } else if (folder === "all" && sent === 1 && current && editQueue[0].key === targetKey(current)
                   && editQueue[0].change.action === "archive") {
            feedback.post(qsTr("Archived. Still visible in All mail."), false)
        }
        editQueue = editQueue.slice(sent)
        if (hasQueuedEdits) {
            // Background service sync sends counters only. Read its changes
            // between writes, also refilling a depleted page from local mail.
            if (refreshDue && pendingMove && !service.foregroundBusy) {
                refreshDue = false
                readingEditPage = service.browse(account, browseOptions(offset))
                if (readingEditPage) return
            }
            Qt.callLater(sendEdits)
            return
        }
        if (syncing) refreshSyncPages = true
        pendingMove = null
        refreshDue = visible
        service.refresh()
    }
    function edit(action) {
        if (canEdit) enqueueEdit(current, {action})
    }
    // Wait until the body is visible. A replacement clears awaitingDisplay
    // before a timer for the previous message can mark the new one.
    property bool awaitingDisplay: false
    property var viewQueue: []
    property var confirmedViews: []
    function viewed(row) {
        return viewQueue.some(v => matches(v, row)) || confirmedViews.some(v => matches(v, row))
    }
    function saveNextView() {
        if (!viewQueue.length || hasQueuedEdits || service.writerBusy || app.locked) return
        const first = viewQueue[0]
        service.markViewed(first.account, first.generation, first.id)
    }
    Timer {
        interval: 100
        running: live.awaitingDisplay && !!live.body && readerPane.visible &&
                 live.app.visible && live.app.mailActive && !live.selecting
        onTriggered: {
            live.awaitingDisplay = false
            const row = live.current
            if (!row?.unread || row.pending || !row.generation ||
                !live.matches(row, {account: live.openedAccount, id: live.openedId, generation: live.openedGeneration})) return
            live.viewQueue = live.viewQueue.concat([{account: row.account, generation: row.generation, id: row.id}])
            live.saveNextView()
        }
    }
    function read(index, policyChanged = false) {
        if (!canNavigate || index < 0 || index >= headers.length) return
        if (selecting) { selectRow(index, false); return }
        list.currentIndex = index
        if (drafts) {
            if (composer.minimized) {
                if (current.account === composer.fromId && current.generation === composer.connectedDraft?.generation &&
                        current.id === composer.connectedDraft?.id) composer.resume()
                else feedback.post(qsTr("Save or close the minimized draft before opening another."), false)
                return
            }
            if (syncing) return
            openedAccount = current.account
            openedGeneration = current.generation ?? generation
            localRequest("open", {id: current.id, revision: current.revision})
            return
        }
        // Activating the same row must not revoke an approved document or
        // cancel its image request. Privacy changes still require a reload.
        if (!policyChanged && htmlUrl && (shownImages || loadingImages) &&
                current.account === openedAccount && current.id === openedId &&
                (current.generation ?? "") === openedGeneration) {
            if (narrow) article.read()
            return
        }
        feedback.reset()
        openCurrent()
    }
    // Debounce skipped neighbors, never wait for a network write. The reader
    // owns its own cancellation and only the latest message can consume it.
    Timer {
        id: neighborRead
        interval: 80
        onTriggered: live.fetchNeighbor()
    }
    function fetchNeighbor() {
        if (!restartRead || !openedId || !visible || app.locked || service.foregroundBusy || readingEditPage) return
        if (pendingMove && !hasQueuedEdits && !editingBatch) return
        restartRead = false
        processed = 0
        operation = "read"
        if (!service.mail("read", openedAccount, openedId, openedGeneration)) {
            operation = ""
            problem = describe("busy")
        }
    }
    function openCurrent() {
        listSelection = ""
        showAddress = false
        replyAddress = ""
        copies = ""
        replyIdentity = ""
        openedAccount = current.account
        openedGeneration = current.generation ?? ""
        openedId = current.id
        body = ""
        article.contentY = 0
        if (operation === "read") {
            // A queued body request does not own the provider. In particular,
            // cancelling a page refill would strand the next edit.
            if (!restartRead) {
                restartRead = true
                service.cancel()
            }
        } else if (activeWriter || pendingMove || service.foregroundBusy) {
            operation = "read"
            restartRead = true
            if (activeWriter) neighborRead.restart()
        } else request("read", openedId)
        if (narrow) article.read()
    }
    function stopReading() {
        const downloading = !restartRead
        restartRead = false
        operation = ""
        if (downloading) service.cancel()
        openedId = ""
        body = ""
        list.forceActiveFocus(Qt.TabFocusReason)
    }
    function back() {
        if (selecting) { if (!busy) { picked = []; reveal() } return }
        if (operation === "read") stopReading()
        else if (narrow && openedId && canNavigate) {
            openedId = ""
            body = ""
            problem = ""
            list.forceActiveFocus(Qt.TabFocusReason)
        } else if (inThread) returnTo(threadOrigin)
        else if (searchFocused || query || onlyUnread || searchOrigin) clearSearch()
        else if (folder === "notification") begin("*")
        else if (drafts && unified) begin("*")
        else if (drafts) showDrafts(false)
        else reveal()
    }
    function describe(error) {
        switch (error) {
        case "stale": return qsTr("The account changed. Reopen the mailbox to refresh it.")
        case "authorization": return qsTr("Sign in again to fetch mail. Downloaded mail is still available.")
        case "offline": return qsTr("Couldn’t connect. Check your network and try again.")
        case "throttled": return qsTr("Sync is paused. Try again later.")
        case "storage": return qsTr("Unlock your system credential store and try again.")
        case "missing": return qsTr("This message or its plain-text version is unavailable.")
        case "busy": return qsTr("Another account operation is running. Try again shortly.")
        default: return qsTr("Couldn’t load mail. Check your account and retry.")
        }
    }
    onNarrowChanged: {
        if (!visible || !openedId) return
        if (narrow) article.read()
        else list.forceActiveFocus(Qt.TabFocusReason)
    }
    onVisibleChanged: {
        if (visible) {
            today = midnight()
            Qt.callLater(ensure)
        } else clear()
    }
    function clear(keepSyncView = false) {
        rowActions.close()
        moveMenu.close()
        rowLabels.close()
        scopeMenu.close()
        menuTarget = null
        threadSource = null
        threadOrigin = null
        restoreCursor = null
        savedKey = ""
        searchOrigin = null
        choosingScope = false
        queryError = false
        notificationTargets = []
        openNotification = false
        listSelection = ""
        selectOnRefill = false
        draftReview.close()
        webDav.close()
        thumbnail.close()
        if (!privateNote.dirty) privateNote.close()
        followUp.close()
        if (!keepSyncView) syncViewKey = ""
        pendingNotice = ""
        pendingMove = null
        if (readingEditPage) {
            readingEditPage = false
            service.cancel()
        }
        if (app.locked) {
            editQueue = editQueue.slice(0, editsInFlight)
            retryEdit.stop()
            editRetries = 0
        }
        bulkToast.hide()
        feedback.reset()
        batches = []
        picked = []
        anchorIndex = -1
        field.clear()
        query = ""
        onlyUnread = false
        restartRead = false
        refreshDue = false
        neighborRead.stop()
        if (operation === "read" || operation === "headers" || operation === "selection") service.cancel()
        runningMacro = false
        operation = ""
        problem = ""
        account = ""
        showAddress = false
        replyAddress = ""
        copies = ""
        replyIdentity = ""
        openedAccount = ""
        openedGeneration = ""
        body = ""
        openedId = ""
        status = ""
        writable = false
        drafts = false
        generation = ""
        editError = ""
        confirmedViews = []
        headers = []
        total = 0
        offset = 0
    }
    function applyHeaders(result, partial) {
        queryError = !!result.queryError
        const returning = restoreCursor
        restoreCursor = null
        const previous = returning ?? (openedId ? {id: openedId, account: openedAccount, generation: openedGeneration} : current)
        generation = result.generation ?? ""
        writable = !!result.writable
        status = result.status
        total = result.total
        offset = result.offset
        // Service refreshes and streamed pages can both change only the
        // total. Replacing an identical model interrupts an ongoing flick.
        const background = partial || refreshingPage
        if (background && headers.length && JSON.stringify(headers) === JSON.stringify(result.headers)) {
            if (!partial) confirmedViews = []
            return
        }
        const index = previous ? result.headers.findIndex(m => matches(m, previous)) : -1
        const changedConnection = previous && index < 0 && result.headers.some(
            m => m.account === previous.account && m.generation !== previous.generation)
        // A partial page cannot distinguish displacement from deletion.
        // Keep the current page until the scoped refresh resolves that row.
        if (partial && index < 0 && openedId &&
                (operation === "read" || result.total > result.headers.length) &&
                !changedConnection)
            return
        // A new search, page or connection should never open its first result.
        const replace = !returning && background && index < 0 && !changedConnection && (previous || selectOnRefill)
        const showReader = !!openedId
        const fallback = replace ? Math.min(Math.max(0, position), result.headers.length - 1) : 0
        // Scrolling does not change the keyboard cursor. Anchor a background
        // update to the visible row, including its partially scrolled pixels.
        const top = background && !list.atYBeginning ? list.itemAt(1, list.contentY) : null
        const anchor = top ? result.headers.findIndex(m => matches(m, top.modelData)) : -1
        const inset = top ? list.contentY - top.y : 0
        confirmedViews = []
        headers = result.headers
        if (index < 0) {
            body = ""
            openedId = ""
            listSelection = ""
        }
        list.currentIndex = index >= 0 ? index : fallback
        if (replace) selectNeighbor(showReader)
        if (anchor >= 0) {
            list.positionViewAtIndex(anchor, ListView.Beginning)
            list.scrollBy(inset)
        } else list.positionViewAtIndex(list.currentIndex, ListView.Contain)
        if (!partial && !field.activeFocus) reveal()
    }
    Connections {
        target: live.service
        function onViewSaved(error) {
            const row = live.viewQueue[0]
            if (!error && live.headers.some(m => live.matches(m, row)))
                live.confirmedViews = live.confirmedViews.concat([row])
            live.viewQueue = live.viewQueue.slice(1)
            if (!error || !live.visible) return
            const reason = error === "authorization" ? qsTr("Check the account’s edit access.") :
                           error === "storage" ? qsTr("Check local storage and unlock the credential store.") :
                           error === "missing" || error === "invalid" ? qsTr("Sync the account to check its status.") :
                           live.describe(error)
            feedback.post(qsTr("Couldn’t mark the message as read. %1").arg(reason), true)
        }
        function onImagePolicyChanged() {
            if (!live.visible || !live.htmlUrl || live.service.imagePolicyError || live.selecting) return
            const index = live.headers.findIndex(row => row.account === live.openedAccount &&
                row.id === live.openedId && (row.generation ?? "") === live.openedGeneration)
            if (index >= 0) live.read(index, true)
        }
        function onSyncPage(page) {
            if (live.folder === "notification") return
            if (!live.visible || live.app.locked || live.selecting || live.editingBatch ||
                    page.account !== live.account || live.syncViewKey !== JSON.stringify(live.syncView())) return
            if (live.refreshSyncPages) live.committedPage()
            else if (live.hasQueuedEdits) live.mergeEditPage(page)
            else if (!live.pendingMove && !live.runningMacro && live.operation !== "headers")
                live.applyHeaders(page, true)
        }
        function onSyncStopped(failed) {
            if (failed && live.visible) live.editError = qsTr("Some mail couldn’t sync. Check the account and retry.")
        }
        function onEditsUpdated(count) { if (live.editingBatch) live.batchProcessed = count }
        function onProgress(count) {
            if (live.operation === "save-part" || (live.operation === "read" && !live.restartRead))
                live.processed = count
        }
        function onAccountsLoaded() {
            // Preserve a selection through ordinary sync refreshes, but never
            // carry it over to a replacement connection or permission grant.
            if (live.selecting && live.picked.some(row => !live.service.accounts.some(
                    owner => owner.account === row.account && owner.generation === row.generation)))
                live.picked = []
            live.refreshDue = live.visible
            if (live.pendingNotice && !live.editingBatch) Qt.callLater(live.announceBatch)
            Qt.callLater(live.ensure)
        }
        function onChanged() {
            // changed precedes mailReady. Drain the old reply before sending
            // a queued edit, even when both requests use the same account.
            if (live.hasQueuedEdits && !live.sendingEdits && !live.service.writerBusy) Qt.callLater(live.sendEdits)
            if (!live.service.writerBusy && live.viewQueue.length) Qt.callLater(live.saveNextView)
            if (live.restartRead && !neighborRead.running && !live.service.foregroundBusy)
                Qt.callLater(live.fetchNeighbor)
            if (!live.service.foregroundBusy && live.refreshDue) Qt.callLater(live.ensure)
        }
        function onMailReady(action, name, arg, result, error) {
            // Saving can synchronously close the composer and start a new list request.
            if (action === "draft" && arg !== "open" && arg !== "list") return
            if (action === "headers" && arg === "selection") {
                if (live.operation !== "selection" || name !== live.account) return
                live.operation = ""
                const rows = result.headers ?? []
                const keys = new Set(rows.map(m => live.targetKey(m)))
                if (error || keys.size !== rows.length || rows.length !== live.total || result.total !== live.total ||
                    !live.headers.every((m,i) => rows[live.offset+i] && live.matches(m, rows[live.offset+i]))) {
                    live.problem = qsTr("Results changed. Reload and select again.")
                    live.picked = []
                } else {
                    live.snapshot = keys
                    live.picked = rows.slice()
                    live.reveal()
                }
                return
            }
            if (action === "headers" && live.readingEditPage) {
                live.readingEditPage = false
                if (!error && name === live.account) live.mergeEditPage(result)
                Qt.callLater(live.sendEdits)
                return
            }
            const macroFinished = action === "edit" && live.runningMacro
            if (macroFinished) live.runningMacro = false
            if (action === "edit" && live.pendingReadOverride) {
                const edit = live.pendingReadOverride
                live.pendingReadOverride = null
                if (!error && edit.owner === name && edit.generation === arg) {
                    live.viewQueue = live.viewQueue.filter(row => row.account !== name ||
                        row.generation !== arg || !edit.ids.includes(row.id))
                }
            }
            if ((action === "edit" || action === "local-label") && live.hasQueuedEdits) {
                const group = live.editQueue[0]
                if (live.sendingEdits && name === group.account && arg === group.change.generation &&
                    action === (group.change.label === undefined ? "edit" : "local-label"))
                    live.finishEdits(error, result.confirmedIndexes ?? [])
                return
            }
            if (live.editingBatch && action === (live.batches[0].change.label === undefined ? "edit" : "local-label")) {
                const group = live.batches[0]
                if (name !== group.account || arg !== group.change.generation || error || result.updated !== group.change.ids.length) {
                    live.finishBatch(true, result.confirmedIndexes ?? [])
                    return
                }
                live.confirmed += result.updated
                live.batches = live.batches.slice(1)
                if (live.editingBatch && !live.stoppingBatch) live.nextBatch()
                else live.finishBatch(false)
                return
            }
            if (action === "manage" && (arg === "snooze" || arg === "follow-up") && live.operation === "manage" && name === live.openedAccount) {
                live.operation = ""
                if (error) live.problem = live.describe(error)
                else if (arg === "follow-up") feedback.post(qsTr("Follow-ups updated"), false)
                return
            }
            if (macroFinished) {
                live.editError = error ? qsTr("Macro stopped. Check the message before retrying. Earlier steps may have completed.") : ""
                if (!error) feedback.post(qsTr("Macro applied"), false)
                live.refreshDue = true
                live.service.refresh()
                return
            }
            const specific = action === "preview-part" || action === "save-part" || action === "read" || action === "local-label" || (action === "draft" && arg === "open")
            const stale = live.restartRead || !live.visible || name !== (specific ? live.openedAccount : live.account) || action !== live.operation
            if (action === "read" && result.htmlUrl && (stale || arg !== live.openedId || error))
                live.service.releaseHtml(result.htmlUrl)
            if (stale || (action === "read" && arg !== live.openedId)) return
            live.operation = ""
            if (action === "read" && result.imageResult) {
                live.loadingImages = false
                if (error || !result.htmlUrl) {
                    if (!error) live.imageCount = result.imageCount ?? 0
                    feedback.post(error ? qsTr("Couldn’t load images. Try again.") :
                        qsTr("No images could be shown. Tracking protection or the image host may have blocked them."), !!error)
                    return
                }
                live.htmlUrl = result.htmlUrl
                live.shownImages = result.shown
                live.imageCount = result.imageCount
                return
            }
            if (action === "preview-part") {
                if (arg !== live.openedId || live.app.locked) return
                if (error || !result.png || result.part !== thumbnail.part || result.generation !== live.openedGeneration) {
                    feedback.post(qsTr("Preview unavailable. Save the file to open it instead."), true)
                    return
                }
                photo.source = "data:image/png;base64," + result.png
                thumbnail.open()
                return
            }
            if (action === "save-part") {
                if (arg !== live.openedId) return
                if (error) live.problem = qsTr("Couldn’t save the attachment. Check the connection and choose a new filename.")
                else {
                    live.savedPart = live.savingPart
                    feedback.post(qsTr("Attachment saved"), false)
                }
                live.savingPart = 0
                return
            }
            if (action === "local-label" && !error) {
                live.refreshDue = true
                live.service.refresh()
                return
            }
            if (error) {
                if (action === "draft" && arg === "open" && live.folder === "pending" && error === "stale") {
                    feedback.post(qsTr("This message changed. Refreshing Pending."), false)
                    // A replacement grant changes both row and sender identity.
                    live.refreshDue = true
                    live.service.refresh()
                    return
                }
                live.problem = action === "read" && live.refreshHtml && live.body && error === "missing"
                    ? qsTr("HTML unavailable. Showing saved text. Sync and try again.")
                    : live.describe(error)
                return
            }
            if (action === "draft" && arg === "open") {
                live.localEditor = true
                live.composer.local(live.openedAccount, live.openedGeneration, result)
            } else if (action === "draft" && arg === "list") {
                live.headers = result.headers
                live.total = result.total
                live.offset = result.offset
                list.currentIndex = 0
                list.forceActiveFocus(Qt.TabFocusReason)
            } else if (action === "headers") {
                live.problem = live.editError
                live.editError = ""
                live.applyHeaders(result, false)
                if (live.openNotification) {
                    live.openNotification = false
                    const index = live.headers.findIndex(row => live.matches(row, live.notificationTargets[0]))
                    if (index >= 0) live.read(index)
                }
            } else if (action === "read" && arg === live.openedId) {
                live.replyAddress = result.reply ?? ""
                live.copies = result.cc ?? ""
                live.replyIdentity = result.replyIdentity ?? ""
                live.files = result.files ?? []
                const checked = live.refreshHtml && !!live.body
                live.releaseDocument()
                live.imageCount = result.imageCount ?? 0
                live.shownImages = result.shown ?? 0
                live.htmlUrl = result.htmlUrl ?? ""
                if (live.htmlUrl && live.imageCount > 0 && !live.shownImages && !live.service.blockImages)
                    Qt.callLater(live.loadImages, false)
                live.refreshHtml = !!result.refreshHtml
                live.newsletterData = result.sheet ?? null
                live.extracted = !!result.html
                live.legacy = !!result.legacy
                live.body = result.text || qsTr("This message has no readable text.")
                if (!checked) live.awaitingDisplay = !!live.current?.unread
                if (checked) {
                    if (live.htmlUrl) feedback.reset()
                    else feedback.post(qsTr("No displayable HTML found. Showing plain text."), false)
                }
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: 0
        // One header, split at the pane boundary: the list title and its
        // controls lead, the message toolbar follows. A narrow window shows
        // whichever half belongs to the visible pane.
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 55 - live.app.headerShift
            Layout.maximumHeight: 55 - live.app.headerShift
            Layout.bottomMargin: live.app.headerShift
            spacing: 0
            RowLayout {
                visible: live.listShown
                // Include the native controls in the list half, never in
                // addition to its width. Keep the split aligned when pinned.
                readonly property int inner: live.app.listWidth - 32 - live.app.leadingInset
                Layout.preferredWidth: inner
                Layout.minimumWidth: live.narrow ? 0 : inner
                Layout.maximumWidth: live.narrow ? Infinity : inner
                Layout.fillWidth: live.narrow
                Layout.leftMargin: 16 + live.app.leadingInset
                Layout.rightMargin: live.narrow ? 4 : 16
                spacing: 4
                SidebarToggle {
                    app: live.app
                    objectName: "liveMenu"
                    visible: !live.app.wide && (!live.selecting || live.app.unified)
                }
                Tool {
                    id: pageBox
                    objectName: "liveSelectPage"
                    visible: live.selecting
                    enabled: !live.busy
                    iconOnly: true
                    // Line the box up with the ones on the rows.
                    Layout.leftMargin: -8
                    readonly property bool all: live.allOnPage
                    Accessible.role: Accessible.CheckBox
                    Accessible.checked: all
                    text: all ? qsTr("Clear selection") : qsTr("Select all on this page")
                    contentItem: Item { CheckMark { anchors.centerIn: parent; on: pageBox.all } }
                    onClicked: all ? live.back() : live.selectPage()
                }
                Ink {
                    objectName: "liveTitle"
                    Layout.fillWidth: true
                    Layout.maximumWidth: Math.ceil(implicitWidth) + 2
                    styleName: "heading"
                    text: live.selecting ? qsTr("%1 selected").arg(live.picked.length)
                        : live.drafts && !live.unified ? qsTr("Local drafts · %1").arg(live.account)
                        : live.unified || live.inThread || live.savedFolder ? live.viewName
                        : live.folder === "inbox" ? (live.writable ? qsTr("Inbox") : qsTr("Inbox · Read-only"))
                        : live.writable ? qsTr("All mail · %1").arg(live.account)
                        : qsTr("All mail · Read-only · %1").arg(live.account)
                }
                Item { Layout.fillWidth: true }
                Item {
                    id: listActivity
                    visible: live.showsActivity && !live.readingNow
                    implicitWidth: 36
                    implicitHeight: 36
                }
                Tool {
                    objectName: "liveStopSync"
                    visible: live.syncing && !live.selecting
                    iconOnly: true
                    glyph: "x"
                    text: qsTr("Stop sync")
                    onClicked: live.app.stopMailSync()
                }
                Tool {
                    objectName: "liveSync"
                    glyph: "refresh-cw"
                    visible: !live.selecting && !live.syncing && !live.unified && !live.drafts
                    text: qsTr("Sync")
                    iconOnly: true
                    enabled: !live.busy && !["disconnected", "revoked"].includes(live.status)
                    onClicked: live.request("sync", "")
                }
                Tool {
                    objectName: "liveUnread"
                    visible: !live.inThread && !live.drafts && !live.selecting
                    glyph: "filter"
                    text: qsTr("Unread only")
                    iconOnly: true
                    current: live.onlyUnread
                    enabled: !live.busy
                    Accessible.checkable: true
                    Accessible.checked: current
                    onClicked: live.filter(!live.onlyUnread)
                }
                Tool {
                    objectName: "liveListCompose"
                    visible: live.app.unified && !live.narrow && !live.selecting
                    glyph: "square-pen"
                    iconOnly: true
                    action: live.app.commands.compose
                }
                Tool {
                    objectName: "bulkDone"
                    visible: live.selecting && !live.busy
                    plain: true
                    text: qsTr("Done")
                    onClicked: live.back()
                }
            }
            Rectangle {
                visible: !live.narrow && !live.app.bottom
                Layout.fillHeight: true
                implicitWidth: 1
                color: theme.colors.divider
            }
            RowLayout {
                id: toolbar
                objectName: "liveToolbar"
                Layout.fillWidth: !live.narrow || !live.listShown
                Layout.leftMargin: live.narrow && live.listShown ? 0 : 16 + (live.listShown ? 0 : live.app.leadingInset)
                Layout.rightMargin: 16 + live.app.trailingInset
                readonly property bool compact: live.app.unified && !live.listShown && width < 800
                spacing: 4
                SidebarToggle {
                    app: live.app
                    objectName: "liveReaderMenu"
                    visible: !live.listShown && !live.app.wide
                }
                Tool {
                    objectName: "liveBack"
                    visible: !live.listShown
                    enabled: live.canNavigate
                    plain: true
                    Layout.minimumWidth: live.app.unified ? 64 : -1
                    Layout.maximumWidth: toolbar.compact ? 96 : 200
                    glyph: "chevron-left"
                    glyphSize: 18
                    Accessible.name: qsTr("Back to %1").arg(text)
                    text: live.viewName
                    onClicked: live.back()
                }
                RowLayout {
                    visible: live.selecting && !live.busy
                    spacing: 4
                    Tool { objectName: "bulkArchive"; iconOnly: true; glyph: "archive"; action: live.app.commands.archive }
                    Tool {
                        objectName: "bulkMacros"
                        iconOnly: true
                        glyph: "layers"
                        text: qsTr("Macros…")
                        enabled: !!live.service && !live.service.busy
                        onClicked: macros.begin()
                    }
                    Tool { objectName: "bulkTrash"; iconOnly: true; glyph: "trash-2"; text: qsTr("Move to Trash"); enabled: live.batchTrash; onClicked: live.bulk("trash") }
                    Tool {
                        objectName: "bulkRead"
                        readonly property bool mark: live.picked.some(m => m.unread && !live.viewed(m))
                        enabled: live.batchWritable
                        iconOnly: true
                        glyph: mark ? "mail-open" : "mail"
                        text: mark ? qsTr("Mark as read") : qsTr("Mark as unread")
                        onClicked: live.bulk(mark ? "read" : "unread")
                    }
                    Tool {
                        objectName: "bulkStar"
                        enabled: live.batchWritable
                        iconOnly: true
                        glyph: "star"
                        current: live.picked.every(m => m.starred)
                        text: current ? qsTr("Remove star") : qsTr("Star")
                        onClicked: live.bulk(current ? "unstar" : "star")
                    }
                }
                // Keep Archive discoverable when permission or role discovery blocks it.
                RowLayout {
                    visible: live.messageOpen
                    spacing: 4
                    Tool {
                        objectName: "liveArchive"
                        visible: !!live.current && (live.current.inbox || live.current.gmail || live.current.canArchive || live.folder === "archive") && !live.current.trash
                        iconOnly: true
                        glyph: live.current?.inbox ? "archive" : "inbox"
                        action: live.app.commands.archive
                    }
                    Tool {
                        objectName: "liveTrash"
                        visible: !!live.current?.writable && (!!live.current.gmail || !!live.current.canTrash)
                        enabled: live.canEdit
                        iconOnly: true
                        glyph: live.current?.trash ? "undo-2" : "trash-2"
                        text: live.current?.trash ? qsTr("Remove from Trash") : qsTr("Move to Trash")
                        onClicked: live.edit(live.current.trash ? "untrash" : "trash")
                    }
                    Tool {
                        objectName: "liveReadState"
                        visible: !!live.current?.writable
                        iconOnly: true
                        glyph: live.current?.unread ? "mail-open" : "mail"
                        action: live.app.commands.read
                    }
                }
                Tool {
                    objectName: "liveLabel"
                    visible: live.messageOpen || (live.selecting && !live.busy)
                    enabled: live.canApplyLabel || live.selecting
                    iconOnly: true
                    opensMenu: true
                    text: qsTr("Local label")
                    glyph: "tag"
                    onClicked: labels.open()
                    ActionMenu {
                        id: labels
                        Repeater {
                            model: live.app.labels
                            ActionItem {
                                required property var modelData
                                text: modelData.name
                                glyph: "tag"
                                glyphInk: theme.colors["hue-" + modelData.hue]
                                chosen: live.selecting ? live.picked.every(m => m.label === modelData.name) : live.current?.label === modelData.name
                                onTriggered: live.label(modelData.name)
                            }
                        }
                        ActionItem {
                            text: qsTr("Remove local label")
                            enabled: live.selecting ? live.picked.some(m => !!m.label) : !!live.current?.label
                            onTriggered: live.label("")
                        }
                        ActionItem { text: qsTr("Only on this device"); enabled: false }
                    }
                }
                Tool {
                    objectName: "liveToolbarReply"
                    visible: live.messageOpen && !toolbar.compact
                    iconOnly: true
                    glyph: "reply"
                    action: live.app.commands.reply
                }
                Tool {
                    objectName: "liveMore"
                    visible: !live.selecting
                    iconOnly: true
                    glyph: "ellipsis"
                    text: qsTr("More")
                    onClicked: more.open()
                    ActionMenu {
                        id: more
                        objectName: "liveMoreMenu"
                        width: 304
                        ActionItem {
                            visible: toolbar.compact && live.messageOpen
                            height: visible ? implicitHeight : 0
                            action: live.app.commands.reply
                            glyph: "reply"
                        }
                        ActionItem { action: live.app.commands.compose; glyph: "square-pen" }
                        ActionItem { action: live.app.commands.undo; glyph: "undo-2" }
                        ActionItem {
                            objectName: "liveDraftTools"
                            text: qsTr("Review with Draft Tools…")
                            glyph: "file"
                            visible: live.drafts && live.folder !== "pending"
                            enabled: visible && !!live.current && !live.current.submission && !live.current.recovered
                                && !live.busy && !live.service.busy
                            onTriggered: Qt.callLater(draftReview.begin)
                        }
                        ActionItem {
                            objectName: "livePrivateNote"
                            text: qsTr("Private note…")
                            glyph: "file"
                            enabled: live.messageOpen && live.canLabel && !live.service.busy
                            onTriggered: Qt.callLater(privateNote.begin)
                        }
                        ActionItem {
                            objectName: "liveMacros"
                            text: qsTr("Macros…")
                            glyph: "list"
                            enabled: live.messageOpen && live.canLabel && !live.service.busy
                            onTriggered: Qt.callLater(macros.begin)
                        }
                        ActionItem {
                            objectName: "liveFollowUp"
                            text: live.current?.reminder ? qsTr("Change follow-up…") : qsTr("Follow up…")
                            glyph: "clock"
                            enabled: !!live.reminderScope && live.messageOpen && live.canLabel && !live.service.busy
                            onTriggered: Qt.callLater(followUp.begin)
                        }
                        ActionItem {
                            objectName: "liveSnooze"
                            text: live.current?.wake ? qsTr("Change snooze…") : qsTr("Snooze locally…")
                            glyph: "clock"
                            enabled: !live.busy && !live.syncing && live.messageOpen && live.canLabel && !!live.current?.inbox && !live.current?.trash
                            onTriggered: Qt.callLater(later.open)
                        }
                        MenuSeparator { padding: 8; contentItem: Divider {} }
                        ActionItem {
                            objectName: "liveSelect"
                            text: qsTr("Select all on this page")
                            glyph: "check"
                            enabled: live.canSelect
                            onTriggered: Qt.callLater(live.selectPage)
                        }
                        ActionItem {
                            objectName: "liveDrafts"
                            text: live.drafts ? qsTr("Back to messages") : qsTr("Local drafts")
                            glyph: live.drafts ? "inbox" : "file"
                            enabled: !live.unified && !!live.generation && !live.busy && !live.syncing
                            onTriggered: live.showDrafts(!live.drafts)
                        }
                        ActionItem {
                            objectName: "smartFolders"
                            text: qsTr("Smart folders…")
                            glyph: "folder"
                            enabled: !live.unified && live.folder === "all" && !live.drafts && !!live.generation && !live.busy && !live.service?.busy
                            onTriggered: Qt.callLater(smart.begin, field.text, live.onlyUnread)
                        }
                        MenuSeparator { padding: 8; contentItem: Divider {} }
                        ActionItem { action: live.app.commands.help; glyph: "keyboard" }
                        ActionItem { action: live.app.commands.preferences; glyph: "settings" }
                    }
                    ActionMenu {
                        id: later
                        objectName: "liveSnoozeMenu"
                        ActionItem { text: qsTr("In one hour"); onTriggered: live.snooze(3600) }
                        ActionItem { text: qsTr("In 24 hours"); onTriggered: live.snooze(86400) }
                        ActionItem { text: qsTr("In one week"); onTriggered: live.snooze(604800) }
                        ActionItem { text: qsTr("Return to Inbox now"); enabled: !!live.current?.wake; onTriggered: live.snooze(0) }
                    }
                }
                Tool {
                    objectName: "stopBatch"
                    visible: live.batches.length > 1
                    enabled: !live.stoppingBatch
                    text: live.stoppingBatch ? qsTr("Stopping…") : qsTr("Stop after batch")
                    onClicked: live.stoppingBatch = true
                }
                Item {
                    id: readerActivity
                    visible: live.showsActivity && live.readingNow
                    implicitWidth: 36
                    implicitHeight: 36
                }
                Tool {
                    objectName: "liveCancel"
                    visible: live.operation === "read"
                    iconOnly: true
                    glyph: "x"
                    text: qsTr("Cancel download")
                    onClicked: {
                        if (!live.loadingImages) live.stopReading()
                        else {
                            live.operation = ""
                            live.loadingImages = false
                            live.service.cancel()
                        }
                    }
                }
                Item { visible: !live.narrow || !live.listShown; Layout.fillWidth: true }
                Field {
                    id: field
                    objectName: "liveSearch"
                    onActiveFocusChanged: if (activeFocus) live.choosingScope = true
                    visible: live.listShown && !live.inThread && !live.drafts && !(live.narrow && live.selecting)
                    // Gives way first when the toolbar is short of room.
                    Layout.fillWidth: true
                    Layout.preferredWidth: 240
                    Layout.maximumWidth: 240
                    Layout.minimumWidth: 96
                    glyph: "search"
                    placeholderText: live.attachmentView ? qsTr("File, sender or subject") : qsTr("Search downloaded mail")
                    Accessible.name: placeholderText
                    onAccepted: {
                        if (!text.trim() && live.searchOrigin) live.clearSearch()
                        else live.filter(live.onlyUnread)
                    }
                }
                // Searching from a narrow reader returns to the list.
                Tool {
                    objectName: "liveFind"
                    readonly property bool roomy: live.app.unified ? !toolbar.compact : live.width >= 740
                    visible: !live.listShown && !live.drafts
                    Layout.preferredWidth: roomy ? 240 : 36
                    iconOnly: !roomy
                    framed: roomy
                    muted: roomy
                    action: live.app.commands.search
                    glyph: "search"
                    glyphSize: roomy ? 18 : 20
                }
                Tool {
                    objectName: "liveCompose"
                    visible: live.narrow && (live.listShown || live.app.unified) && !live.selecting
                    glyph: "square-pen"
                    iconOnly: true
                    action: live.app.commands.compose
                }
            }
            // One indicator, drawn beside whichever pane is waiting.
            Item {
                id: activity
                objectName: "liveProgress"
                parent: live.readingNow ? readerActivity : listActivity
                width: 36
                height: 36
                visible: live.showsActivity
                Accessible.role: Accessible.StaticText
                Accessible.name: text
                HoverHandler { id: activityHover }
                readonly property bool hovered: activityHover.hovered
                ToolTip.visible: visible && hovered
                ToolTip.delay: 500
                ToolTip.text: text
                Glyph {
                    anchors.centerIn: parent
                    name: "refresh-cw"
                    size: 16
                    ink: theme.colors["text-muted"]
                    RotationAnimator on rotation {
                        running: activity.visible
                        from: 0
                        to: 360
                        duration: 1300
                        loops: Animation.Infinite
                    }
                }
                readonly property string text: live.editingBatch ? qsTr("Saving %1 of %2…").arg(live.confirmed + live.batchProcessed).arg(live.batchSize) :
                      live.hasQueuedEdits ? live.editProgress :
                      live.operation === "preview-part" ? qsTr("Loading preview…") :
                      live.operation === "save-part" ? (live.processed ? qsTr("Saving attachment · %1 KiB").arg(Math.ceil(live.processed / 1024)) : qsTr("Saving attachment…")) :
                      live.runningMacro ? qsTr("Saving…") :
                      live.loadingImages ? qsTr("Downloading images…") :
                      live.operation === "read" ? (live.processed ? qsTr("Downloaded %1 KiB").arg(Math.ceil(live.processed / 1024)) :
                          live.current?.cached ? qsTr("Opening message…") : qsTr("Downloading message…")) :
                      live.syncing ? live.syncStatus : qsTr("Loading…")
            }
        }
        Divider { Layout.bottomMargin: live.app.tabSpace }
        // Mailbox notices belong in FeedbackToast. Keep this divider
        // adjacent to the content so feedback never shifts a message row.
        GridLayout {
            id: splitPane
            readonly property bool stacked: live.visible && live.app.bottom && !live.narrow
            columns: stacked || live.narrow ? 1 : 3
            Layout.fillWidth: true
            Layout.fillHeight: true
            rowSpacing: 0
            columnSpacing: 0
            ColumnLayout {
                Layout.fillHeight: true
                Layout.preferredHeight: splitPane.stacked ? Math.round(live.app.height * 0.36) : -1
                Layout.maximumHeight: splitPane.stacked ? Math.round(live.app.height * 0.4) : Infinity
                Layout.preferredWidth: live.app.listWidth
                Layout.fillWidth: live.narrow || splitPane.stacked
                visible: live.listShown
                spacing: 0
                RowLayout {
                    visible: live.notesView || live.attachmentView
                    enabled: !live.selecting && !live.busy && !live.localEditor
                    Layout.fillWidth: true
                    Layout.margins: 8
                    spacing: 4
                    Repeater {
                        model: live.attachmentView ? ["attachments", "attachments-images", "attachments-local"] : ["notes", "tasks", "tasks-done"]
                        Tool {
                            required property string modelData
                            required property int index
                            objectName: "notesTab-" + modelData
                            text: live.attachmentView ? [qsTr("All files"), qsTr("Images"), qsTr("Cached")][index] : [qsTr("All notes"), qsTr("Tasks"), qsTr("Completed")][index]
                            current: live.folder === modelData
                            Accessible.selected: current
                            onClicked: if (!current) live.begin("*", modelData)
                        }
                    }
                    Item { Layout.fillWidth: true }
                }
                Divider { visible: live.notesView || live.attachmentView }
                RowLayout {
                    id: reminderViews
                    visible: live.folder === "follow-ups" || live.completedView || live.waitingView
                    enabled: !live.selecting && !live.busy && !live.localEditor
                    Layout.fillWidth: true
                    Layout.margins: 8
                    spacing: 4
                    Tool {
                        objectName: "activeReminders"
                        text: qsTr("Active")
                        current: live.folder === "follow-ups"
                        Accessible.selected: current
                        onClicked: if (!current) live.begin("*", "follow-ups")
                    }
                    Tool {
                        objectName: "waitingReminders"
                        text: qsTr("Waiting for")
                        current: live.waitingView
                        Accessible.selected: current
                        onClicked: if (!current) live.begin("*", "waiting-for")
                    }
                    Tool {
                        objectName: "completedReminders"
                        text: qsTr("Completed")
                        current: live.completedView
                        Accessible.selected: current
                        onClicked: if (!current) live.begin("*", "follow-ups-completed")
                    }
                    Item { Layout.fillWidth: true }
                }
                Divider { visible: reminderViews.visible }
                RowLayout {
                    visible: live.selecting && live.total > live.headers.length && !live.busy
                    Layout.leftMargin: 12
                    Layout.rightMargin: 12
                    Ink {
                        Layout.fillWidth: true
                        muted: true
                        styleName: "small"
                        text: live.total > 5000 ? qsTr("Narrow results to 5,000 or fewer to select all")
                            : qsTr("%1 of %2 selected").arg(live.picked.length).arg(live.total)
                    }
                    Tool {
                        objectName: "selectMatches"
                        visible: live.total <= 5000 && live.picked.length < live.total
                        text: qsTr("Select all %1").arg(live.total)
                        plain: true
                        onClicked: live.selectMatches()
                    }
                }
                RowLayout {
                    visible: !live.drafts && !live.selecting && (live.inThread || live.choosingScope ||
                        field.text.length > 0 || !!live.query || !!live.searchOrigin || scopeMenu.visible)
                    Layout.fillWidth: true
                    Layout.leftMargin: 8
                    Layout.rightMargin: 8
                    spacing: 4
                    Tool {
                        objectName: "threadBack"
                        visible: live.inThread
                        glyph: "chevron-left"
                        text: qsTr("Back")
                        onClicked: live.returnTo(live.threadOrigin)
                    }
                    Ink {
                        visible: live.inThread
                        Layout.fillWidth: true
                        styleName: "small"
                        muted: true
                        text: live.total === 1 ? qsTr("1 message") : qsTr("%1 messages · Actions affect one message at a time").arg(live.total)
                        wrapMode: Text.Wrap
                    }
                    Tool {
                        objectName: "liveScope"
                        visible: !live.inThread
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        text: qsTr("Search in %1").arg(live.scopeName)
                        glyph: "search"
                        opensMenu: true
                        enabled: !live.busy
                        onClicked: scopeMenu.open()
                        ActionMenu {
                            id: scopeMenu
                            objectName: "liveScopeMenu"
                            width: 280
                            ActionItem {
                                text: live.searchOrigin ? live.searchOrigin.scopeName : live.scopeName
                                chosen: !live.searchOrigin
                                onTriggered: {
                                    if (live.searchOrigin) live.returnTo(Object.assign({}, live.searchOrigin,
                                        {query:field.text.trim(), unread:live.onlyUnread, cursor:null}))
                                    else live.filter(live.onlyUnread)
                                }
                            }
                            ActionItem {
                                text: live.app.focusedAccount ? qsTr("Search focused mail") : qsTr("Search all downloaded mail")
                                visible: live.canExpand || !!live.searchOrigin
                                height: visible ? implicitHeight : 0
                                enabled: live.canExpand
                                chosen: !!live.searchOrigin
                                onTriggered: live.expandSearch()
                            }
                            ActionItem {
                                text: qsTr("Smart folders…")
                                enabled: !live.unified && live.folder === "all" && !!live.generation && !live.service?.busy
                                onTriggered: Qt.callLater(smart.begin, field.text, live.onlyUnread)
                            }
                        }
                    }
                    Tool {
                        visible: !live.inThread
                        objectName: "clearLiveSearch"
                        iconOnly: true
                        glyph: "x"
                        text: qsTr("Clear search")
                        enabled: !live.busy
                        onClicked: live.clearSearch()
                    }
                }
                MessageList {
                    id: list
                    objectName: "liveList"
                    onActiveFocusChanged: if (activeFocus) live.choosingScope = false
                    Layout.fillHeight: true
                    Layout.fillWidth: true
                    Layout.margins: 4
                    model: live.headers
                    // A page can include offscreen delegates. Only request domains
                    // in the viewport once scrolling has settled.
                    readonly property bool showIcons: live.app.senderPhotos && live.app.senderIcons &&
                        visible && live.app.visible && !live.app.locked && !live.app.masked &&
                        !live.drafts && !live.selecting
                    function refreshIcons() {
                        const domains = {}
                        if (showIcons) {
                            for (let i = 0; i < count; ++i) {
                                const row = itemAtIndex(i)
                                if (!row || row.y + row.height <= contentY || row.y >= contentY + height) continue
                                const { senderDomain, account, generation } = row.modelData
                                if (senderDomain) domains[senderDomain] = { account, generation }
                            }
                        }
                        live.service?.setFaviconDomains(domains)
                    }
                    Timer { id: iconDelay; interval: 100; onTriggered: list.refreshIcons() }
                    onShowIconsChanged: {
                        if (showIcons) iconDelay.restart()
                        else refreshIcons()
                    }
                    onContentYChanged: if (showIcons) iconDelay.restart()
                    onHeightChanged: if (showIcons) iconDelay.restart()
                    onModelChanged: if (showIcons) iconDelay.restart()
                    onContentHeightChanged: if (showIcons) iconDelay.restart()
                    Keys.onPressed: event => {
                        if ((event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers & Qt.ShiftModifier))
                                && currentItem && !live.drafts && !live.selecting) {
                            live.showRowMenu(live.current, currentItem.mapToItem(live, 24, currentItem.height / 2))
                            event.accepted = true
                        }
                    }
                    Keys.onReturnPressed: live.read(currentIndex)
                    Keys.onEnterPressed: live.read(currentIndex)
                    Keys.onSpacePressed: event => live.selectRow(list.currentIndex, event.modifiers & Qt.ShiftModifier)
                    Keys.onDownPressed: event => { if (event.modifiers & Qt.ShiftModifier) live.selectRow(list.currentIndex + 1, true); else live.step(1) }
                    Keys.onUpPressed: event => { if (event.modifiers & Qt.ShiftModifier) live.selectRow(list.currentIndex - 1, true); else live.step(-1) }
                    delegate: ConversationRow {
                        required property var modelData
                        required property int index
                        app: live.app
                        width: list.width
                        message: live.rowMessage(modelData)
                        iconSource: list.showIcons && modelData.senderDomain
                            ? live.service?.favicons[modelData.senderDomain] ?? "" : ""
                        accountHue: live.app.accountHue(modelData.account)
                        objectName: "providerRow-" + index
                        actionIndex: live.drafts ? -1 : index
                        canStar: live.rowWritable(modelData)
                        threadCount: live.inThread ? 0 : modelData.conversationCount ?? 0
                        onStarRequested: live.starRow(modelData)
                        onCheckRequested: live.selectRow(index, false, true)
                        onMenuRequested: pos => live.showRowMenu(modelData, mapToItem(live, pos))
                        onConversationRequested: live.conversation(modelData)
                        selecting: live.selecting
                        selected: selecting ? live.isPicked(modelData) : list.currentIndex === index &&
                                  (live.messageOpen ? modelData.id === live.openedId &&
                                      modelData.account === live.openedAccount &&
                                      (modelData.generation ?? "") === live.openedGeneration
                                    : live.listSelection === live.targetKey(modelData))
                        listFocused: list.activeFocus && list.currentIndex === index
                        onActivated: (range, toggle) => {
                            list.forceActiveFocus()
                            if (!live.drafts && (range || toggle)) {
                                live.selectRow(index, range)
                            } else if (live.canNavigate) {
                                if (live.selecting) live.picked = []
                                live.read(index)
                            }
                        }
                    }
                    Ink {
                        anchors.centerIn: parent
                        width: parent.width - 32
                        horizontalAlignment: Text.AlignHCenter
                        muted: true
                        visible: !list.count && live.hasQueuedEdits
                        text: live.editProgress
                    }
                    EmptyState {
                        objectName: "liveEmpty"
                        anchors.centerIn: parent
                        width: parent.width - 32
                        visible: !list.count && !live.busy && (!live.syncing || live.syncViewKey !== JSON.stringify(live.syncView()))
                        glyph: live.query ? "search" : "inbox"
                        title: live.queryError ? qsTr("Unsupported search. Try from:maya has:attachment.") :
                            live.inThread ? qsTr("Conversation no longer available.") : live.folder === "notification" ? qsTr("These messages are no longer available.") :
                            live.folder === "pending" ? qsTr("No pending messages.") : live.drafts ? qsTr("No local drafts.") : live.query || live.onlyUnread ? qsTr("No matching messages.") :
                            live.folder === "attachments-images" ? qsTr("No messages with known image attachments.") :
                            live.folder === "attachments-local" ? qsTr("No messages with cached files.") :
                            live.folder === "attachments" ? qsTr("Open messages to discover their attachments.") :
                            live.folder === "notes" ? qsTr("Add a private note from the message’s More menu.") :
                            live.folder === "tasks" ? qsTr("No open tasks.") :
                            live.folder === "tasks-done" ? qsTr("No completed tasks.") :
                            live.waitingView ? qsTr("No messages waiting for a reply.") :
                            live.completedView ? qsTr("No completed reminders.") : live.folder === "follow-ups" ?
                            qsTr("No active reminders.") : qsTr("No downloaded messages.")
                        actionText: live.queryError ? qsTr("Edit search") : live.inThread ? qsTr("Back") :
                            live.query && live.canExpand ? (live.app.focusedAccount ? qsTr("Search focused mail") : qsTr("Search all downloaded mail")) :
                            live.query || live.onlyUnread ? qsTr("Clear search") : !live.syncing && !live.drafts && !live.unified && !["disconnected", "revoked"].includes(live.status) ? qsTr("Sync mail") : ""
                        onAction: {
                            if (live.queryError) live.search()
                            else if (live.inThread) live.returnTo(live.threadOrigin)
                            else if (live.query && live.canExpand) live.expandSearch()
                            else if (live.query || live.onlyUnread) live.clearSearch()
                            else live.request("sync", "")
                        }
                    }
                }
                Divider { visible: live.total > list.count }
                RowLayout {
                    visible: live.total > list.count
                    Layout.fillWidth: true
                    Layout.margins: 8
                    Tool {
                        glyph: "chevron-left"
                        iconOnly: true
                        text: qsTr("Newer messages")
                        enabled: !live.busy && live.offset > 0
                        onClicked: live.request("headers", String(Math.max(0, live.offset - 50)))
                    }
                    Ink {
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        objectName: "liveRange"
                        text: list.count ? qsTr("%1–%2 of %3").arg(live.offset + 1).arg(live.offset + list.count).arg(live.total)
                                         : qsTr("%1 remaining").arg(live.total)
                    }
                    Tool {
                        glyph: "chevron-right"
                        iconOnly: true
                        text: qsTr("Older messages")
                        enabled: !live.busy && live.offset + list.count < live.total
                        onClicked: live.request("headers", String(live.offset + list.count))
                    }
                }
            }
            Rectangle {
                visible: !live.narrow
                Layout.fillHeight: !splitPane.stacked
                Layout.fillWidth: splitPane.stacked
                implicitWidth: 1
                implicitHeight: 1
                color: theme.colors.divider
            }
            EmptyState {
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignVCenter
                visible: !live.narrow && !live.openedId && !live.selecting
                title: live.drafts ? qsTr("Select a draft to edit it.") : qsTr("Select a message to read it.")
                glyph: "mail"
            }
            ColumnLayout {
                visible: live.selecting && !live.narrow
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignVCenter
                spacing: 8
                Glyph { Layout.alignment: Qt.AlignHCenter; name: "archive"; size: 32; ink: theme.colors["text-muted"] }
                Ink { Layout.alignment: Qt.AlignHCenter; styleName: "heading"; text: qsTr("%1 messages selected").arg(live.picked.length) }
                Ink {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    muted: true
                    text: live.picked.every(m => m.account === live.picked[0].account) ? qsTr("Account · %1").arg(live.picked[0]?.account ?? "") : qsTr("Multiple accounts")
                }
                RowLayout {
                    Layout.alignment: Qt.AlignHCenter
                    enabled: !live.busy
                    Tool { primary: true; glyph: "archive"; action: live.app.commands.archive; showKeys: false }
                    Tool { framed: true; text: qsTr("Label"); glyph: "tag"; onClicked: labels.open() }
                    Tool { framed: true; text: qsTr("Mark read"); glyph: "mail-open"; enabled: live.batchWritable; onClicked: live.bulk("read") }
                }
            }
            ColumnLayout {
                id: readerPane
                visible: !!live.openedId
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0
                MessageScroll {
                    id: article
                    objectName: "liveArticle"
                    visible: !!live.openedId
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    contentHeight: textColumn.implicitHeight + 48
                    ColumnLayout {
                        id: textColumn
                        x: 24
                        y: 24
                        width: article.width - 48
                        spacing: 16
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            Ink {
                                Layout.fillWidth: true
                                Layout.maximumWidth: Math.ceil(implicitWidth)
                                styleName: "title"
                                text: live.current?.subject || qsTr("No subject")
                                wrapMode: Text.Wrap
                                Accessible.role: Accessible.Heading
                            }
                            LabelChip {
                                id: chip
                                objectName: "liveChip"
                                visible: !!name
                                name: live.current?.label ?? ""
                                hue: live.app.hueOf(name)
                            }
                            Item { Layout.fillWidth: true }
                            Ink {
                                objectName: "liveDate"
                                visible: !!live.current
                                muted: true
                                text: live.current ? Qt.formatDateTime(new Date(live.current.received * 1000), "ddd, MMM d, yyyy") : ""
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Avatar { name: live.current?.sender ?? ""; Layout.rightMargin: 8 }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0
                                Ink { Layout.fillWidth: true; styleName: "ui-strong"; text: live.current?.sender ?? "" }
                                RowLayout {
                                    spacing: 6
                                    Ink { visible: !!live.current?.inbox; styleName: "small"; muted: true; text: qsTr("To me ·") }
                                    AccountMark {
                                        objectName: "liveAccount"
                                        name: live.openedAccount
                                        hue: live.app.accountHue(name)
                                    }
                                }
                            }
                            Ink {
                                objectName: "liveTime"
                                Layout.rightMargin: star.visible || addresses.visible ? 4 : 0
                                styleName: "time"
                                muted: true
                                text: live.current ? live.clock(live.current.received) : ""
                            }
                            Tool {
                                id: star
                                objectName: "liveStar"
                                visible: live.messageOpen && !!live.current?.writable
                                iconOnly: true
                                action: live.app.commands.star
                                glyph: "star"
                                filled: !!live.current?.starred
                                iconInk: theme.colors[filled ? "status-warning" : "text-primary"]
                            }
                            Tool {
                                id: addresses
                                objectName: "liveAddresses"
                                visible: !!live.replyAddress || !!live.copies
                                iconOnly: true
                                glyph: "chevron-down"
                                current: live.showAddress
                                text: live.showAddress ? qsTr("Hide reply addresses") : qsTr("Show reply addresses")
                                onClicked: live.showAddress = !live.showAddress
                            }
                        }
                        Ink {
                            objectName: "liveAddressDetails"
                            Layout.fillWidth: true
                            visible: live.showAddress
                            wrapMode: Text.Wrap
                            muted: true
                            text: [live.replyAddress ? qsTr("Reply to %1").arg(live.replyAddress) : "",
                                live.copies ? qsTr("Reply all also includes %1").arg(live.copies) : ""].filter(Boolean).join("\n")
                        }
                        Ink {
                            visible: !!live.current?.pending
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            text: qsTr("Waiting for confirmation. Sync %1 to check this change.").arg(live.openedAccount)
                        }
                        Divider {}
                        Tool {
                            objectName: "liveCheckHtml"
                            visible: live.legacy || live.refreshHtml
                            enabled: !live.readerBusy
                            framed: true
                            text: live.refreshHtml ? qsTr("Check for HTML…") : qsTr("Check for attachments…")
                            onClicked: {
                                live.problem = ""
                                live.processed = 0
                                live.operation = "read"
                                if (!live.service.mail("refresh-body", live.openedAccount, live.openedId, live.openedGeneration)) {
                                    live.operation = ""
                                    live.problem = live.describe("busy")
                                }
                            }
                        }
                        Loader {
                            id: news
                            objectName: "connectedNewsletter"
                            Layout.fillWidth: true
                            // Keep the view through the gap between two HTML responses.
                            // Drop it on close, lock or a plain-text-only response.
                            readonly property bool formatted: !!live.newsletterData || !!live.htmlUrl
                            active: !!live.openedId && !live.app.locked && (formatted || !live.body)
                            visible: active && (formatted || !!item?.fadingOut)
                            sourceComponent: Newsletter {
                                sheet: live.newsletterData
                                documentUrl: live.htmlUrl
                                service: live.service
                                viewport: article
                                imageCount: live.imageCount
                                shown: live.shownImages
                                busy: live.readerBusy
                                onShowImages: live.loadImages(true)
                                onPrivacy: live.app.readingPrivacy()
                                messageSize: live.app.messageSize
                            }
                        }
                        Ink {
                            visible: live.extracted && !news.formatted
                            Layout.fillWidth: true
                            muted: true
                            wrapMode: Text.Wrap
                            text: qsTr("Showing text from HTML. Remote content is blocked.")
                        }
                        Ink {
                            objectName: "liveBody"
                            visible: !news.formatted || !!news.item?.showText
                            Layout.fillWidth: true
                            Layout.maximumWidth: 640
                            text: live.body
                            elide: Text.ElideNone
                            font.pixelSize: live.app.messageSize
                            lineHeight: Math.round(spec.height * font.pixelSize / spec.size)
                            wrapMode: Text.Wrap
                            styleName: "reading"
                        }
                        Repeater {
                            model: live.files
                            Rectangle {
                                id: fileRow
                                required property var modelData
                                objectName: "liveFile-" + modelData.part
                                Layout.fillWidth: true
                                implicitHeight: 46
                                radius: theme.assets.sizes["radius-md"]
                                color: "transparent"
                                border.color: theme.colors.divider
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 12
                                    anchors.rightMargin: 4
                                    spacing: 10
                                    Glyph { name: "file" }
                                    Ink {
                                        Layout.fillWidth: true
                                        styleName: "ui-strong"
                                        text: fileRow.modelData.name
                                        elide: Text.ElideMiddle
                                    }
                                    Ink {
                                        muted: true
                                        styleName: "small"
                                        text: live.savedPart === fileRow.modelData.part ? qsTr("Saved") :
                                            fileRow.modelData.size == null ? "" : Qt.locale().formattedDataSize(fileRow.modelData.size)
                                    }
                                    Tool {
                                        objectName: "uploadPart-" + fileRow.modelData.part
                                        enabled: !live.busy && !live.service.busy
                                        plain: true
                                        text: qsTr("Upload…")
                                        Accessible.name: qsTr("Upload %1 to WebDAV").arg(fileRow.modelData.name)
                                        onClicked: webDav.begin(fileRow.modelData)
                                    }
                                    Tool {
                                        objectName: "previewPart-" + fileRow.modelData.part
                                        visible: /\.(png|jpe?g|gif|webp)$/i.test(fileRow.modelData.name) &&
                                            (fileRow.modelData.size == null || fileRow.modelData.size <= 3145728)
                                        enabled: !live.readerBusy
                                        plain: true
                                        text: qsTr("Preview")
                                        Accessible.name: qsTr("Preview %1").arg(fileRow.modelData.name)
                                        onClicked: thumbnail.show(fileRow.modelData)
                                    }
                                    Tool {
                                        plain: true
                                        enabled: !live.readerBusy
                                        text: qsTr("Save as…")
                                        Accessible.name: qsTr("Save %1 as…").arg(fileRow.modelData.name)
                                        onClicked: live.saveFile(fileRow.modelData)
                                    }
                                }
                            }
                        }
                        Tool {
                            visible: !live.body && !live.busy && !!live.problem
                            text: qsTr("Retry")
                            framed: true
                            onClicked: live.read(list.currentIndex)
                        }
                    }
                }
                RowLayout {
                    visible: !!live.body
                    enabled: live.canRespond
                    Layout.fillWidth: true
                    Layout.margins: 24
                    Layout.topMargin: 8
                    spacing: 8
                    Tool {
                        objectName: "liveReply"
                        Layout.fillWidth: true
                        Layout.preferredHeight: 48
                        Layout.minimumWidth: 96
                        text: qsTr("Reply to %1").arg((live.current?.sender || live.openedAccount).split(" ")[0])
                        glyph: "reply"
                        glyphSize: 18
                        framed: true
                        muted: true
                        action: live.app.commands.reply
                    }
                    Tool {
                        objectName: "liveReplyAll"
                        visible: !!live.copies
                        action: live.app.commands.replyAll
                        showKeys: false
                        framed: true
                    }
                    Tool {
                        objectName: "liveForward"
                        action: live.app.commands.forward
                        showKeys: false
                        framed: true
                    }
                }
            }
        }
    }
}
