import QtQuick
import "controls"

Tool {
    required property var app
    iconOnly: true
    action: app.commands.sidebar
    glyph: app.unified ? "sidebar" : "menu"
}
