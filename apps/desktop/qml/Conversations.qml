import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

FocusScope {
    id: pane
    required property var app
    function reveal() {
        rows.forceActiveFocus()
        rows.showCurrent()
    }
    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 55
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            spacing: 4
            Tool {
                visible: !pane.app.wide
                iconOnly: true
                text: qsTr("Open sidebar")
                glyph: "menu"
                onClicked: pane.app.openDrawer()
            }
            Ink {
                Layout.fillWidth: true
                styleName: "heading"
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
            Tool {
                visible: pane.app.narrow
                Layout.preferredWidth: 240
                framed: true
                muted: true
                text: qsTr("Search")
                glyph: "search"
                glyphSize: 18
                hint: "Ctrl K"
                onClicked: pane.app.openSearch()
            }
            Tool {
                visible: pane.app.narrow
                iconOnly: true
                text: qsTr("Compose")
                glyph: "square-pen"
                hint: "Ctrl N"
                onClicked: pane.app.compose(false)
            }
        }
        Divider {}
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
        ListView {
            id: rows
            objectName: "conversations"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 4
            focus: true
            clip: true
            model: pane.app.rows.length
            currentIndex: pane.app.position
            keyNavigationEnabled: false
            Accessible.role: Accessible.List
            Accessible.name: pane.app.viewTitle
            function showCurrent() {
                if (pane.app.position < count) positionViewAtIndex(pane.app.position, ListView.Contain)
            }
            // A new row count resets the view, so keep the selection on screen.
            onCountChanged: Qt.callLater(showCurrent)
            Keys.onDownPressed: pane.app.step(1)
            Keys.onUpPressed: pane.app.step(-1)
            Keys.onReturnPressed: pane.app.openRow(pane.app.position)
            Keys.onEnterPressed: pane.app.openRow(pane.app.position)
            Keys.onSpacePressed: pane.app.openRow(pane.app.position)
            ScrollBar.vertical: ScrollBar {}
            EmptyState {
                anchors.centerIn: parent
                width: parent.width - 32
                visible: !rows.count
                readonly property bool searching: !!pane.app.query
                glyph: pane.app.disconnected ? "cloud-off" : !pane.app.ready ? "" : searching ? "search" : pane.app.onlyUnread ? "mail-open" : "check"
                title: pane.app.disconnected ? qsTr("Mail service disconnected.") : !pane.app.ready ? qsTr("Loading sample mail…")
                     : searching && !pane.app.results[pane.app.query] ? qsTr("Searching…")
                     : searching ? qsTr("No conversations match this search.")
                     : pane.app.onlyUnread ? qsTr("No unread conversations here.")
                     : pane.app.view === "inbox" ? qsTr("Nothing in your inbox") : qsTr("No conversations here.")
                actionText: pane.app.disconnected ? qsTr("Reconnect") : !pane.app.ready ? "" : searching ? qsTr("Clear search")
                          : pane.app.onlyUnread ? qsTr("Show all") : ""
                onAction: pane.app.disconnected ? pane.app.reconnect() : searching ? pane.app.setQuery("") : pane.app.filterUnread()
            }
            delegate: ConversationRow {
                required property int index
                width: rows.width
                message: pane.app.rows[index] ?? ({})
                selected: index === pane.app.position
                listFocused: rows.activeFocus
                accountHue: pane.app.hueOf(message.account)
                onActivated: pane.app.openRow(index)
            }
        }
    }
}
