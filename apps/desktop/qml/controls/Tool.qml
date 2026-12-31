import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Every button: icon-only, plain, framed, primary, or shaped like a field.
AbstractButton {
    id: control
    property string glyph: ""
    property int glyphSize: 20
    // Space-separated Linux keys, such as "Ctrl K".
    property string hint: action?.keys ?? ""
    property bool showKeys: true
    property bool framed: false
    property bool primary: false
    property bool plain: false
    property bool muted: false
    property bool centered: false
    property bool iconOnly: false
    property bool opensMenu: false
    property bool current: false
    // For the highlighted choice of a list whose text field keeps the focus.
    property bool ringed: false
    // Part of a picture of the window, so disabled without looking it.
    property bool inert: false
    property bool filled: false
    property string badge: ""
    property color selection: theme.colors["selection-quiet"]
    property color fill: "transparent"
    property color ink: theme.colors[primary ? "accent-on-fill" : plain ? "accent-text"
                                     : muted ? "text-muted" : "text-primary"]
    property color iconInk: current ? theme.colors["accent-text"] : ink
    readonly property bool mac: Qt.platform.os === "osx"
    readonly property string shortcutText: mac ? hint.replace(/Ctrl/g, "Command") : hint
    implicitHeight: 36
    implicitWidth: Math.max(36, implicitContentWidth + leftPadding + rightPadding)
    verticalPadding: 0
    horizontalPadding: iconOnly ? 8 : primary || (framed && !muted) ? 14 : 12
    spacing: 8
    opacity: enabled || inert ? 1 : 0.5
    focusPolicy: Qt.StrongFocus
    Accessible.name: text
    ToolTip.text: text + (hint ? " (" + shortcutText.split(" → ").map(s => s.split(" ").join("+")).join(", ") + ")" : "")
    ToolTip.visible: hovered && (iconOnly || (hint.length > 0 && (mac || !showKeys)))
    ToolTip.delay: 500
    background: Rectangle {
        radius: theme.assets.sizes["radius-md"]
        color: control.primary ? theme.colors["accent-fill"]
             : control.current || control.down || control.hovered ? control.selection : control.fill
        border.width: control.framed ? 1 : 0
        border.color: theme.colors["control-border"]
        Rectangle {
            visible: control.visualFocus || control.ringed
            // The ring sits outside a filled button, where it has contrast.
            anchors.fill: parent
            anchors.margins: control.primary ? -3 : 0
            radius: parent.radius + (control.primary ? 3 : 0)
            color: "transparent"
            border.width: 2
            border.color: theme.colors.focus
        }
    }
    contentItem: RowLayout {
        spacing: control.spacing
        Item { visible: control.centered; Layout.fillWidth: true }
        Glyph {
            visible: name.length > 0
            Layout.alignment: Qt.AlignCenter
            name: control.glyph
            size: control.glyphSize
            ink: control.iconInk
            filled: control.filled
        }
        Ink {
            visible: !control.iconOnly
            Layout.fillWidth: !control.centered
            Layout.minimumWidth: 0
            color: control.ink
            font.weight: control.current ? Font.DemiBold
                       : (control.framed && !control.muted) || control.primary || control.plain ? Font.Medium : Font.Normal
            text: control.text
        }
        Ink {
            visible: text.length > 0
            styleName: "small"
            font.weight: control.current ? Font.DemiBold : Font.Normal
            text: control.badge
        }
        Keycaps {
            visible: !control.iconOnly && control.showKeys && control.hint.length > 0 && !control.mac
            keys: control.hint
        }
        Glyph {
            visible: control.opensMenu
            Layout.leftMargin: -4
            name: "chevron-down"
            size: 14
            ink: control.ink
        }
        Item { visible: control.centered; Layout.fillWidth: true }
    }
}
