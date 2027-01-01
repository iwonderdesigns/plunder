import QtQuick
import QtQuick.Controls

Select {
    readonly property var actions: ["", "day", "week", "Studio", "Travel", "Receipts"]
    readonly property string choice: actions[currentIndex] ?? ""
    function load(value) { currentIndex = Math.max(0, actions.indexOf(value)) }
    model: [qsTr("No action"), qsTr("Remind in 1 day"), qsTr("Remind in 1 week"),
            qsTr("Label · Studio"), qsTr("Label · Travel"), qsTr("Label · Receipts")]
    Accessible.name: qsTr("After sending")
}
