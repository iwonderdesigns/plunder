import QtQuick
import QtQuick.Controls

TextField {
    id: field
    property string glyph: ""
    // No frame, for the header lines of a composer.
    property bool bare: false
    implicitHeight: 36
    topPadding: 0
    bottomPadding: 0
    readonly property int glyphPadding: bare ? 0 : glyph ? 40 : 12
    leftPadding: LayoutMirroring.enabled && !bare ? 12 : glyphPadding
    rightPadding: LayoutMirroring.enabled ? glyphPadding : bare ? 0 : 12
    font.pixelSize: theme.assets.type.ui.size
    verticalAlignment: TextInput.AlignVCenter
    color: theme.colors["text-primary"]
    placeholderTextColor: theme.colors["text-muted"]
    selectionColor: theme.colors["accent-fill"]
    selectedTextColor: theme.colors["accent-on-fill"]
    background: Rectangle {
        radius: theme.assets.sizes["radius-md"]
        color: "transparent"
        border.width: field.bare ? 0 : field.activeFocus ? 2 : 1
        border.color: theme.colors[field.activeFocus ? "focus" : "control-border"]
        Glyph {
            anchors.left: parent.left
            anchors.leftMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            name: field.glyph
            size: 18
            ink: theme.colors["text-muted"]
        }
    }
}
