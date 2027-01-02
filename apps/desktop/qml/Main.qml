import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Plunder
import "controls"

ApplicationWindow {
    id: win
    width: 1440
    height: 1024
    minimumWidth: 640
    minimumHeight: 480
    property var profileSettings: null
    readonly property var saved: profileSettings?.initial ?? ({})
    function saveSettings(group, changes) {
        if (!profileSettings || !initialized) return true
        if (profileSettings.save(group, changes)) return true
        settingsError.show(qsTr("Couldn’t save preferences. Try again or check your profile folder."), false)
        return false
    }
    property var formats: null
    property var profiles: null
    property var providers: null
    property var appLock: null
    property var autoLock: null
    property bool startHidden: false
    readonly property bool locked: appLock?.locked ?? false
    property var mailWindow: null
    property bool unified: false
    readonly property color sidebarDivider: unified && theme.colors["mail-divider"]
        ? theme.colors["mail-divider"] : theme.colors["divider-sidebar"]
    // The adapter measures native controls in content coordinates. AppKit
    // and Qt can use different layout directions.
    property int buttonClearance: 0
    property bool buttonsRight: false
    property int headerShift: 0
    readonly property bool mirroredButtons: buttonsRight !== (Qt.locale().textDirection === Qt.RightToLeft)
    readonly property int leadingInset: unified && !wide && !mirroredButtons ? buttonClearance : 0
    readonly property int trailingInset: unified && mirroredButtons ? buttonClearance : 0
    readonly property int tabSpace: unified && mailTabStrip.visible ? mailTabStrip.height : 0
    property bool initialized: false
    Component.onCompleted: {
        if (mailWindow) {
            unified = mailWindow.prepare(win)
            // Qt 6.9+ automatically pads ApplicationWindow for the toolbar.
            if (unified) {
                win["topPadding"] = Qt.binding(() => 0)
                drawer.topPadding = 0
            }
        }
        const appearance = saved.appearance ?? {}
        if (typeof appearance.theme === "string") theme.restoreChoice(appearance.theme)
        if (listLayouts.includes(appearance.listLayout)) listLayout = appearance.listLayout
        if (messageSizes.includes(appearance.messageSize)) messageSize = appearance.messageSize
        if ([0, 1, 2, 3].includes(appearance.previewLines)) previewLines = appearance.previewLines
        for (const key of ["subjectFirst", "senderPhotos", "senderIcons", "collapseSidebar"])
            if (typeof appearance[key] === "boolean") win[key] = appearance[key]
        initialized = true
        if (!startHidden) {
            if (locked) shield.present()
            else show()
        } else if (!locked) {
            providers?.refresh()
        }
    }
    // An attached service owns the schedule, including while every window
    // is closed. Progress uses an opaque connection ID and counts. Each window reads its own view.
    readonly property var mailJob: !backend.disconnected && backend.background_mail
                                   ? JSON.parse(backend.background_mail) : null
    onMailJobChanged: {
        const running = !!mailJob?.running
        providers?.serviceProgress(running, mailJob?.headers ?? 0, !!mailJob?.failed,
                                   !!mailJob?.run && !locked, mailJob ?? {})
        if (running && mailJob.page && !locked && visible) live.committedPage()
    }
    function stopMailSync() {
        if (mailJob?.running) backend.stop_mail(mailJob.run)
        else providers.stopSync()
    }
    // Wake for a newly due account, including one connected after startup.
    // Refreshing the same deadline after Stop must not immediately restart it.
    readonly property string dueMail: mailJob && !locked && providers
        ? JSON.stringify(providers.accounts.filter(a => a.nextSync != null && a.nextSync <= Date.now()/1000)
                         .map(a => [a.account, a.generation, a.nextSync])) : "[]"
    onDueMailChanged: if (dueMail !== "[]" && !mailJob?.running) backend.check_mail()
    Timer {
        interval: 30000
        repeat: true
        triggeredOnStart: true
        running: !!win.profiles && win.initialized && win.visible && !win.locked && !win.masked &&
            !prefs.visible && !editor.visible && !live.popupOpen
        onTriggered: win.profiles.checkSchedule()
    }
    Connections {
        target: win.profiles
        function onScheduledLaunch(target, opened) {
            if (!opened) toast.show(qsTr("Couldn’t open scheduled profile %1. Check Profiles.").arg(target), false)
        }
    }
    // Compatibility for a disposable profile or an older, shared service.
    Timer {
        running: win.initialized && !win.locked && win.hasConnections &&
                 (backend.disconnected || backend.background_mail === "null") &&
                 win.providers.accounts.some(a => a.nextSync != null)
        interval: 15000
        repeat: true
        triggeredOnStart: true
        onTriggered: checkMail.restart()
    }
    Timer {
        id: checkMail
        interval: 250
        onTriggered: {
            if (!win.mailJob && !win.locked && !prefs.visible && !editor.visible && !live.popupOpen)
                win.providers?.poll(win.visible ? live.syncView() : {}, true)
        }
    }
    Timer {
        interval: 60000
        running: !win.mailJob && win.visible && !win.locked && !!win.providers
        repeat: true
        onTriggered: if (!prefs.visible && !editor.visible && !live.popupOpen) win.providers.poll(live.syncView())
    }
    LockWindow {
        id: shield
        guard: win.appLock
        onClosing: close => {
            if (live.editingNote || editor.dirty || editor.hasRecovery || win.appLock?.busy) close.accepted = false
        }
    }
    function lockMail() {
        if (appLock && !appLock.lock()) toast.show(qsTr("Couldn’t lock Plunder. Try again."), false)
    }
    onLockedChanged: {
        if (!initialized) return
        if (locked) {
            quitPrompt.close()
            selection.clear()
            const present = visible && visibility !== Window.Minimized
            hide()
            if (present) shield.present()
        } else {
            show()
            shield.hide()
            requestActivate()
            if (navigating) restoreMailFocus()
        }
    }
    property bool demoMode: false
    readonly property bool hasConnections: (providers?.accounts?.length ?? 0) > 0
    readonly property bool awaitingAccounts: !!providers?.awaitingAccounts
    readonly property bool connected: awaitingAccounts || (hasConnections && !demoMode)
    readonly property alias connectedMail: live
    readonly property bool settingsOpen: prefs.visible
    onSettingsOpenChanged: if (!settingsOpen && connected) {
        Qt.callLater(live.ensure)
        checkMail.restart()
    }
    onHasConnectionsChanged: if (!hasConnections) demoMode = false
    title: (connected ? qsTr("Plunder · Mail") : qsTr("Plunder · Sample inbox")) + (profiles && profiles.current !== "default" ? " · " + profiles.current : "")
    color: theme.colors["surface-window"]
    // Popups and the toast inherit this along with the panes.
    LayoutMirroring.enabled: Qt.locale().textDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    onClosing: close => {
        if (live.editingNote) {
            close.accepted = false
            return
        }
        if (!editor.dirty && !editor.hasRecovery) return
        close.accepted = false
        editor.resume()
        editor.cancel(true)
    }
    palette.window: color
    palette.windowText: theme.colors["text-primary"]
    palette.placeholderText: theme.colors["text-muted"]
    palette.text: theme.colors["text-primary"]
    palette.buttonText: theme.colors["text-primary"]
    palette.button: theme.colors["surface-raised"]
    palette.base: theme.colors["surface-raised"]
    palette.highlight: theme.colors["accent-fill"]
    palette.highlightedText: theme.colors["accent-on-fill"]
    palette.toolTipBase: theme.colors["surface-raised"]
    palette.toolTipText: theme.colors["text-primary"]
    font.pixelSize: theme.assets.type.ui.size
    readonly property var listLayouts: ["SingleStream", "Compact", "Dense", "Traditional", "Custom"]
    readonly property var messageSizes: [12, 14, 16, 18, 20, 24]
    function chooseTheme(name) {
        theme.choice = name
        saveSettings("appearance", {theme: name})
    }
    onListLayoutChanged: saveSettings("appearance", {listLayout})
    onSubjectFirstChanged: saveSettings("appearance", {subjectFirst})
    onPreviewLinesChanged: saveSettings("appearance", {previewLines})
    onSenderPhotosChanged: saveSettings("appearance", {senderPhotos})
    onSenderIconsChanged: saveSettings("appearance", {senderIcons})
    onMessageSizeChanged: saveSettings("appearance", {messageSize})
    onCollapseSidebarChanged: saveSettings("appearance", {collapseSidebar})
    property string listLayout: "SingleStream"
    property bool subjectFirst: true
    property int previewLines: 2
    property bool senderPhotos: false
    property bool senderIcons: false
    property int messageSize: theme.assets.type.reading.size
    property string readerPosition: "right"
    property bool collapseSidebar: true
    readonly property bool canDock: width >= 1120 || (!collapseSidebar && width >= 960)
    property bool sidebarRequested: true
    readonly property bool wide: canDock && (!unified || sidebarRequested)
    readonly property bool sidebarShown: wide || drawer.visible
    readonly property bool sidebarAvailable: !masked && !locked &&
        (navigating || drawer.visible || (inAgenda && workspace.searching))
    readonly property int listWidth: Math.min(359, width - (wide ? sidebarWidth : 0) - 481)
    // Keep at least 288 for the list and 480 for the reader when pinned.
    readonly property int sidebarWidth: Math.min(232, Math.max(184, width - 769))
    readonly property bool narrow: width < 900 || readerPosition === "hidden"
    readonly property bool bottom: !narrow && readerPosition === "bottom"
    onReaderPositionChanged: {
        if (readerPosition === "hidden") reading = false
        if (initialized) { tabs.remember(); mailTabs.remember() }
    }
    onViewChanged: if (initialized) tabs.remember()
    property bool reading: true
    property string view: "inbox"
    property string query: ""
    property bool onlyUnread: false
    property int position: 0
    // The selected message, so the selection follows it when rows move.
    property string selectedKey: ""
    function coverHeight(w) { return Math.min(narrow ? 220 : 240, w * .35) }
    function messageKey(m) { return m ? m.accountId + ":" + m.id : "" }
    property string pluginAccount: "work"
    readonly property var followUpAccounts: !locked && !backend.disconnected && backend.preferences ? JSON.parse(backend.preferences) : null
    readonly property var pluginPrefs: followUpAccounts?.[pluginAccount] ?? null
    readonly property var readerPrefs: followUpAccounts?.[current?.accountId] ?? null
    readonly property bool followUpsEnabled: visible && !connected && !!readerPrefs?.enabled &&
        !readerPrefs.paused && !!readerPrefs.options.action
    onPluginAccountChanged: pluginFailed = false
    property bool pluginFailed: false
    property bool configuring: false
    onPluginPrefsChanged: configuring = false
    function configurePlugin(version, key, value) {
        pluginFailed = !pluginPrefs || !backend.configure(JSON.stringify([pluginAccount, version, key, value]))
        configuring = !pluginFailed
    }
    readonly property var agenda: visible && !locked && !backend.disconnected && backend.agenda ? JSON.parse(backend.agenda) : null
    readonly property var reminderRows: agenda?.rows ?? []
    property string reminderToken: ""
    function bucket(row) {
        return !row ? "" : row.done ? "completed"
            : row.time < Date.UTC(2026, 11, 29) ? "today" : "upcoming"
    }
    function reminderHeader(row) {
        if (!row) return null
        const messages = windowed ? state.reminderMails : state.messages
        return messages?.find(m => m.accountId === row.account && m.id === row.messageId) ?? null
    }
    readonly property var agendaMatches: reminderRows.filter(r => {
        if (bucket(r) !== agendaView) return false
        const mail = reminderHeader(r)
        return mail && [mail.sender, mail.subject, mail.account].join(" ").toLowerCase().includes(workspace.filter)
    })
    readonly property var reminder: agendaMatches.find(r => r.version === reminderToken) ??
        agendaMatches[0] ?? reminderRows[0] ?? null
    readonly property string reminderView: bucket(reminder)
    readonly property var agendaViews: [
        {key: "today", name: qsTr("Due today"), icon: "clock", section: qsTr("Follow-ups")},
        {key: "upcoming", name: qsTr("Upcoming"), icon: "calendar"},
        {key: "completed", name: qsTr("Completed"), icon: "circle-check"}
    ]
    property string agendaView: ""
    readonly property bool inAgenda: !!agendaView
    readonly property string activeView: connected ? live.route : agendaView || view
    readonly property var reminderMail: reminderHeader(reminder)
    onAgendaChanged: {
        if (windowed && inAgenda) requestWindow()
        if (!agenda && inAgenda) {
            agendaView = ""
            if (navigating && visible) restoreMailFocus()
        }
    }
    function reviseReminder(version, time) {
        const target = agendaMatches.find(r => r.version === version)
        if (!target || target.pending || !backend.revise(JSON.stringify([target.account, version, time])))
            toast.show(qsTr("Couldn’t update reminder. Try again."), false)
    }
    function openReminderMail() {
        const mail = reminderMail
        if (mail) openSampleMail(mail)
    }
    function openSampleMail(mail) {
        navigate(mail.folder === "inbox" ? "account:" + mail.accountId : mail.folder)
        if (windowed) {
            selectedKey = messageKey(mail)
            requestWindow()
            reading = true
            if (narrow) reader.read()
            return
        }
        openRow(rows.findIndex(m => messageKey(m) === messageKey(mail)))
    }
    readonly property bool draftChecksEnabled: visible && !locked && !backend.disconnected && backend.draft_checks_enabled
    property bool checkingDraft: false
    function checkSelectedDraft() {
        if (!registry.checkDraft.enabled) return
        checkingDraft = backend.check_draft(JSON.stringify(target(current)))
        if (!checkingDraft) toast.show(qsTr("Couldn’t start draft checks."), false)
    }
    function openFollowUp() {
        if (!registry.followUp.enabled) return
        if (narrow && !reading) openRow(position)
        reader.openFollowUp()
    }
    function scheduleReminder(time, cancel) {
        if (!followUpsEnabled || !backend.remind(JSON.stringify([target(current), time, cancel]))) {
            toast.show(qsTr("Couldn’t queue reminder. Try again."), false)
            return false
        }
        return true
    }
    function target(m) { return {accountId: m.accountId, id: m.id} }
    readonly property bool disconnected: backend.disconnected
    function checkpoint(draft) { return backend.checkpoint(JSON.stringify(draft)) }
    function reconnect() { backend.start() }
    property var committed: ({messages: []})
    readonly property alias sampleSelection: selection
    SampleSelection { id: selection; app: win; service: backend; feedback: toast }
    MailboxEdits { id: edits; app: win; service: backend; feedback: toast }
    readonly property var state: edits.project(committed)
    readonly property int pendingCount: edits.pending.length
    readonly property bool pendingMove: !!edits.move
    readonly property bool ready: state.revision !== undefined
    onReadyChanged: {
        if (ready && appLock) appLock.watchProfile()
        if (ready) Qt.callLater(tabs.restore)
    }
    // Small profiles fit in one window. Larger profiles keep the total
    // separate from the loaded rows, with a pinned offscreen selection.
    property bool windowed: false
    property int windowToken: 0
    property bool installing: false
    property bool pendingWindow: false
    property bool changingView: false
    property int viewportCenter: -1
    readonly property int rowCount: windowed ? state.total ?? 0 : rows.length
    function rowAt(i) {
        if (!windowed) return rows[i] ?? null
        return rows[i - state.start] ?? (state.position === i ? state.selected : null)
    }
    function requestWindow(center = -1) {
        if (!windowed) return
        ++windowToken
        pendingWindow = true
        viewportCenter = center
        Qt.callLater(sendWindow)
    }
    function sendWindow() {
        if (!windowed || !pendingWindow) return
        const key = selectedKey.split(":")
        backend.viewport(windowToken, JSON.stringify({
            view, unread: onlyUnread, query, position,
            reminders: inAgenda ? reminderRows.map(r => ({accountId:r.account, id:r.messageId})) : [],
            selected: selectedKey ? {accountId: key[0], id: Number(key[1])} : null,
            center: viewportCenter < 0 ? null : viewportCenter,
            preview: find.visible ? searchText : null
        }))
    }
    function scrollWindow(center) {
        if (!windowed || installing || changingView || !state.total || center < 0) return
        const edge = Math.min(20, Math.floor(rows.length / 4))
        if ((state.start > 0 && center < state.start + edge)
            || (state.start + rows.length < state.total && center >= state.start + rows.length - edge))
            requestWindow(center)
    }
    function installWindow(token, update) {
        if (!windowed || token !== windowToken) return
        installing = true
        pendingWindow = false
        if (JSON.stringify(accounts) !== JSON.stringify(update.accounts)) accounts = update.accounts
        position = update.position
        selectedKey = messageKey(update.selected)
        committed = update
        changingView = false
        if (!rowCount) reading = false
        installing = false
    }
    function updateHeaders(update) {
        if (update.windowed) {
            windowed = true
            requestWindow()
            return
        }
        if (update.header) {
            const key = messageKey(update.header)
            const messages = committed.messages.filter(m => messageKey(m) !== key)
            messages.splice(update.index, 0, update.header)
            update.messages = messages
        }
        if (JSON.stringify(accounts) !== JSON.stringify(update.accounts)) accounts = update.accounts
        if (!update.messages) {
            // Account changes don't fetch message bodies or alter message keys.
            update.messages = committed.messages.map(m => Object.assign({}, m, {
                account: accounts.find(a => a.accountId === m.accountId).name
            }))
        }
        committed = update
    }
    property var accounts: []
    readonly property var labels: [
        {name: "Studio", icon: "tag", hue: "teal"},
        {name: "Travel", icon: "tag", hue: "orange"},
        {name: "Receipts", icon: "tag", hue: "purple"}
    ]
    readonly property var focusedAccount: providers?.accounts.find(a => a.focused)
    readonly property var unifiedAccounts: focusedAccount ? [focusedAccount] : providers?.accounts ?? []
    readonly property int providerUnread: unifiedAccounts.reduce((n, row) => n + (row.inboxUnread ?? row.unread ?? 0), 0)
    readonly property var savedFolders: (providers?.accounts ?? []).reduce((folders, row) => folders.concat(
        (row.smartFolders ?? []).map(f => ({
            key: "smart:" + row.account + ":" + f.name, account: row.account, filter: f,
            name: providers.accounts.length > 1 ? qsTr("%1 · %2").arg(f.name).arg(row.account) : f.name,
            icon: "folder"
        }))), [])
    readonly property var views: awaitingAccounts ? [] : connected ? [
        {key: "provider:*", name: focusedAccount ? qsTr("Focus · %1").arg(focusedAccount.focusSender || focusedAccount.focusLabel || focusedAccount.account) : providers.accounts.length === 1 ? qsTr("Inbox") : qsTr("Unified inbox"), icon: "inbox"},
        {key: "live:stars", name: qsTr("Starred"), icon: "star"},
        {key: "live:drafts", name: qsTr("Drafts"), icon: "file"},
        ...(providers.accounts.some(a => a.sender || a.pendingCount) ?
            [{key: "live:pending", name: qsTr("Pending"), icon: "clock"}] : []),
        ...(providers.accounts.some(a => a.reminderScope) ?
            [{key: "live:follow-ups", name: qsTr("Follow-ups"), icon: "clock"}] : []),
        {key: "live:attachments", name: qsTr("Attachments"), icon: "paperclip"},
        {key: "live:notes", name: qsTr("Notes"), icon: "file"},
        {key: "live:snoozed", name: qsTr("Snoozed"), icon: "clock"},
        {key: "live:sent", name: qsTr("Sent"), icon: "send"},
        {key: "live:archive", name: qsTr("Archive"), icon: "archive"},
        {key: "live:trash", name: qsTr("Trash"), icon: "trash-2"},
        ...providers.accounts.map((row, i) => ({
            key: "provider:" + row.account, name: row.account, icon: "mail", hue: accountHue(row.account),
            section: i === 0 ? qsTr("Accounts") : ""
        })),
        ...savedFolders.map((row, i) => Object.assign({section: i === 0 ? qsTr("Smart folders") : ""}, row)),
        ...labels.map((row, i) => ({key: "live:label:" + row.name, name: row.name,
            icon: row.icon, hue: row.hue, section: i === 0 ? qsTr("Local labels") : ""}))
    ] : [
        {key: "inbox", name: qsTr("Unified inbox"), icon: "inbox"},
        {key: "stars", name: qsTr("Starred"), icon: "star"},
        {key: "drafts", name: qsTr("Drafts"), icon: "file"},
        {key: "sent", name: qsTr("Sent"), icon: "send"},
        {key: "archive", name: qsTr("Archive"), icon: "archive"},
        {key: "trash", name: qsTr("Trash"), icon: "trash-2"},
        ...section(accounts, qsTr("Accounts")),
        ...section(labels, qsTr("Labels")),
        ...(agenda ? agendaViews : [])
    ]
    readonly property string viewTitle: views.find(item => item.key === view)?.name ?? ""
    function section(items, title) {
        return items.map((item, i) => Object.assign({key: item.accountId ? "account:" + item.accountId : item.name,
            icon: item.accountId === "work" ? "briefcase" : "user", section: i ? "" : title}, item))
    }
    // Distinct until there are more accounts than named colors. Choosing a
    // color per connected account needs a stored setting.
    function accountHue(name) {
        const hues = ["blue", "purple", "teal", "orange", "pink", "gray"]
        return hues[Math.max(0, (providers?.accounts ?? []).findIndex(a => a.account === name)) % hues.length]
    }
    function hueOf(name) {
        return labels.find(item => item.name === name)?.hue ?? "gray"
    }
    function matches(m, key) {
        if (m.snoozeUntil && (key === "inbox" || key.startsWith("account:"))) return false
        if (key === "stars") return m.starred && m.folder !== "trash"
        if (key === "inbox") return m.folder === key && accounts.some(a => a.accountId === m.accountId && a.unified)
        const account = accounts.find(item => "account:" + item.accountId === key)
        if (account) return m.folder === "inbox" && m.accountId === account.accountId
        return m.folder === key || (m.folder !== "trash" && m.label === key)
    }
    function countFor(key) {
        if (key.startsWith("smart:")) return ""
        if (key === "provider:*") return providerUnread ? String(providerUnread) : ""
        if (key.startsWith("provider:")) {
            const row = providers.accounts.find(a => a.account === key.slice(9))
            return row?.unread ? String(row.unread) : ""
        }
        if (key.startsWith("live:")) {
            const folder = key.slice(5)
            const rows = ["drafts", "pending"].includes(folder) ? providers.accounts : unifiedAccounts
            const total = rows.reduce((sum, row) => sum +
                (folder === "drafts" ? row.drafts ?? 0 : folder === "pending" ? row.pendingCount ?? 0 : row.badges?.[folder] ?? 0), 0)
            return total ? String(total) : ""
        }
        if (agendaViews.some(v => v.key === key)) {
            const count = reminderRows.filter(r => bucket(r) === key).length
            return count ? String(count) : ""
        }
        if (windowed) return state.counts?.[key] ? String(state.counts[key]) : ""
        const count = state.messages.filter(m => matches(m, key) && (key === "drafts" || m.unread)).length
        return count ? String(count) : ""
    }
    // Search the service's local bodies without downloading them to the list.
    property int searchToken: 0
    property var results: Object.create(null)
    readonly property string searchText: (find.visible ? find.text : query).trim()
    function refreshSearch() {
        ++searchToken
        if (ready && searchText) backend.search(searchToken, searchText)
    }
    onSearchTextChanged: {
        if (windowed) requestWindow()
        else refreshSearch()
    }
    onCommittedChanged: {
        edits.reconcile()
        if (!windowed) refreshSearch()
    }
    function search(text) {
        const wanted = text.trim()
        const hits = results[wanted]
        return state.messages.filter(m => matches(m, view) && (!onlyUnread || m.unread) &&
            (!wanted || hits?.includes(messageKey(m))))
    }
    readonly property var rows: windowed ? state.messages : search(query)
    readonly property var selectedHeader: changingView ? null : rowAt(position)
    function contentKey(m) { return m ? messageKey(m) + "/" + m.contentRevision : "" }
    readonly property string selectedContent: contentKey(selectedHeader)
    property var detail: null
    property int detailToken: 0
    property bool detailFailed: false
    property string pendingEdit: ""
    readonly property var current: {
        if (!detail || contentKey(detail) !== contentKey(selectedHeader)) return selectedHeader
        return Object.assign({}, selectedHeader, {body: detail.body, envelope: detail.envelope, earlier: detail.earlier,
            sheet: detail.sheet, previewCover: detail.previewCover, coverSizeMB: detail.coverSizeMB})
    }
    readonly property bool loaded: current?.body !== undefined
    readonly property string requestedContent: visible && !locked && (!narrow || reading || pendingEdit) ? selectedContent : ""
    onVisibleChanged: {
        if (visible && locked) {
            hide()
            shield.present()
            return
        }
        if (visible && !locked) providers?.refresh()
        if (!visible) {
            providers?.closeReader()
            live.clear()
            outbox.close()
            pendingEdit = ""
            detail = null
        }
    }
    onSelectedContentChanged: {
        pendingEdit = ""
        detail = null
        detailFailed = false
    }
    onRequestedContentChanged: {
        ++detailToken
        Qt.callLater(fetchDetail)
    }
    function fetchDetail() {
        if (!requestedContent || loaded) return
        detailFailed = false
        backend.fetch(++detailToken, JSON.stringify(target(selectedHeader)))
    }
    onRowsChanged: {
        if (windowed) return
        const moved = rows.findIndex(m => messageKey(m) === selectedKey)
        position = moved >= 0 ? moved : Math.max(0, Math.min(position, rows.length - 1))
        selectedKey = messageKey(rows[position])
        if (!rows.length && ready) reading = false
    }
    onPositionChanged: {
        if (installing) return
        selectedKey = messageKey(rowAt(position))
        if (windowed && (pendingWindow || !selectedKey)) requestWindow()
        else scrollWindow(position)
    }
    onCanDockChanged: if (canDock && initialized) drawer.close()
    onWideChanged: if (!wide && initialized && dock.activeFocus) Qt.callLater(focusContent)
    function focusContent() {
        if (!navigating) return
        // Revealing the current row would move a scrolled list.
        if (!connected && !inAgenda && (!narrow || !reading))
            rowView.forceActiveFocus(Qt.TabFocusReason)
        else restoreMailFocus()
    }
    // The list and its focus go away when the window shrinks to the reader.
    onNarrowChanged: if (!connected && !inAgenda && narrow && reading && navigating) reader.read()
    Mailbox {
        id: backend
        objectName: "mailbox"
        Component.onCompleted: start()
        onStopped: Qt.quit()
        // The old subscription may have closed during a detail read.
        onRestartingChanged: if (!restarting && !disconnected) Qt.callLater(win.fetchDetail)
        onDraft_checked: payload => {
            win.checkingDraft = false
            if (!win.navigating || !registry.checkDraft.enabled) return
            const result = JSON.parse(payload)
            if (!result) toast.show(qsTr("Draft checks unavailable."), false)
            else if (win.messageKey(result.target) + "/" + result.revision === win.selectedContent)
                draftReview.present(result)
        }
        onBulk_finished: (accepted, changed, revision) => selection.finish(accepted, changed, revision)
        onEdited: (token, accepted, revision, movement) => edits.receipt(token, accepted, revision, movement)
        onActivated_mail: payload => win.activateMail(JSON.parse(payload))
        onHeaders: payload => win.updateHeaders(JSON.parse(payload))
        onWindowReady: (token, payload) => win.installWindow(token, JSON.parse(payload))
        onHits: (token, payload) => {
            if (token !== win.searchToken) return
            const page = JSON.parse(payload)
            if (page.revision !== win.state.revision) return
            const hits = Object.create(null)
            if (win.query) hits[win.query] = win.results[win.query]
            hits[win.searchText] = page.messages.map(m => win.messageKey(m))
            win.results = hits
        }
        onDetail: (token, payload) => {
            if (token !== win.detailToken || !win.requestedContent) return
            const message = payload ? JSON.parse(payload) : null
            if (win.contentKey(message) !== win.requestedContent) {
                win.detailFailed = true
                win.pendingEdit = ""
                return
            }
            win.detail = message
            if (win.pendingEdit === win.requestedContent) {
                win.pendingEdit = ""
                win.compose(true)
            }
        }
        onDisconnectedChanged: {
            if (disconnected) {
                win.checkingDraft = false
                win.providers?.closeReader()
                win.reading = false
                if (!editor.connectedDraft) {
                    editor.resetRecovery()
                    editor.saving = false
                }
                ++win.windowToken
                win.pendingWindow = false
                win.changingView = false
                win.committed = {messages: []}
                selection.reset()
                edits.pending = []
                win.windowed = false
                win.results = Object.create(null)
                win.detail = null
                toast.hide()
            }
        }
        onRejected: action => {
            if (action === "configure") {
                win.configuring = false
                win.pluginFailed = true
                return
            }
            if (action === "revise") {
                if (!win.locked) toast.show(qsTr("Reminder changed or unavailable. Try again."), false)
                return
            }
            if (action === "remind") {
                if (!win.locked) toast.show(qsTr("Couldn’t queue reminder. Try again."), false)
                return
            }
            if (action === "checkpoint" || action === "clear") {
                editor.recoveryResult(false)
                return
            }
            if (action === "account") {
                prefs.failed = true
                return
            }
            if (action === "save") {
                editor.saving = false
                editor.saveFailed = true
            } else toast.show(qsTr("Couldn’t update this mailbox."), false)
        }
        onApplied: (action, revision) => {
            if (action === "revise") return
            if (action === "remind") {
                if (!win.locked) toast.show(qsTr("Reminder queued"), false)
                return
            }
            if (action === "checkpoint" || action === "clear") {
                editor.recoveryResult(true)
                return
            }
            if (action === "save") {
                editor.resetRecovery()
                editor.saving = false
                editor.close()
                win.showSavedDraft()
                return
            }
            win.reportMove(action, revision)
        }
    }

    function reportMove(action, revision) {
        const moved = {trash: qsTr("Moved to trash"), archive: qsTr("Archived"), restore: qsTr("Restored")}[action]
        if (moved && (win.state.moveRevision ?? 0) <= revision) {
            toast.revision = revision
            toast.show(moved, revision > 0)
        } else if (action === "undo") toast.hide()
    }

    function notifyAccepted(alreadyConfirmed = false) {
        toast.show(alreadyConfirmed ? qsTr("Server acceptance was already confirmed.") : qsTr("Message accepted by the mail server."), false)
    }
    function pendingMail(draft = null) { outbox.begin(draft) }
    PendingMail { id: outbox; app: win; service: backend }
    function openProvider(account) {
        drawer.close()
        prefs.close()
        demoMode = false
        live.begin(account)
    }
    function navigate(key) {
        selection.clear()
        if (key.startsWith("provider:")) { openProvider(key.slice(9)); return }
        if (connected) {
            drawer.close()
            const saved = savedFolders.find(row => row.key === key)
            if (saved) live.begin(saved.account, "all", [], false, Object.assign({savedKey:key}, saved.filter))
            else if (key === "inbox" || key.startsWith("live:")) live.begin("*", key === "inbox" ? key : key.slice(5))
            return
        }
        if (agenda && agendaViews.some(v => v.key === key)) {
            agendaView = key
            if (windowed) requestWindow()
            drawer.close()
            workspace.reveal()
            return
        }
        agendaView = ""
        changingView = windowed
        view = key
        query = ""
        onlyUnread = false
        position = 0
        if (windowed) {
            selectedKey = ""
            requestWindow()
        }
        reading = false
        drawer.close()
        list.reveal()
    }
    // Saved drafts move to the top of the header list.
    function showSavedDraft() {
        navigate("drafts")
        selectedKey = ""
    }
    function filterUnread() {
        changingView = windowed
        onlyUnread = !onlyUnread
        requestWindow()
        list.reveal()
    }
    function setQuery(value) {
        changingView = windowed
        query = value.trim()
        // New results start at the top. Clearing them keeps the selection.
        if (query) {
            position = 0
            if (windowed) selectedKey = ""
        }
        requestWindow()
        reading = false
        list.reveal()
    }
    function openRow(index) {
        if (connected) { live.read(live.position); return }
        if (changingView || index < 0 || index >= rowCount) return
        position = index
        reading = true
        if (!narrow) list.reveal()
        else reader.read()
    }
    function step(delta) {
        if (connected) { live.step(delta); return }
        if (!rowCount || changingView) return
        position = Math.max(0,Math.min(rowCount-1,position+delta))
        if (!narrow || !reading) list.reveal()
    }
    function back() {
        if (selection.active) { selection.done(); return }
        if (connected) { live.back(); return }
        if (inAgenda) {
            if (workspace.filter) workspace.clearFilter()
            else { agendaView = ""; restoreMailFocus() }
            return
        }
        if (narrow && reading) reading = false
        else if (query) setQuery("")
        else if (onlyUnread) filterUnread()
        list.reveal()
    }
    function restoreMailFocus() {
        if (connected) { live.reveal(); return }
        if (inAgenda) { workspace.reveal(); return }
        if (narrow && reading) reader.read()
        else list.reveal()
    }
    function openDrawer() { if (!canDock) drawer.open() }
    function toggleSidebar() {
        if (canDock) {
            if (unified) sidebarRequested = !sidebarRequested
        } else if (drawer.visible) drawer.close()
        else openDrawer()
    }
    function openSearch() { drawer.close(); if (connected) live.search(); else if (inAgenda) workspace.search(); else find.begin() }
    function shortcuts() { help.open() }
    function followUpPreferences() { if (reminder) pluginAccount = reminder.account; prefs.open(); prefs.page = prefs.panes.indexOf("clock") }
    function readingPrivacy() {
        preferences()
        prefs.page = prefs.panes.indexOf("shield")
    }
    function preferences() { drawer.close(); prefs.open() }
    function compose(fromSelection) {
        if (editor.minimized) {
            drawer.close()
            editor.resume()
            return
        }
        if (connected) {
            drawer.close()
            if (fromSelection) live.respond("reply")
            else live.newDraft()
            return
        }
        if (fromSelection && !current) return
        if (fromSelection && current.folder === "drafts" && !loaded) {
            pendingEdit = selectedContent
            if (detailFailed) fetchDetail()
            return
        }
        pendingEdit = ""
        drawer.close()
        editor.edit(fromSelection ? current : null, accounts.find(item => "account:" + item.accountId === view)?.accountId ?? state.defaultSender)
    }
    function sendCommand(args) {
        if (backend.dispatch(JSON.stringify(args))) return true
        toast.show(qsTr("Mailbox busy. Try again."), false)
        return false
    }
    function perform(action, args = {}) {
        if (connected) {
            if (action === "label") live.label(args.label)
            else live.perform(action)
            return
        }
        if (!current && action !== "undo") return
        if (action !== "undo" && state.supportsEdits) return edits.enqueue(action, args)
        if (action === "undo" && edits.move) {
            edits.move.undo = true
            return
        }
        if (action === "undo" && args.revision === undefined) args.revision = state.moveRevision
        args.action = action
        if (action !== "undo") args.target = target(current)
        sendCommand(args)
    }
    function askToQuit() {
        if (!quitPrompt.visible) quitPrompt.open()
    }
    Sheet {
        id: quitPrompt
        onOpened: keepRunning.forceActiveFocus(Qt.TabFocusReason)
        contentItem: ColumnLayout {
            spacing: 16
            Ink { Layout.fillWidth: true; styleName: "heading"; text: qsTr("Quit Plunder?") }
            Ink {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("Quitting stops mail sync and notifications until you reopen Plunder. If you quit now, Ctrl+Q will quit without asking next time.")
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 8
                Tool {
                    objectName: "confirmQuit"
                    framed: true
                    text: qsTr("Quit Plunder")
                    enabled: registry.quit.available
                    onClicked: { quitPrompt.close(); registry.confirmKeyboardQuit() }
                }
                Tool {
                    id: keepRunning
                    objectName: "keepRunning"
                    primary: true
                    text: qsTr("Keep running")
                    onClicked: quitPrompt.close()
                }
            }
        }
    }
    function quitService() {
        if (disconnected) Qt.quit()
        else if (!backend.shutdown()) toast.show(qsTr("Mailbox busy. Try again."), false)
    }

    // One live subscription feeds both the window and the native status item.
    // Older v5 services omit the aggregate. Use the existing sidebar count then.
    readonly property var trayState: locked || masked ? ({
        locked: true, unread: -2, details: "", status: locked ? qsTr("Locked") : qsTr("Privacy screen"),
        quit: !editor.active
    }) : ({
        canLock: !!appLock,
        unread: connected ? providerUnread : ready ? state.unread ?? Number(countFor("inbox")) : -1,
        details: connected ? "" : ready ? accounts.filter(a => a.unified)
            .map(a => a.name + " " + (countFor("account:" + a.accountId) || "0")).join(" · ") : "",
        status: awaitingAccounts ? qsTr("Checking accounts") : connected ? qsTr("Connected accounts") : disconnected ? qsTr("Service disconnected")
            : ready ? qsTr("Sample mailbox connected") : qsTr("Connecting…"),
        compose: registry.compose.available,
        search: registry.search.available,
        preferences: registry.preferences.available,
        quit: registry.quit.available
    })
    // Restore the window first. Keep a click pending across unlock, initial
    // account discovery and edits which must finish in their original view.
    property var pendingActivation: null
    readonly property bool activationReady: pendingActivation !== null && initialized && visible &&
        ready && !awaitingAccounts && navigating && !live.localEditor && !live.activeWriter &&
        !live.pendingMove && (!live.operation || ["headers", "read"].includes(live.operation))
    onActivationReadyChanged: if (activationReady) Qt.callLater(routeActivation)
    function activateMail(target) {
        pendingActivation = target
        trayAction("open")
        if (!locked) drawer.close()
        Qt.callLater(routeActivation)
    }
    function routeActivation() {
        if (!activationReady) return
        const target = pendingActivation
        pendingActivation = null
        if (target.sample) {
            demoMode = hasConnections
            tabs.restore()
            const message = state.messages.find(row => messageKey(row) === messageKey(target.sample))
            openSampleMail(message ?? Object.assign({folder: "inbox"}, target.sample))
            // Save the new account after the tab's route binding has updated.
            tabs.remember()
        } else if (hasConnections && (target.followUps || target.messages?.length)) {
            demoMode = false
            if (target.followUps) live.begin("*", "follow-ups")
            else live.begin("*", "notification", target.messages, target.batch === true)
        } else {
            toast.show(qsTr("This notification is no longer available."), false)
        }
    }
    function notificationResponse(token, dismissed) {
        if (!dismissed) trayAction("open")
        if (disconnected) reconnect()
        if (!backend.notification_response(token, dismissed) && !dismissed && !locked)
            toast.show(qsTr("Mailbox busy. Try again."), false)
    }

    function trayAction(key) {
        if (locked) {
            if (key === "quit" && !editor.active) quitService()
            else shield.present()
            return
        }
        if (key === "lock") {
            lockMail()
            if (locked && !shield.visible) shield.present()
            return
        }
        if (key !== "quit") {
            if (visibility === Window.Minimized) showNormal()
            else if (!visible) show()
            requestActivate()
        }
        if (key === "open" || key === "unread") {
            if (disconnected) reconnect()
            else if (navigating && key === "unread") navigate("inbox")
            else if (navigating) restoreMailFocus()
            return
        }
        const command = registry[key]
        if (command?.available) command.trigger()
    }

    property var login: null
    property var nativeUpdater: null
    property bool packagedUpdates: false
    readonly property alias updates: releases
    readonly property bool serverWorkPending: editor.active || editor.hasRecovery || live.editingNote ||
        edits.pending.length > 0 || selection.busy || outbox.visible || !!providers?.writerBusy || live.activeWriter
    readonly property bool canRestartForUpdate: !serverWorkPending && !backend.restarting &&
        !providers?.busy && !live.busy && !mailJob?.running
    UpdateCheck { id: releases; app: win; backend: backend; installer: win.nativeUpdater }
    function announceUpdate(message) { toast.show(message, false) }
    function checkUpdates() {
        if (!nativeUpdater) {
            preferences()
            prefs.showUpdates()
        }
        releases.check(true)
    }
    property bool exitAfterConnect: false
    readonly property bool startupFinished: exitAfterConnect && (ready || disconnected)
    onStartupFinishedChanged: if (startupFinished) Qt.callLater(() => Qt.exit(disconnected ? 1 : 0))
    property bool cocoa: false
    readonly property bool nativeMenus: nativeBar.status === Loader.Ready
    // Load the platform plugin only when a native macOS menu bar is available.
    Loader {
        id: nativeBar
        Component.onCompleted: {
            if (win.cocoa) setSource("MacMenuBar.qml", {window: win, commands: registry})
        }
    }
    ApplicationMenu {
        id: applicationMenu
        commands: registry
        parent: win.contentItem
    }
    function showApplicationMenu() { applicationMenu.open() }
    readonly property bool navigating: !applicationMenu.visible && mailActive
    property bool manualPrivacy: false
    // A platform adapter may supply a reliable share signal. Until then
    // the privacy screen explicitly reports manual operation.
    property bool screenSharing: false
    readonly property bool masked: manualPrivacy || screenSharing
    Shortcut {
        sequence: "Ctrl+Shift+P"
        context: Qt.ApplicationShortcut
        autoRepeat: false
        enabled: win.active && !win.locked && !win.screenSharing && !registry.recording
        onActivated: win.manualPrivacy = !win.manualPrivacy
    }
    Popup {
        id: privacy
        objectName: "privacyMask"
        parent: Overlay.overlay
        width: parent.width
        height: parent.height
        z: 10000
        padding: 0
        modal: true
        focus: true
        visible: win.masked
        closePolicy: Popup.NoAutoClose
        background: Rectangle { color: theme.colors["surface-window"] }
        onOpened: privacyScreen.item?.reveal()
        contentItem: Loader {
            id: privacyScreen
            active: win.masked
            sourceComponent: PrivacyScreen { app: win }
        }
    }
    readonly property var mailTabStrip: connected ? mailTabs : tabs
    readonly property alias rowView: list.rowView
    // An alias can be an address or a person's name, so masked views number
    // connected accounts instead.
    function accountLabel(name) {
        const index = (providers?.accounts ?? []).findIndex(a => a.account === name)
        return index < 0 ? "" : qsTr("Account %1").arg(index + 1)
    }
    function maskedName(key) {
        if (key.startsWith("smart:")) return qsTr("Smart folder")
        if (key.startsWith("provider:") && key !== "provider:*") return accountLabel(key.slice(9))
        return views.find(v => v.key === key)?.name ?? ""
    }
    readonly property bool mailActive: !quitPrompt.visible && !draftReview.visible && !outbox.visible && !masked && !locked && !help.visible && !find.visible && !editor.visible && !prefs.visible && !drawer.visible && !live.popupOpen && !reader.popupOpen && !list.popupOpen && !workspace.popupOpen
    readonly property alias commands: registry
    CommandRegistry { id: registry; app: win; editor: editor }

    function restoreConnectedTabs() { return mailTabs.restore() }
    function rememberConnectedTab() {
        // Adding the first account can navigate directly from Preferences.
        if (mailTabs.restoring && !mailTabs.pages.length) {
            mailTabs.pages = [{view: live.route, pane: readerPosition}]
            mailTabs.restoring = false
        }
        mailTabs.remember()
    }
    TitleDrag { app: win }
    SidebarToggle {
        app: win
        visible: win.unified && win.awaitingAccounts && !win.wide
        anchors.left: parent.left
        anchors.leftMargin: 16 + win.leadingInset
        y: (56 - win.headerShift - height) / 2
    }
    WindowTabs {
        id: mailTabs
        objectName: "connectedTabs"
        connectedTabs: true
        app: win
        y: win.unified ? 56 : 0
        z: 1
        width: parent.width
    }
    WindowTabs {
        id: tabs
        app: win
        y: win.unified ? 56 : 0
        z: 1
        width: parent.width
    }

    RowLayout {
        visible: !win.locked
        anchors.fill: parent
        anchors.topMargin: !win.unified && win.mailTabStrip.visible ? win.mailTabStrip.height : 0
        anchors.bottomMargin: draftBar.visible ? draftBar.height : 0
        spacing: 0
        FocusScope {
            id: dock
            objectName: "dockedSidebar"
            Sidebar { anchors.fill: parent; app: win }
            visible: win.wide
            Layout.preferredWidth: win.sidebarWidth - 1
            Layout.fillHeight: true
        }
        Rectangle {
            visible: win.wide
            color: win.sidebarDivider
            Layout.fillHeight: true
            implicitWidth: 1
        }
        EmptyState {
            objectName: "accountCheck"
            visible: win.awaitingAccounts
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignVCenter
            glyph: "mail"
            title: win.providers?.busy ? qsTr("Opening accounts…") : qsTr("Couldn’t open your accounts.")
            actionText: win.providers?.busy ? "" : qsTr("Retry")
            onAction: win.providers.refresh()
        }
        LiveMailbox {
            id: live
            app: win
            composer: editor
            visible: win.connected && !win.awaitingAccounts && win.visible
            Layout.fillWidth: true
            Layout.fillHeight: true
        }
        FollowUpAgenda {
            id: workspace
            app: win
            visible: !win.connected && win.inAgenda
            Layout.fillWidth: true
            Layout.fillHeight: true
        }
        GridLayout {
            visible: !win.connected && !win.inAgenda
            Layout.fillWidth: true
            Layout.fillHeight: true
            columns: win.bottom ? 1 : 3
            columnSpacing: 0
            rowSpacing: 0
            Conversations {
                id: list
                app: win
                visible: !win.narrow || !win.reading
                Layout.preferredWidth: win.bottom ? -1 : win.listWidth
                Layout.preferredHeight: win.bottom ? Math.round(win.height * 0.4) : -1
                Layout.fillWidth: win.narrow || win.bottom
                Layout.fillHeight: !win.bottom
                focus: true
            }
            Rectangle {
                visible: !win.narrow
                color: theme.colors.divider
                Layout.fillHeight: !win.bottom
                Layout.fillWidth: win.bottom
                implicitHeight: 1
                implicitWidth: 1
            }
            Reader {
                id: reader
                app: win
                visible: !win.narrow || win.reading
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
        }
    }
    Drawer {
        id: drawer
        width: 232
        height: win.height
        edge: Qt.locale().textDirection === Qt.RightToLeft ? Qt.RightEdge : Qt.LeftEdge
        interactive: !win.canDock
        focus: true
        padding: 0
        background: null
        Overlay.modal: Rectangle { color: theme.colors.scrim }
        contentItem: Sidebar {
            id: drawerSidebar
            floating: true
            app: win
            Rectangle {
                anchors.right: parent.right
                width: 1
                height: parent.height
                color: win.sidebarDivider
            }
        }
        onOpened: drawerSidebar.reveal()
    }
    SearchSheet { id: find; objectName: "searchSheet"; app: win }
    PreferencesSheet { id: prefs; app: win; service: backend; objectName: "preferencesSheet" }
    DraftReview { id: draftReview; app: win }
    ShortcutsSheet { id: help; objectName: "shortcutsSheet"; commands: registry.shortcuts }
    DraftEditor { id: editor; app: win }
    Rectangle {
        id: draftBar
        visible: editor.minimized && !win.locked && !win.masked
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 48
        color: theme.colors["surface-raised"]
        Divider { width: parent.width }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 16
            anchors.rightMargin: 12
            spacing: 12
            Ink {
                Layout.fillWidth: true
                text: qsTr("Draft · %1").arg(editor.draftTitle)
            }
            Ink {
                visible: editor.saveFailed || editor.conflict || editor.writing
                color: theme.colors[editor.writing ? "text-muted" : "status-danger"]
                text: editor.writing ? qsTr("Saving…") : qsTr("Couldn’t save")
            }
            Tool {
                objectName: "resumeDraft"
                action: win.commands.compose
                glyph: "square-pen"
                framed: true
            }
        }
    }
    Toast {
        id: settingsError
        objectName: "settingsError"
        undoName: "settingsErrorDismiss"
        parent: prefs.visible ? prefs.contentItem.parent : win.contentItem
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 16
        width: Math.min(implicitWidth, parent.width - 32)
        z: 1
        multiline: true
        warning: true
    }
    Toast {
        id: toast
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.rightMargin: 24
        anchors.bottomMargin: 88
        objectName: "moveToast"
        property double revision: 0
        readonly property double latest: win.state.moveRevision ?? 0
        onLatestChanged: if (undoable && latest > revision) hide()
        onUndo: registry.undo.trigger(toast)
    }
}
