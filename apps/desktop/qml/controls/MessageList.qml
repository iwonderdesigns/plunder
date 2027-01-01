import QtQuick
import QtQuick.Controls

ListView {
    id: view
    clip: true
    activeFocusOnTab: true
    keyNavigationEnabled: false
    ScrollBar.vertical: ScrollBar {}

    function scrollBy(pixels) {
        const end = originY + Math.max(0, contentHeight - height)
        contentY = Math.max(originY, Math.min(end, contentY + pixels))
    }

    // Flickable can fall back to the wheel angle even when the device
    // supplies precise distances. Apply those pixels once, including the
    // system's momentum. Leave ordinary wheel steps and dragging to Qt.
    MouseArea {
        parent: view
        anchors.fill: parent
        acceptedButtons: Qt.NoButton
        onWheel: wheel => {
            const dy = wheel.pixelDelta.y
            // Cocoa supplies pixel distances even for unphased wheels.
            if (!dy || (wheel.phase === Qt.NoScrollPhase && Qt.platform.os !== "osx")) {
                wheel.accepted = false
                return
            }
            if (view.flicking) view.cancelFlick()
            view.scrollBy(-dy)
            wheel.accepted = true
        }
    }
}
