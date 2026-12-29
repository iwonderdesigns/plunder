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
    signal undo()
    function show(message, canUndo) {
        text = message
        undoable = canUndo
        timeout.restart()
        toast.Accessible.announce(message)
    }
    function hide() { timeout.stop() }
    visible: timeout.running
    implicitWidth: row.implicitWidth + 26
    implicitHeight: 56
    Accessible.role: Accessible.Notification
    Accessible.name: text
    Raised { anchors.fill: parent }
    Timer { id: timeout; interval: 4500 }
    RowLayout {
        id: row
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 10
        spacing: 16
        Ink { Layout.fillWidth: true; styleName: "ui-strong"; text: toast.text }
        Tool { objectName: toast.undoName; visible: toast.undoable; enabled: toast.undoEnabled; framed: true; text: toast.undoText; onClicked: toast.undo() }
    }
}
