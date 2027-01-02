import QtQuick
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    objectName: "macroSheet"
    required property var mailbox
    signal notice(string text, bool error)
    property var target: null
    property var items: []
    property var original: null
    property var steps: []
    property bool recording: false
    property string pending: ""
    readonly property var selected: items[picker.currentIndex] ?? null
    readonly property var choices: ["studio","travel","receipts","clearLabel","snoozeDay","snoozeWeek",
        "read","unread","star","unstar","archive"]
    readonly property var titles: [qsTr("Label · Studio"),qsTr("Label · Travel"),qsTr("Label · Receipts"),
        qsTr("Remove local label"),qsTr("Snooze for 24 hours"),qsTr("Snooze for a week"),
        qsTr("Mark read"),qsTr("Mark unread"),qsTr("Star"),qsTr("Unstar"),qsTr("Archive")]
    readonly property var shown: recording ? steps : selected?.steps ?? []
    readonly property var groups: ["label","label","label","label","snooze","snooze","read","read","star","star","archive"]
    function group(step) { return groups[choices.indexOf(step)] }
    function remote(step) { return choices.indexOf(step) >= 6 }
    readonly property bool server: shown.some(s => remote(s))
    property var selection: []
    readonly property bool bulk: selection.length > 0
    readonly property var previewRows: {
        if (!bulk) return []
        const page = new Map(mailbox.headers.map(m => [mailbox.targetKey(m), m]))
        return selection.map(m => m.subject !== undefined ? m : page.get(mailbox.targetKey(m))).filter(Boolean)
    }
    readonly property bool allowed: (!server || (bulk ? mailbox.batchWritable : mailbox.canEdit)) &&
        (!shown.includes("archive") || (bulk ? mailbox.batchArchive : mailbox.canArchive && !!target?.inbox)) &&
        (!shown.some(s => group(s) === "snooze") ||
            (bulk ? selection : [target]).every(m => m?.inbox && !m.trash))
    readonly property bool ready: !!target && !pending && !mailbox.service.busy && !mailbox.app.locked &&
        (bulk ? mailbox.canSelect && !mailbox.service.editBusy && selection.length === mailbox.picked.length &&
            selection.every((m,i) => mailbox.matches(m, mailbox.picked[i])) :
            mailbox.canLabel && mailbox.matches(mailbox.current, target))
    function begin() {
        if (mailbox.service.busy || (mailbox.selecting ? !mailbox.canSelect : !mailbox.canLabel)) return
        const rows = mailbox.picked
        if (rows.some(m => m.account !== rows[0].account || m.generation !== rows[0].generation)) {
            notice(qsTr("Select messages from one account to run a macro."), true)
            return
        }
        selection = rows.slice()
        target = rows[0] ?? mailbox.current
        items = []
        recording = false
        open()
        request("macro-list", {})
    }
    function request(action, data) {
        pending = action
        mailbox.service.manage(target.account, Object.assign({action, generation:target.generation}, data))
    }
    function record(item) {
        original = item
        titleField.text = item?.name ?? ""
        steps = item?.steps.slice() ?? []
        recording = true
        titleField.forceActiveFocus(Qt.TabFocusReason)
    }
    function add() {
        const step = choices[actionPicker.currentIndex]
        if (steps.includes("archive") || (step === "archive" && steps.some(s => group(s) === "snooze"))) {
            notice(qsTr("Archive must be last and can’t be combined with snooze."), true)
            return
        }
        if (steps.some(s => group(s) === group(step))) {
            notice(qsTr("Remove the existing action of this kind first."), true)
            return
        }
        steps = steps.concat([step])
    }
    function save() {
        const data = {macro:{source:"user", name:titleField.text.trim(), steps}}
        if (original) data.previous = original
        request("macro-save", data)
    }
    function run() {
        if (!ready || !selected || !allowed) return
        if (bulk) {
            const groups = []
            const token = server && shown.length === 1 ? mailbox.service.draftId() : ""
            for (let i = 0; i < selection.length; i += 16) {
                const targets = selection.slice(i, i + 16).map(m => ({
                    id:m.id, previousLabel:m.label ?? "", previousWake:m.wake ?? 0
                }))
                const change = {action:"macro", macro:selected, approved:true, approvedProvider:server,
                    generation:target.generation, ids:targets.map(m => m.id), targets}
                if (token) change.batch = token
                groups.push({account:target.account, change})
            }
            mailbox.startBatch(groups, selection.length)
            close()
            return
        }
        const requestData = {action:"macro", macro:selected, approved:true, approvedProvider:server, id:target.id, generation:target.generation,
            previousLabel:target.label ?? "", previousWake:target.wake ?? 0}
        if (mailbox.service.edit(target.account, requestData)) {
            mailbox.runningMacro = true
            if (shown.some(s => ["read", "unread", "archive"].includes(s)))
                mailbox.pendingReadOverride = {owner: target.account, generation:target.generation, ids:[target.id]}
            close()
        } else notice(qsTr("Account busy. Try again."), true)
    }
    onClosed: { target = null; selection = []; pending = ""; items = []; steps = []; original = null; titleField.clear() }
    Connections {
        target: sheet.mailbox.app
        function onLockedChanged() { if (sheet.mailbox.app.locked) sheet.close() }
    }
    Connections {
        target: sheet.mailbox.service
        function onMailReady(action, account, arg, result, error) {
            if (!sheet.visible || action !== "manage" || !sheet.pending || sheet.pending !== arg ||
                account !== sheet.target?.account) return
            sheet.pending = ""
            if (error || result.generation !== sheet.target.generation) {
                sheet.notice(qsTr("Couldn’t update macros. Check the name and reopen Macros."), true)
                return
            }
            sheet.items = result.macros
            sheet.recording = false
            picker.currentIndex = Math.max(0, sheet.items.findIndex(m => m.name === titleField.text.trim()))
            if (arg !== "macro-list") sheet.notice(arg === "macro-save" ? qsTr("Macro saved") : qsTr("Macro removed"), false)
        }
    }
    contentItem: ColumnLayout {
        spacing: 10
        Ink { styleName: "heading"; text: sheet.recording ? qsTr("Record macro") : qsTr("Macros") }
        Ink {
            objectName: "macroScope"
            Layout.fillWidth: true
            text: (sheet.target?.account ?? "") + " · " + (sheet.bulk ?
                qsTr("%1 selected").arg(sheet.selection.length) : sheet.target?.subject || qsTr("(No subject)"))
        }
        Select {
            objectName: "macroMessages"
            visible: sheet.bulk && !sheet.recording
            Layout.fillWidth: true
            Accessible.name: qsTr("Review selected messages")
            displayText: qsTr("Preview · %1").arg(currentText)
            popup.height: Math.min(popup.implicitHeight, 196)
            model: sheet.previewRows.map((m,i) => qsTr("%1. %2").arg(i + 1).arg(m.subject || qsTr("(No subject)")))
        }
        Ink {
            Layout.fillWidth: true
            visible: sheet.bulk && !sheet.recording && sheet.selection.length > sheet.previewRows.length
            text: qsTr("Includes %1 more outside this page").arg(sheet.selection.length - sheet.previewRows.length)
        }
        Select {
            id: picker
            objectName: "macroPicker"
            Layout.fillWidth: true
            visible: !sheet.recording && sheet.items.length > 0
            Accessible.name: qsTr("Saved macro")
            model: sheet.items.map(m => m.source === "user" ? m.name : m.name + " · " + m.source.split("@")[0])
        }
        RowLayout {
            visible: !sheet.recording
            Tool { objectName: "macroNew"; enabled: sheet.ready; text: qsTr("Record…"); onClicked: sheet.record(null) }
            Tool { visible: sheet.selected?.source === "user"; enabled: sheet.ready; text: qsTr("Edit"); onClicked: sheet.record(sheet.selected) }
            Tool { visible: sheet.selected?.source === "user"; enabled: sheet.ready; text: qsTr("Remove"); onClicked: sheet.request("macro-remove", {macro:sheet.selected}) }
        }
        Field {
            id: titleField
            objectName: "macroName"
            visible: sheet.recording
            Layout.fillWidth: true
            maximumLength: 60
            placeholderText: qsTr("Macro name")
            Accessible.name: placeholderText
        }
        RowLayout {
            visible: sheet.recording
            Select { id: actionPicker; objectName: "macroAction"; Layout.fillWidth: true; model: sheet.titles; Accessible.name: qsTr("Action") }
            Tool { objectName: "macroAdd"; text: qsTr("Record action"); enabled: sheet.ready; onClicked: sheet.add() }
        }
        Ink {
            muted: true
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: sheet.recording ? qsTr("Actions are saved in order. Recording leaves mail unchanged.")
                : sheet.selected && !sheet.allowed ? qsTr("Check the folder and account edit permissions for the selected mail.")
                : sheet.server ? qsTr("Server changes affect other devices. If a step fails, earlier changes may remain.")
                : sheet.selected ? qsTr("Review changes on this computer before running.") : sheet.pending ? qsTr("Loading…") : qsTr("Record a sequence of actions for this account.")
        }
        Repeater {
            model: sheet.shown
            RowLayout {
                required property string modelData
                required property int index
                Ink { Layout.fillWidth: true; text: (parent.index + 1) + ". " + sheet.titles[sheet.choices.indexOf(parent.modelData)] }
                Ink { muted: true; text: sheet.remote(parent.modelData) ? qsTr("Mail server") : qsTr("Local") }
                Tool { visible: sheet.recording; text: qsTr("Remove"); onClicked: sheet.steps = sheet.steps.filter((_, i) => i !== parent.index) }
            }
        }
        RowLayout {
            Item { Layout.fillWidth: true }
            Tool { text: qsTr("Cancel"); onClicked: sheet.close() }
            Tool {
                objectName: "macroSave"
                visible: sheet.recording
                primary: true
                text: qsTr("Save macro")
                enabled: sheet.ready && titleField.text.trim().length > 0 && sheet.steps.length > 0
                onClicked: sheet.save()
            }
            Tool {
                objectName: "macroRun"
                visible: !sheet.recording && !!sheet.selected
                enabled: sheet.ready && sheet.allowed
                primary: true
                text: sheet.server ? qsTr("Apply server changes") : qsTr("Run macro")
                onClicked: sheet.run()
            }
        }
    }
}
