import QtQuick
import QtQuick.Layouts

// Reports a finished action without taking focus.
Item {
    id: toast
    property string text: ""
    property bool undoable: false
    property string undoText: qsTr("Undo")
    property string undoName: "toastUndo"
    property bool undoEnabled: true
    property bool multiline: false
    property bool warning: false
    property bool paused: false
    signal expired()
    signal undo()
    function show(message, canUndo) {
        text = message
        undoable = canUndo
        timeout.restart()
        if (!paused) toast.Accessible.announce(message)
    }
    function hide() { timeout.stop() }
    visible: timeout.running && !paused
    implicitWidth: row.implicitWidth + 26
    implicitHeight: multiline ? Math.max(56, label.implicitHeight + 20) : 56
    Accessible.role: Accessible.Notification
    Accessible.name: text
    Raised { anchors.fill: parent }
    MouseArea { anchors.fill: parent; enabled: toast.multiline }
    Timer {
        id: timeout
        interval: toast.warning ? 7000 : 4500
        onTriggered: if (!toast.paused) toast.expired()
    }
    RowLayout {
        id: row
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 10
        spacing: 16
        Ink {
            id: label
            Layout.fillWidth: true
            styleName: "ui-strong"
            text: toast.text
            color: theme.colors[toast.warning ? "status-danger" : "text-primary"]
            wrapMode: toast.multiline ? Text.Wrap : Text.NoWrap
        }
        Tool { objectName: toast.undoName; visible: toast.undoable; enabled: toast.undoEnabled; framed: true; text: toast.undoText; onClicked: toast.undo() }
    }
}
