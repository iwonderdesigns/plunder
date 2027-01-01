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
    readonly property var choices: ["studio","travel","receipts","clearLabel","snoozeDay","snoozeWeek"]
    readonly property var titles: [qsTr("Label · Studio"),qsTr("Label · Travel"),qsTr("Label · Receipts"),
        qsTr("Remove local label"),qsTr("Snooze for 24 hours"),qsTr("Snooze for a week")]
    readonly property var shown: recording ? steps : selected?.steps ?? []
    readonly property bool ready: !!target && !pending && mailbox.canLabel && !mailbox.service.busy &&
        mailbox.matches(mailbox.current, target) && !mailbox.app.locked
    function begin() {
        if (!mailbox.canLabel || mailbox.service.busy) return
        target = mailbox.current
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
        if (steps.some(s => s.startsWith("snooze") === step.startsWith("snooze"))) {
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
        if (!ready || !selected) return
        const requestData = {action:"macro", macro:selected, approved:true, id:target.id, generation:target.generation,
            previousLabel:target.label ?? "", previousWake:target.wake ?? 0}
        if (mailbox.service.edit(target.account, requestData)) {
            mailbox.operation = "edit"
            close()
        }
    }
    onClosed: { target = null; pending = ""; items = []; steps = []; original = null; titleField.clear() }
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
        Ink { Layout.fillWidth: true; text: (sheet.target?.account ?? "") + " · " + (sheet.target?.subject || qsTr("(No subject)")) }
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
                : sheet.selected ? qsTr("Review changes on this computer before running.") : sheet.pending ? qsTr("Loading…") : qsTr("Record a sequence of actions for this account.")
        }
        Repeater {
            model: sheet.shown
            RowLayout {
                required property string modelData
                required property int index
                Ink { Layout.fillWidth: true; text: (parent.index + 1) + ". " + sheet.titles[sheet.choices.indexOf(parent.modelData)] }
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
                enabled: sheet.ready && (!sheet.shown.some(s => s.startsWith("snooze")) || (!!sheet.target?.inbox && !sheet.target?.trash))
                primary: true
                text: qsTr("Run macro")
                onClicked: sheet.run()
            }
        }
    }
}
