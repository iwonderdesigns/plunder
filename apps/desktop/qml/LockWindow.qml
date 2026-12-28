import QtQuick
import QtQuick.Layouts
import "controls"

// Keep sheets, their focus and the draft editor in the hidden mail window.
Window {
    id: screenLock
    required property var guard
    objectName: "lockWindow"
    transientParent: null
    title: qsTr("Plunder")
    color: theme.colors["surface-window"]
    minimumWidth: 640
    minimumHeight: 480
    width: 900
    height: 680
    function present() {
        if (visibility === Window.Minimized) showNormal()
        else show()
        requestActivate()
        unlock.forceActiveFocus(Qt.TabFocusReason)
    }
    ColumnLayout {
        anchors.centerIn: parent
        spacing: 16
        Glyph { Layout.alignment: Qt.AlignHCenter; name: "lock"; size: 32 }
        Ink {
            Layout.alignment: Qt.AlignHCenter
            styleName: "title"
            text: qsTr("Plunder is locked")
        }
        Tool {
            id: unlock
            objectName: "unlockButton"
            Layout.alignment: Qt.AlignHCenter
            Layout.preferredWidth: 300
            text: qsTr("Unlock")
            primary: true
            centered: true
            enabled: !!screenLock.guard && !screenLock.guard.busy
            onClicked: screenLock.guard.unlock()
            Keys.onReturnPressed: click()
            Keys.onEnterPressed: click()
            onEnabledChanged: if (enabled && screenLock.visible) forceActiveFocus(Qt.TabFocusReason)
        }
        Ink {
            Layout.alignment: Qt.AlignHCenter
            visible: screenLock.guard?.failed ?? false
            muted: true
            text: qsTr("Couldn’t unlock Plunder. Try again.")
        }
    }
}
