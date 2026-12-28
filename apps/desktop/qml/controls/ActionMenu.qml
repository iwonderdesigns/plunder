import QtQuick
import QtQuick.Controls

Menu {
    y: parent ? parent.height + 4 : 0
    width: 240
    padding: 8
    margins: 8
    background: Raised {}
    onOpened: currentIndex = 0
}
