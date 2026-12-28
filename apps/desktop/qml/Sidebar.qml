import QtQuick
import QtQuick.Layouts
import "controls"

Rectangle {
    id: side
    required property var app
    color: theme.colors["surface-sidebar"]
    // Put keyboard focus on the current mailbox.
    function reveal() { nav.focusRow(app.views.findIndex(item => item.key === app.view)) }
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
            Glyph { name: "mail" }
            Ink { Layout.fillWidth: true; text: "Plunder"; styleName: "ui-strong" }
            Ink { text: qsTr("Sample"); styleName: "small"; muted: true }
        }
        Tool {
            Layout.fillWidth: true
            Layout.bottomMargin: 8
            objectName: "composeButton"
            text: qsTr("Compose")
            glyph: "square-pen"
            glyphSize: 18
            hint: "Ctrl N"
            framed: true
            centered: true
            fill: theme.colors["surface-window"]
            onClicked: side.app.compose(false)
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
                    height: 40
                    leftPadding: 12
                    topPadding: 16
                    bottomPadding: 6
                    styleName: "small"
                    muted: true
                    text: entry.modelData.section ?? ""
                }
                Tool {
                    id: button
                    width: parent.width
                    objectName: "nav-" + entry.modelData.key
                    spacing: 12
                    text: entry.modelData.name
                    glyph: entry.modelData.icon
                    current: side.app.view === entry.modelData.key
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
        Divider { color: theme.colors["divider-sidebar"]; Layout.bottomMargin: 6 }
        RowLayout {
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
            text: qsTr("Preferences")
            hint: "Ctrl ,"
            showKeys: false
            onClicked: side.app.preferences()
        }
    }
}
