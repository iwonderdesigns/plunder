import QtQuick
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    required property var app
    property int mode: 0
    property string mailTerm: ""
    readonly property string text: mode ? mailTerm : input.text
    readonly property var modes: [qsTr("Mail"), qsTr("Commands"), qsTr("Go to")]
    readonly property var entries: {
        if (!mode) return []
        const c = app.commands
        const term = input.text.trim().toLowerCase()
        const icons = {
            "message.archive": c.restorable ? "inbox" : "archive",
            "message.star": "star", "message.read": c.mail?.unread ? "mail-open" : "mail",
            "message.reply": "reply", "draft.new": "square-pen", "mailbox.undo": "undo-2",
            "message.trash": "trash-2", "window.preferences": "settings", "window.shortcuts": "keyboard"
        }
        const choices = mode === 2 ? app.views :
            [c.archive, c.star, c.read, c.reply, c.compose, c.undo, c.trash, c.preferences, c.help]
                .filter(item => item.enabled)
                .map(item => ({name: item.text, icon: icons[item.commandId], command: item, keys: item.keys}))
        return choices.filter(item => item.name.toLowerCase().includes(term))
    }
    function switchMode(next) {
        if (!mode) mailTerm = input.text
        mode = next
        input.text = mode ? "" : mailTerm
        input.forceActiveFocus(Qt.TabFocusReason)
        input.selectAll()
        choices.currentIndex = 0
    }
    function activate(index) {
        if (!mode) {
            const value = input.text
            close()
            app.setQuery(value)
            return
        }
        const item = entries[index]
        if (!item || app.locked || app.masked) return
        close()
        if (item.command) item.command.trigger()
        else app.navigate(item.key)
    }
    readonly property int found: visible ? (app.windowed ? app.state.found ?? 0 : app.search(input.text).length) : 0
    onVisibleChanged: if (visible && app.windowed) app.requestWindow()
    function begin() {
        mode = 0
        input.text = app.query
        open()
    }
    y: Math.min(140, Math.round((parent.height - height) / 3))
    width: Math.min(680, parent.width - 64)
    padding: 8
    onOpened: { input.forceActiveFocus(); input.selectAll() }
    contentItem: ColumnLayout {
        spacing: 8
        Field {
            id: input
            objectName: "searchText"
            Layout.fillWidth: true
            glyph: "search"
            Accessible.name: sheet.modes[sheet.mode]
            placeholderText: sheet.mode === 1 ? qsTr("Find a command") : sheet.mode === 2 ? qsTr("Find a mailbox") : qsTr("Sender, subject or message text")
            onTextChanged: choices.currentIndex = 0
            onAccepted: sheet.activate(choices.currentIndex)
            Keys.onTabPressed: sheet.switchMode((sheet.mode + 1) % 3)
            Keys.onBacktabPressed: sheet.switchMode((sheet.mode + 2) % 3)
            Keys.onDownPressed: choices.incrementCurrentIndex()
            Keys.onUpPressed: choices.decrementCurrentIndex()
        }
        SegmentedControl {
            objectName: "paletteModes"
            Layout.leftMargin: 4
            options: sheet.modes
            currentIndex: sheet.mode
            onActivated: index => sheet.switchMode(index)
        }
        ListView {
            id: choices
            objectName: "paletteChoices"
            visible: sheet.mode !== 0
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(216, count * 36)
            clip: true
            model: sheet.entries
            delegate: Tool {
                required property var modelData
                required property int index
                width: choices.width
                current: choices.currentIndex === index
                ringed: current
                Accessible.selected: current
                text: modelData.name
                glyph: modelData.icon ?? ""
                glyphSize: 18
                hint: modelData.keys ?? ""
                onClicked: sheet.activate(index)
            }
        }
        Ink {
            visible: sheet.mode !== 0
            Layout.leftMargin: 12
            styleName: "small"
            muted: true
            text: choices.count ? qsTr("↑ ↓ Move    Enter Run    Tab Change mode    Esc Close") : qsTr("No matches")
        }
        RowLayout {
            visible: !sheet.mode
            Layout.leftMargin: 12
            Ink {
                Layout.fillWidth: true
                styleName: "small"
                muted: true
                text: input.text.trim()
                    ? (sheet.app.windowed ? sheet.app.pendingWindow : !sheet.app.results[input.text.trim()]) ? qsTr("Searching…")
                    : qsTr("%1 in this sample: %2 found").arg(sheet.app.viewTitle).arg(sheet.found)
                    : qsTr("Searches %1 in this sample").arg(sheet.app.viewTitle)
            }
            Tool { plain: true; text: qsTr("Show results"); onClicked: input.accepted() }
        }
    }
}
