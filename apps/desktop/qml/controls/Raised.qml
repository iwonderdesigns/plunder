import QtQuick

// The surface behind popovers, dialogs, menus and toasts.
Item {
    Shadow {}
    Rectangle {
        anchors.fill: parent
        color: theme.colors["surface-raised"]
        radius: theme.assets.sizes["radius-lg"]
        border.color: theme.colors["control-border"]
    }
}
