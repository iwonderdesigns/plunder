import QtQuick

// Bars in place of a text's lines. Give the text scrubbed content and a
// transparent color, so what it hides is never in the scene.
Item {
    id: mask
    required property Text over
    anchors.fill: parent
    Repeater {
        model: mask.over.text ? mask.over.lineCount : 0
        Rectangle {
            required property int index
            readonly property real line: mask.over.lineHeight
            readonly property bool last: index === mask.over.lineCount - 1
            x: 0
            y: (mask.height - line * mask.over.lineCount) / 2 * (mask.over.verticalAlignment === Text.AlignVCenter ? 1 : 0) + index * line + 1
            width: Math.min(mask.width, last && index
                ? Math.max(24, Math.min(mask.over.contentWidth, mask.over.implicitWidth - mask.over.contentWidth * index))
                : mask.over.contentWidth)
            height: line - 2
            radius: theme.assets.sizes["radius-sm"]
            color: theme.colors["selection-quiet"]
        }
    }
}
