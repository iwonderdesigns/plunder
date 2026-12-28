import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    required property var commands
    readonly property bool mac: Qt.platform.os === "osx"
    // Round the viewport down to complete shortcut rows in a tiled window.
    readonly property int rowStep: 24
    readonly property real fixedHeight: 2 * padding + heading.implicitHeight + note.implicitHeight
                                        + done.implicitHeight + 3 * contentItem.spacing
    readonly property int capacity: Math.floor((parent.height - 48 - fixedHeight + 4) / rowStep)
    height: fixedHeight + Math.min(commands.length, capacity) * rowStep - 4
    onOpened: {
        scroll.contentItem.contentY = 0
        if (commands.length > capacity) scroll.forceActiveFocus()
        else done.forceActiveFocus(Qt.TabFocusReason)
    }
    contentItem: ColumnLayout {
        spacing: 12
        Ink { id: heading; text: qsTr("Keyboard shortcuts"); styleName: "heading" }
        ScrollView {
            id: scroll
            objectName: "shortcutScroll"
            ScrollBar.vertical.policy: sheet.commands.length > sheet.capacity ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff
            Keys.onDownPressed: move(1)
            Keys.onUpPressed: move(-1)
            Keys.onPressed: event => {
                if (event.key === Qt.Key_PageDown) move(sheet.capacity)
                else if (event.key === Qt.Key_PageUp) move(-sheet.capacity)
                else return
                event.accepted = true
            }
            function move(steps) {
                contentItem.contentY = Math.max(0, Math.min(contentItem.contentY + steps * sheet.rowStep,
                                                          contentItem.contentHeight - contentItem.height))
            }
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            rightPadding: !mirrored && sheet.commands.length > sheet.capacity ? 16 : 0
            leftPadding: mirrored && sheet.commands.length > sheet.capacity ? 16 : 0
            contentWidth: availableWidth
            ColumnLayout {
                id: rows
                width: scroll.availableWidth
                spacing: 4
                Repeater {
                    model: sheet.commands
                    RowLayout {
                        required property var modelData
                        Layout.fillWidth: true
                        Ink { Layout.fillWidth: true; text: parent.modelData.description }
                        Keycaps { keys: sheet.mac ? parent.modelData.keys.replace(/Ctrl/g, "Command") : parent.modelData.keys }
                    }
                }
            }
        }
        Ink {
            id: note
            Layout.fillWidth: true
            styleName: "small"
            muted: true
            wrapMode: Text.Wrap
            text: qsTr("Closing the window keeps the service running. Quit Plunder stops it. Saved drafts stay on this device.")
        }
        Tool { id: done; Layout.alignment: Qt.AlignRight; framed: true; text: qsTr("Done"); onClicked: sheet.close() }
    }
}
