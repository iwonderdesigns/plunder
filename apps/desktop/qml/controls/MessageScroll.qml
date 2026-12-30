import QtQuick
import QtQuick.Controls

// The open message. Scrolls from the keyboard while it has focus.
Flickable {
    id: scroll
    property bool quietFocus: false
    // Focus the message itself, without a ring because the user just opened it.
    function read() {
        quietFocus = true
        forceActiveFocus()
    }
    function scrollTo(y) { contentY = Math.max(0, Math.min(y, contentHeight - height)) }
    activeFocusOnTab: true
    onActiveFocusChanged: if (!activeFocus) quietFocus = false
    Accessible.name: qsTr("Message")
    Keys.onPressed: event => {
        const page = Math.max(40, height - 40)
        switch (event.key) {
        case Qt.Key_Up: scrollTo(contentY - 40); break
        case Qt.Key_Down: scrollTo(contentY + 40); break
        case Qt.Key_PageUp: scrollTo(contentY - page); break
        case Qt.Key_PageDown: scrollTo(contentY + page); break
        case Qt.Key_Space: scrollTo(contentY + (event.modifiers & Qt.ShiftModifier ? -page : page)); break
        case Qt.Key_Home: scrollTo(0); break
        case Qt.Key_End: scrollTo(contentHeight); break
        default: return
        }
        event.accepted = true
    }
    clip: true
    contentWidth: width
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar {}
    Rectangle {
        parent: scroll
        anchors.fill: parent
        z: 1
        visible: scroll.activeFocus && !scroll.quietFocus
        color: "transparent"
        border.width: 2
        border.color: theme.colors.focus
    }
}
