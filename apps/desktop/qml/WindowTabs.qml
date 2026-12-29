import QtQuick
import QtCore
import "controls"

// Only built-in routes and pane positions go to disk. Search terms,
// message identifiers and custom display names stay out of layout files.
Item {
    id: tabs
    required property var app
    property var pages: []
    property int active: 0
    property bool restoring: true
    readonly property var routes: ["inbox", "drafts", "stars", "archive", "sent", "trash",
        "account:work", "account:personal", "Studio", "Travel", "Receipts"]
    readonly property bool available: !app.connected && app.ready && app.navigating && !app.inAgenda
    visible: !app.connected && pages.length > 1 && !app.locked
    height: 40
    Loader {
        id: storage
        active: !!tabs.app.layoutFile.toString()
        sourceComponent: Component { Settings { location: tabs.app.layoutFile } }
    }
    function restore() {
        if (!restoring || app.connected) return
        let data = null
        try { data = JSON.parse(storage.item?.value("session", "") ?? "") } catch (error) { data = null }
        if (Array.isArray(data?.pages) && data.pages.length > 0 && data.pages.length <= 8 &&
                data.pages.every(p => routes.includes(p?.view) && ["right", "bottom", "hidden"].includes(p.pane)) &&
                Number.isInteger(data.active) && data.active >= 0 && data.active < data.pages.length) {
            pages = data.pages.map(p => ({view: p.view, pane: p.pane}))
            activate(data.active)
        } else {
            pages = [{view: app.view, pane: app.readerPosition}]
            restoring = false
        }
    }
    function remember() {
        if (restoring || !pages.length || !routes.includes(app.view)) return
        const next = pages.slice()
        next[active] = {view: app.view, pane: app.readerPosition}
        pages = next
        if (!storage.item) return
        storage.item.setValue("session", JSON.stringify({pages: next, active: active}))
        storage.item.sync()
    }
    function activate(index) {
        if (index < 0 || index >= pages.length) return
        restoring = true
        active = index
        app.readerPosition = pages[index].pane
        app.navigate(pages[index].view)
        restoring = false
        remember()
    }
    function add() {
        if (pages.length >= 8) return
        pages = pages.concat([{view: "inbox", pane: app.readerPosition}])
        activate(pages.length - 1)
    }
    function remove() {
        if (pages.length < 2) return
        pages = pages.filter((p,i) => i !== active)
        activate(Math.min(active, pages.length - 1))
    }
    Shortcut { sequence: "Ctrl+T"; enabled: tabs.available; onActivated: tabs.add() }
    Shortcut { sequence: "Ctrl+Tab"; enabled: tabs.available && tabs.visible; onActivated: tabs.activate((tabs.active + 1) % tabs.pages.length) }
    Shortcut { sequence: "Ctrl+Shift+W"; enabled: tabs.available && tabs.visible; onActivated: tabs.remove() }
    Row {
        anchors.fill: parent
        spacing: 2
        Repeater {
            model: tabs.pages
            Tool {
                required property var modelData
                required property int index
                width: Math.min(200, (tabs.width - 100) / tabs.pages.length)
                current: index === tabs.active
                Accessible.selected: current
                text: tabs.app.views.find(v => v.key === modelData.view)?.name ?? ""
                onClicked: tabs.activate(index)
            }
        }
        Tool { glyph: "plus"; text: qsTr("New tab"); iconOnly: true; enabled: tabs.pages.length < 8; onClicked: tabs.add() }
        Tool { glyph: "x"; text: qsTr("Close tab"); iconOnly: true; onClicked: tabs.remove() }
    }
    TapHandler {
        enabled: tabs.available
        acceptedButtons: Qt.BackButton | Qt.ForwardButton
        onTapped: (event, button) => tabs.activate((tabs.active + (button === Qt.BackButton ? -1 : 1) + tabs.pages.length) % tabs.pages.length)
    }
    Divider { width: parent.width; anchors.bottom: parent.bottom }
}
