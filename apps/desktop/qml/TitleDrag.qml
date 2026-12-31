import QtQuick

// Put this behind the controls so a button or text field wins the press.
MouseArea {
    required property var app
    width: parent.width
    height: 56
    enabled: !!app.mailWindow
    property point origin
    onPressed: mouse => origin = Qt.point(mouse.x, mouse.y)
    onPositionChanged: mouse => {
        if (pressed && Math.hypot(mouse.x - origin.x, mouse.y - origin.y) >= Qt.styleHints.startDragDistance)
            app.startSystemMove()
    }
    onDoubleClicked: app.mailWindow.doubleClick(app)
}
