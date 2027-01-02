import QtQuick
import QtCore
import "controls"

// Only built-in routes and pane positions go to disk. Search terms,
// message identifiers and custom display names stay out of layout files.
Item {
    id: tabs
    required property var app
    property bool connectedTabs: false
    readonly property string sessionKey: connectedTabs ? "connectedSession" : "session"
    readonly property string home: connectedTabs ? "provider:*" : "inbox"
    readonly property string route: connectedTabs ? app.connectedMail.route : app.view
    property var pages: []
    property int active: 0
    property bool restoring: true
    readonly property var routes: connectedTabs ?
        ["provider:*", "live:stars", "live:sent", "live:archive", "live:trash", "live:drafts", "live:snoozed",
         "live:label:Studio", "live:label:Travel", "live:label:Receipts"] : ["inbox", "drafts", "stars", "archive", "sent", "trash",
        "account:work", "account:personal", "Studio", "Travel", "Receipts"]
    readonly property bool available: app.connected === connectedTabs && app.navigating && !restoring &&
        (connectedTabs ? !app.awaitingAccounts && !app.connectedMail.busy && !app.providers.foregroundBusy : app.ready && !app.inAgenda)
    visible: app.connected === connectedTabs && pages.length > 1 && !app.locked
    height: 40
    Loader {
        id: storage
        active: !!tabs.app.layoutFile.toString()
        sourceComponent: Component { Settings { location: tabs.app.layoutFile } }
    }
    function restore() {
        if (!restoring || app.connected !== connectedTabs) return false
        let data = null
        try { data = JSON.parse(storage.item?.value(sessionKey, "") ?? "") } catch (error) { data = null }
        if (Array.isArray(data?.pages) && data.pages.length > 0 && data.pages.length <= 8 &&
                data.pages.every(p => routes.includes(p?.view) && ["right", "bottom", "hidden"].includes(p.pane)) &&
                Number.isInteger(data.active) && data.active >= 0 && data.active < data.pages.length) {
            pages = data.pages.map(p => ({view: p.view, pane: p.pane}))
            activate(data.active)
            return true
        } else {
            pages = [{view: connectedTabs ? home : app.view, pane: app.readerPosition}]
            restoring = false
            return false
        }
    }
    function remember() {
        if (restoring || !pages.length || connectedTabs !== app.connected) return
        if (!routes.includes(route) && !(connectedTabs && app.views.some(v => v.key === route))) return
        const next = pages.slice()
        next[active] = {view: route, pane: app.readerPosition}
        pages = next
        if (!storage.item) return
        // Account aliases can contain private information. Only persist
        // built-in routes and restore account-specific tabs to unified mail.
        const safe = next.map(p => ({view: routes.includes(p.view) ? p.view : home, pane: p.pane}))
        storage.item.setValue(sessionKey, JSON.stringify({pages: safe, active: active}))
        storage.item.sync()
    }
    function activate(index) {
        if (index < 0 || index >= pages.length) return
        restoring = true
        active = index
        app.readerPosition = pages[index].pane
        const view = pages[index].view
        app.navigate(connectedTabs && !app.views.some(v => v.key === view) ? home : view)
        restoring = false
        remember()
    }
    function add() {
        if (pages.length >= 8) return
        pages = pages.concat([{view: home, pane: app.readerPosition}])
        activate(pages.length - 1)
    }
    function remove() {
        if (pages.length < 2) return
        pages = pages.filter((p,i) => i !== active)
        activate(Math.min(active, pages.length - 1))
    }
    // Command+T marks mail read in Outlook for Mac.
    Shortcut {
        sequence: Qt.platform.os === "osx" && tabs.app.commands.presetName === "Outlook" ? "Ctrl+Alt+T" : "Ctrl+T"
        enabled: tabs.available
        onActivated: tabs.add()
    }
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
                enabled: tabs.available
                current: index === tabs.active
                Accessible.selected: current
                text: tabs.app.views.find(v => v.key === modelData.view)?.name ?? ""
                onClicked: tabs.activate(index)
            }
        }
        Tool { glyph: "plus"; text: qsTr("New tab"); iconOnly: true; enabled: tabs.available && tabs.pages.length < 8; onClicked: tabs.add() }
        Tool { glyph: "x"; text: qsTr("Close tab"); enabled: tabs.available; iconOnly: true; onClicked: tabs.remove() }
    }
    TapHandler {
        enabled: tabs.available
        acceptedButtons: Qt.BackButton | Qt.ForwardButton
        onTapped: (event, button) => tabs.activate((tabs.active + (button === Qt.BackButton ? -1 : 1) + tabs.pages.length) % tabs.pages.length)
    }
    Divider { width: parent.width; anchors.bottom: parent.bottom }
}
