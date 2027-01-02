import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import "controls"

// All layouts share the unread gutter, account identity and trailing actions.
Rectangle {
    id: row
    required property var app
    property string layoutName: app.listLayout
    readonly property bool compact: layoutName === "Compact"
    readonly property bool dense: layoutName === "Dense"
    readonly property bool columns: layoutName === "Traditional"
    readonly property bool singleLine: dense || columns
    readonly property bool swap: layoutName === "Custom" && app.subjectFirst
    readonly property int lines: compact || singleLine || !message.preview ? 0 : app.previewLines
    readonly property string sender: message.sender || qsTr("No recipient")
    readonly property string accountName: message.location
        ? qsTr("%1 · %2").arg(message.location).arg(message.account) : message.account ?? ""
    readonly property string subject: message.subject || qsTr("No subject")
    required property var message
    required property bool selected
    required property bool listFocused
    required property string accountHue
    property bool selecting: false
    property int actionIndex: -1
    property bool canStar: false
    property int threadCount: 0
    readonly property bool quick: actionIndex >= 0 && !selecting && (hover.hovered || listFocused)
    signal starRequested()
    signal menuRequested(point pos)
    signal conversationRequested()
    signal checkRequested()
    // Draw bars over the scrubbed sender, subject and preview.
    property bool masked: false
    property string iconSource: ""
    readonly property bool hasAvatar: app.senderPhotos
    readonly property int gutter: selecting && !hasAvatar ? 36 : 24
    readonly property int textInset: gutter + (hasAvatar ? avatar.width + 8 : 0)
    signal activated(bool range, bool toggle)
    // Checkboxes need contrast, so multi-selection keeps the quiet fill and
    // shows the keyboard position as an outline, even on an unchecked row.
    readonly property bool strong: selected && listFocused && !selecting
    readonly property bool outlined: listFocused
    readonly property color normal: theme.colors[strong ? "selection-on-strong" : "text-primary"]
    readonly property color quiet: strong ? normal : theme.colors["text-muted"]
    height: dense ? 32 : columns ? 40 : compact ? 56 : 60 + 18 * lines
    radius: theme.assets.sizes["radius-md"]
    color: strong ? theme.colors["selection-strong"] : selected ? theme.colors["selection-quiet"]
           : hover.hovered ? Qt.alpha(theme.colors["selection-quiet"], 0.5) : "transparent"
    border.width: outlined ? 2 : 0
    border.color: theme.colors[strong ? "selection-outline" : "focus"]
    Accessible.role: Accessible.ListItem
    Accessible.ignored: masked
    Accessible.name: masked ? "" : [message.sender, message.subject, message.time, message.location ?? "",
                      message.completed ? message.preview : "",
                      message.unread ? qsTr("Unread") : "", message.starred ? qsTr("Starred") : "",
                      message.attachment ? qsTr("Attachment") : ""].filter(Boolean).join(", ")
    Accessible.selected: selected
    Accessible.onPressAction: row.activated(false, false)
    HoverHandler { id: hover }
    TapHandler {
        enabled: row.actionIndex >= 0 && !row.selecting
        acceptedButtons: Qt.RightButton
        onTapped: row.menuRequested(point.position)
    }
    TapHandler {
        id: tap
        readonly property bool additive: !!(point.modifiers & (Qt.ControlModifier | Qt.MetaModifier))
        property bool held: false
        onPressedChanged: if (pressed) held = false
        onLongPressed: {
            if (additive) return
            held = true
            row.activated(true, false)
        }
        onTapped: {
            if (held) return
            const pos = point.position
            const hit = mark.mapFromItem(row, pos)
            const target = row.hasAvatar ? Math.max(32, avatar.width) : 32
            const checkbox = mark.visible && Math.abs(hit.x - mark.width / 2) <= target / 2 &&
                Math.abs(hit.y - mark.height / 2) <= target / 2
            if (row.actionIndex >= 0 && !row.selecting) {
                if (checkbox) {
                    row.checkRequested()
                    return
                }
                if (thread.visible && thread.contains(thread.mapFromItem(row, pos))) {
                    row.conversationRequested()
                    return
                }
                if (star.visible && star.opacity > 0 && star.contains(star.mapFromItem(row, pos))) {
                    if (row.canStar) row.starRequested()
                    return
                }
            }
            row.activated(!!(point.modifiers & Qt.ShiftModifier), additive || checkbox)
        }
    }
    CheckMark {
        id: mark
        visible: row.selecting || (row.quick && (!row.hasAvatar || hover.hovered))
        objectName: "rowCheck-" + row.actionIndex
        on: row.selecting && row.selected
        Accessible.role: Accessible.CheckBox
        Accessible.name: qsTr("Select message")
        Accessible.checked: on
        Accessible.onPressAction: row.actionIndex >= 0 ? row.checkRequested() : row.activated(false, true)
        anchors.left: parent.left
        anchors.leftMargin: row.hasAvatar ? row.gutter + (avatar.width - width) / 2 : row.selecting ? 9 : 3
        y: row.hasAvatar ? avatar.y + (avatar.height - height) / 2
           : row.singleLine ? (row.height - height) / 2 : row.compact ? 9 : 11
    }
    Rectangle {
        visible: (!mark.visible || row.hasAvatar) && !!row.message.unread
        anchors.left: parent.left
        anchors.leftMargin: 8
        y: row.singleLine ? (row.height - 8) / 2 : row.compact ? 14 : 16
        width: 8; height: 8; radius: 4
        color: row.strong ? row.normal : theme.colors["accent-text"]
    }
    Avatar {
        id: avatar
        objectName: "rowAvatar"
        visible: row.hasAvatar && !mark.visible
        iconSource: row.masked ? "" : row.iconSource
        name: row.masked ? "" : row.message.sender ?? ""
        anchors.left: parent.left
        anchors.leftMargin: row.gutter
        y: row.singleLine ? 4 : 8
        width: row.singleLine ? row.height - 8 : 40
        height: width
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: row.textInset
        anchors.rightMargin: 12
        anchors.topMargin: row.singleLine ? 0 : row.compact ? 8 : 10
        anchors.bottomMargin: anchors.topMargin
        spacing: 0
        RowLayout {
            spacing: 8
            Ink {
                id: lead
                Layout.fillWidth: !row.singleLine
                Layout.preferredWidth: row.singleLine ? Math.min(104, row.width * 0.19) : -1
                Layout.minimumWidth: 0
                text: row.swap ? row.subject : row.sender
                color: row.masked ? "transparent" : row.normal
                Loader { anchors.fill: parent; active: row.masked; sourceComponent: Mask { over: lead } }
                styleName: !row.swap && row.message.unread ? "ui-strong" : "ui"
            }
            Ink {
                id: inlineSubject
                visible: row.singleLine
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: row.subject
                color: row.masked ? "transparent" : row.dense ? row.quiet : row.normal
                Loader { anchors.fill: parent; active: row.masked; sourceComponent: Mask { over: inlineSubject } }
            }
            AccountMark {
                visible: row.singleLine
                Layout.fillWidth: false
                Layout.preferredWidth: Math.min(120, row.width * 0.17)
                name: row.accountName
                hue: row.accountHue
                onStrong: row.strong
            }
            RowLayout {
                spacing: 8
                Layout.fillWidth: false
                Layout.preferredWidth: row.columns ? 100 : -1
                Item { visible: row.columns; Layout.fillWidth: true }
                Glyph { name: "paperclip"; visible: !!row.message.attachment; size: 14; ink: row.quiet }
                Item {
                    id: thread
                    objectName: "rowThread-" + row.actionIndex
                    visible: row.threadCount > 1 && !row.selecting
                    implicitWidth: Math.max(32, count.implicitWidth + 12)
                    implicitHeight: 16
                    containmentMask: Item { y: -8; width: thread.width; height: 32 }
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTr("Show conversation, %1 messages").arg(row.threadCount)
                    Accessible.onPressAction: row.conversationRequested()
                    HoverHandler { id: overThread; cursorShape: Qt.PointingHandCursor }
                    ToolTip.delay: 500
                    ToolTip.visible: overThread.hovered
                    ToolTip.text: Accessible.name
                    Rectangle {
                        anchors.centerIn: parent
                        width: parent.width; height: 18; radius: 9
                        color: Qt.alpha(row.normal, overThread.hovered ? 0.20 : 0.09)
                        Ink { id: count; anchors.centerIn: parent; styleName: "small"; text: row.threadCount; color: row.normal }
                    }
                }
                Item {
                    id: star
                    objectName: "rowStar-" + row.actionIndex
                    visible: !!row.message.starred || (row.actionIndex >= 0 && !!row.message.writable && !row.selecting)
                    opacity: row.message.starred || (row.quick && row.canStar) ? 1 : 0
                    implicitWidth: row.actionIndex >= 0 ? 18 : 14
                    implicitHeight: 14
                    containmentMask: Item { x: -7; y: -9; width: 32; height: 32 }
                    Accessible.ignored: !row.canStar
                    Accessible.role: Accessible.Button
                    Accessible.name: row.message.starred ? qsTr("Remove star") : qsTr("Star message")
                    Accessible.onPressAction: row.starRequested()
                    HoverHandler { id: overStar; enabled: row.canStar; cursorShape: Qt.PointingHandCursor }
                    ToolTip.delay: 500
                    ToolTip.visible: overStar.hovered
                    ToolTip.text: Accessible.name
                    Glyph {
                        anchors.centerIn: parent
                        name: "star"
                        size: 14
                        filled: !!row.message.starred
                        ink: row.strong ? row.normal : filled ? theme.colors["status-warning"] : row.quiet
                    }
                }
                Ink { text: row.message.time ?? ""; styleName: "time"; color: row.quiet }
            }
        }
        RowLayout {
            visible: !row.singleLine
            spacing: 8
            Ink {
                id: second
                Layout.fillWidth: true
                styleName: row.swap && row.message.unread ? "ui-strong" : "ui"
                text: row.swap ? row.sender : row.subject
                color: row.masked ? "transparent" : row.normal
                Loader { anchors.fill: parent; active: row.masked; sourceComponent: Mask { over: second } }
            }
            AccountMark {
                Layout.fillWidth: false
                Layout.maximumWidth: row.width * 0.4
                name: row.accountName
                hue: row.accountHue
                onStrong: row.strong
            }
        }
        Ink {
            id: excerpt
            Layout.fillWidth: true
            visible: row.lines > 0
            Layout.preferredHeight: 18 * row.lines
            styleName: "small"
            text: (row.message.preview || "").replace(/\s+/g, " ")
            color: row.masked ? "transparent" : row.quiet
            Loader { anchors.fill: parent; active: row.masked; sourceComponent: Mask { over: excerpt } }
            wrapMode: Text.Wrap
            maximumLineCount: Math.max(1, row.lines)
            verticalAlignment: Text.AlignTop
        }
    }
    Divider {
        objectName: "rowDivider"
        visible: !row.selected && !row.outlined
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: row.gutter
        anchors.rightMargin: 12
    }
}
