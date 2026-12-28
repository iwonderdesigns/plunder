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
    readonly property bool passwordMode: guard?.needsPassword ?? false
    onVisibleChanged: if (!visible) password.clear()
    function submit() {
        if (!guard || guard.busy) return
        if (passwordMode) {
            if (!password.length) {
                password.forceActiveFocus()
                return
            }
            guard.unlock(password.text)
            password.clear()
        } else guard.unlock()
    }
    function focusControl() {
        const control = passwordMode ? password : unlock
        control.forceActiveFocus(Qt.TabFocusReason)
    }
    function present() {
        if (visibility === Window.Minimized) showNormal()
        else show()
        requestActivate()
        focusControl()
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
        ColumnLayout {
            visible: screenLock.passwordMode
            Layout.alignment: Qt.AlignHCenter
            spacing: 4
            Ink { text: qsTr("Login password"); styleName: "small" }
            Field {
                id: password
                objectName: "loginPassword"
                Layout.preferredWidth: 300
                Accessible.name: qsTr("Login password")
                echoMode: TextInput.Password
                passwordMaskDelay: 0
                inputMethodHints: Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                enabled: visible && !screenLock.guard?.busy
                onAccepted: screenLock.submit()
            }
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
            Layout.topMargin: screenLock.passwordMode ? -4 : 0
            onClicked: screenLock.submit()
            Keys.onReturnPressed: click()
            Keys.onEnterPressed: click()
            onEnabledChanged: if (enabled && screenLock.visible) Qt.callLater(screenLock.focusControl)
        }
        Ink {
            Layout.alignment: Qt.AlignHCenter
            visible: screenLock.guard?.failed ?? false
            muted: true
            text: qsTr("Couldn’t unlock Plunder. Try again.")
        }
    }
}
