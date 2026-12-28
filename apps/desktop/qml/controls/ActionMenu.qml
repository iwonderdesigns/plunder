import QtQuick
import QtQuick.Controls

Menu {
    y: parent ? parent.height + 4 : 0
    width: 240
    padding: 8
    margins: 8
    background: Raised {}
    onOpened: {
        for (let i = 0; i < count; ++i) {
            const item = itemAt(i)
            if (item instanceof MenuItem && item.enabled && item.visible) {
                currentIndex = i
                break
            }
        }
    }
}
