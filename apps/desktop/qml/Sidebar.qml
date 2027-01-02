import QtQuick
import QtQuick.Layouts
import "controls"

Rectangle {
    id: side
    required property var app
    // Shown on the privacy screen, with the names of connected accounts hidden.
    property bool masked: false
    property bool floating: false
    color: app.unified && theme.colors["mail-sidebar"]
        ? theme.colors["mail-sidebar"] : theme.colors["surface-sidebar"]
    // Put keyboard focus on the current mailbox.
    function reveal() { nav.focusRow(app.views.findIndex(item => item.key === app.activeView)) }
    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        anchors.bottomMargin: 12
        spacing: 2
        RowLayout {
            Layout.preferredHeight: 56
            Layout.leftMargin: 4
            Layout.rightMargin: 4
            spacing: 10
            visible: !side.app.unified
            BrandMark {}
            Ink { Layout.fillWidth: true; text: "Plunder"; styleName: "ui-strong" }
            Ink { visible: !side.app.connected; text: qsTr("Sample"); styleName: "small"; muted: true }
        }
        RowLayout {
            visible: side.app.unified
            Layout.fillWidth: true
            Layout.preferredHeight: 56 - side.app.headerShift
            Layout.bottomMargin: side.app.headerShift + (side.floating ? 0 : side.app.tabSpace)
            Layout.leftMargin: side.app.mirroredButtons ? 0 : side.app.buttonClearance
            spacing: 4
            Ink {
                Layout.fillWidth: true
                styleName: "small"
                muted: true
                text: side.app.connected ? "" : qsTr("Sample")
            }
            SidebarToggle {
                objectName: side.floating ? "drawerToggle" : "dockToggle"
                app: side.app
                visible: !side.masked
            }
        }
        Tool {
            visible: !side.app.unified
            Layout.fillWidth: true
            Layout.bottomMargin: 8
            objectName: "composeButton"
            inert: side.masked
            text: !side.masked && side.app.commands.editor.minimized ? action.text : qsTr("Compose")
            glyph: "square-pen"
            glyphSize: 18
            action: side.app.commands.compose
            framed: true
            centered: true
            fill: theme.colors["surface-window"]
        }
        ListView {
            id: nav
            Layout.fillHeight: true
            Layout.fillWidth: true
            clip: true
            spacing: 2
            model: side.app.views
            function focusRow(index) {
                if (index < 0 || index >= count) return
                positionViewAtIndex(index, ListView.Contain)
                itemAtIndex(index)?.button.forceActiveFocus(Qt.TabFocusReason)
            }
            delegate: Column {
                id: entry
                required property var modelData
                required property int index
                readonly property alias button: button
                width: nav.width
                Ink {
                    visible: !!entry.modelData.section
                    height: side.app.unified ? 32 : 40
                    leftPadding: 12
                    topPadding: side.app.unified ? 8 : 16
                    bottomPadding: 6
                    styleName: "small"
                    muted: true
                    text: entry.modelData.section ?? ""
                }
                Tool {
                    id: button
                    implicitHeight: side.app.unified ? Math.max(32, implicitContentHeight + 6) : 36
                    selection: side.app.unified && theme.colors["mail-selection"]
                        ? theme.colors[side.app.active || !current ? "mail-selection" : "mail-inactive"]
                        : theme.colors["selection-quiet"]
                    width: parent.width
                    objectName: "nav-" + entry.modelData.key
                    spacing: 12
                    inert: side.masked
                    text: side.masked ? side.app.maskedName(entry.modelData.key) : entry.modelData.name
                    glyph: entry.modelData.icon
                    current: side.app.activeView === entry.modelData.key
                    iconInk: theme.colors[entry.modelData.hue ? "hue-" + entry.modelData.hue : current ? "accent-text" : "text-muted"]
                    badge: side.app.countFor(entry.modelData.key)
                    Accessible.selected: current
                    Accessible.description: badge
                    Keys.onDownPressed: nav.focusRow(entry.index + 1)
                    Keys.onUpPressed: nav.focusRow(entry.index - 1)
                    onActiveFocusChanged: if (activeFocus) nav.positionViewAtIndex(entry.index, ListView.Contain)
                    onClicked: side.app.navigate(entry.modelData.key)
                }
            }
        }
        Divider { color: side.app.sidebarDivider; Layout.bottomMargin: 6 }
        RowLayout {
            visible: !side.app.connected
            Layout.preferredHeight: 36
            Layout.leftMargin: 12
            spacing: 12
            Glyph { name: "circle-user"; ink: theme.colors["text-muted"] }
            Ink { Layout.fillWidth: true; text: "Alex Morgan" }
        }
        Tool {
            Layout.fillWidth: true
            spacing: 12
            glyph: "settings"
            iconInk: theme.colors["text-muted"]
            action: side.app.commands.preferences
            inert: side.masked
            showKeys: false
        }
    }
}
