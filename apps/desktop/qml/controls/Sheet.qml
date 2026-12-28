import QtQuick
import QtQuick.Controls

Popup {
    parent: Overlay.overlay
    x: Math.round((parent.width - width) / 2)
    y: Math.round((parent.height - height) / 2)
    width: Math.min(500, parent.width - 64)
    padding: 24
    modal: true
    focus: true
    background: Raised {}
    Overlay.modal: Rectangle { color: theme.colors.scrim }
}
