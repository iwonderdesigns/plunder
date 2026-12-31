import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

FocusScope {
    id: pane
    required property var app
    readonly property alias rowView: rows
    function reveal() {
        rows.forceActiveFocus()
        rows.showCurrent()
    }
    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 55 - pane.app.headerShift
            Layout.bottomMargin: pane.app.headerShift
            Layout.leftMargin: 16 + pane.app.leadingInset
            Layout.rightMargin: 16 + (pane.app.narrow || pane.app.bottom ? pane.app.trailingInset : 0)
            spacing: 4
            SidebarToggle {
                app: pane.app
                objectName: "listToggle"
                visible: !pane.app.wide
            }
            Ink {
                Layout.fillWidth: true
                styleName: "heading"
                objectName: "mailboxTitle"
                text: pane.app.viewTitle
            }
            Tool {
                objectName: "unreadFilter"
                iconOnly: true
                text: qsTr("Unread only")
                glyph: "filter"
                current: pane.app.onlyUnread
                Accessible.checkable: true
                Accessible.checked: current
                onClicked: pane.app.filterUnread()
            }
            Ink {
                visible: pane.app.unified && pane.app.narrow && !pane.app.sidebarShown
                text: qsTr("Sample")
                styleName: "small"
                muted: true
            }
            Tool {
                visible: pane.app.narrow
                Layout.preferredWidth: 240
                framed: true
                muted: true
                action: pane.app.commands.search
                glyph: "search"
                glyphSize: 18
            }
            Tool {
                visible: pane.app.narrow || pane.app.unified
                objectName: "listCompose"
                iconOnly: true
                text: qsTr("Compose")
                glyph: "square-pen"
                action: pane.app.commands.compose
            }
        }
        Divider { Layout.bottomMargin: pane.app.tabSpace }
        RowLayout {
            visible: !!pane.app.query
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            Layout.preferredHeight: 44
            Ink {
                Layout.fillWidth: true
                styleName: "small"
                muted: true
                text: qsTr("Results for “%1”").arg(pane.app.query)
            }
            Tool { visible: rows.count > 0; plain: true; text: qsTr("Clear search"); onClicked: pane.app.setQuery("") }
        }
        RowLayout {
            visible: pane.app.listLayout === "Traditional"
            Layout.fillWidth: true
            Layout.preferredHeight: 34
            Layout.leftMargin: pane.app.senderPhotos ? 68 : 28
            Layout.rightMargin: 16
            spacing: 8
            Ink { styleName: "small"; muted: true; text: qsTr("From"); Layout.preferredWidth: Math.min(104, rows.width * 0.19) }
            Ink { styleName: "small"; muted: true; text: qsTr("Subject"); Layout.fillWidth: true }
            Ink { styleName: "small"; muted: true; text: qsTr("Account"); Layout.preferredWidth: Math.min(120, rows.width * 0.17) }
            Ink { styleName: "small"; muted: true; text: qsTr("Time"); Layout.preferredWidth: 100; horizontalAlignment: Text.AlignRight }
        }
        Divider { visible: pane.app.listLayout === "Traditional" }
        ListView {
            id: rows
            objectName: "conversations"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 4
            focus: true
            activeFocusOnTab: true
            clip: true
            model: pane.app.rowCount
            function trackViewport() {
                if (!pane.app.windowed || !count || !visible) return
                pane.app.scrollWindow(indexAt(width / 2, contentY + height / 2))
            }
            Connections {
                target: pane.app
                function onStateChanged() { if (pane.app.windowed) Qt.callLater(rows.trackViewport) }
            }
            onContentYChanged: Qt.callLater(trackViewport)
            onHeightChanged: Qt.callLater(trackViewport)
            currentIndex: pane.app.position
            keyNavigationEnabled: false
            Accessible.role: Accessible.List
            Accessible.name: pane.app.viewTitle
            function showCurrent() {
                if (pane.app.position < count) positionViewAtIndex(pane.app.position, ListView.Contain)
            }
            // Installing a page sets the selection before resetting the model.
            // Restore it before viewport tracking can fetch the transient first
            // page or a delayed reveal can undo the user's next scroll.
            onCountChanged: {
                if (pane.app.windowed) showCurrent()
                else Qt.callLater(showCurrent)
            }
            Keys.onDownPressed: pane.app.commands.next.trigger()
            Keys.onUpPressed: pane.app.commands.previous.trigger()
            Keys.onReturnPressed: pane.app.commands.open.trigger()
            Keys.onEnterPressed: pane.app.commands.open.trigger()
            Keys.onSpacePressed: pane.app.commands.open.trigger()
            ScrollBar.vertical: ScrollBar {}
            EmptyState {
                anchors.centerIn: parent
                width: parent.width - 32
                visible: !rows.count
                readonly property bool searching: !!pane.app.query
                glyph: pane.app.disconnected ? "cloud-off" : !pane.app.ready ? "" : searching ? "search" : pane.app.onlyUnread ? "mail-open" : "check"
                title: pane.app.disconnected ? qsTr("Mail service disconnected.") : !pane.app.ready ? qsTr("Loading sample mail…")
                     : searching && (pane.app.windowed ? pane.app.changingView : !pane.app.results[pane.app.query]) ? qsTr("Searching…")
                     : searching ? qsTr("No conversations match this search.")
                     : pane.app.onlyUnread ? qsTr("No unread conversations here.")
                     : pane.app.view === "inbox" ? qsTr("Nothing in your inbox") : qsTr("No conversations here.")
                actionText: pane.app.disconnected ? qsTr("Reconnect") : !pane.app.ready ? "" : searching ? qsTr("Clear search")
                          : pane.app.onlyUnread ? qsTr("Show all") : ""
                onAction: pane.app.disconnected ? pane.app.reconnect() : searching ? pane.app.setQuery("") : pane.app.filterUnread()
            }
            delegate: ConversationRow {
                app: pane.app
                objectName: "conversation-" + index
                onHeightChanged: if (selected && !pane.app.installing) Qt.callLater(rows.showCurrent)
                required property int index
                width: rows.width
                message: pane.app.rowAt(index) ?? ({preview: " "})
                opacity: message.id !== undefined && !pane.app.changingView ? 1 : 0
                enabled: opacity > 0
                selected: index === pane.app.position
                listFocused: rows.activeFocus
                accountHue: pane.app.accounts.find(a => a.accountId === message.accountId)?.hue ?? "gray"
                onActivated: pane.app.openRow(index)
            }
        }
    }
}
