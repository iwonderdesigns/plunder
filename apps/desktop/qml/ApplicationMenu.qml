import QtQuick
import QtQuick.Controls
import "controls"

// Tiled desktops keep their full-height mail panes. F10 also works in the
// list-only layout, where the reader's More button isn't visible.
ActionMenu {
    id: menu
    required property var commands
    objectName: "applicationMenu"
    readonly property bool canLock: !!commands.app.appLock
    readonly property bool tight: canLock && commands.app.height < 510
    readonly property int separatorPadding: tight ? 0 : commands.app.height < 520 ? 2 : 8
    topPadding: tight ? 2 : 8
    bottomPadding: topPadding
    margins: tight ? 2 : 8
    width: 320
    x: mirrored ? parent.width - width - 8 : 8
    y: tight ? 2 : 8
    ActionItem { objectName: "appCompose"; action: menu.commands.compose; glyph: "square-pen" }
    ActionItem { action: menu.commands.search; glyph: "search" }
    ActionItem { action: menu.commands.undo; glyph: "undo-2" }
    MenuSeparator { height: 1 + 2 * menu.separatorPadding; padding: menu.separatorPadding; contentItem: Divider {} }
    ActionItem { action: menu.commands.reply; glyph: "reply" }
    ActionItem { objectName: "appStar"; action: menu.commands.star; glyph: "star" }
    ActionItem { objectName: "appArchive"; action: menu.commands.archive; glyph: menu.commands.restorable ? "inbox" : "archive" }
    ActionItem { action: menu.commands.trash; glyph: "trash-2" }
    MenuSeparator { height: 1 + 2 * menu.separatorPadding; padding: menu.separatorPadding; contentItem: Divider {} }
    ActionItem { objectName: "appPreferences"; action: menu.commands.preferences; glyph: "settings" }
    ActionItem { objectName: "appUpdates"; action: menu.commands.updates }
    ActionItem { action: menu.commands.help; glyph: "keyboard" }
    ActionItem {
        objectName: "appLock"
        visible: menu.canLock
        height: visible ? 36 : 0
        action: menu.commands.lock
        glyph: "lock"
    }
    ActionItem { objectName: "appClose"; action: menu.commands.closeWindow }
    ActionItem { objectName: "appQuit"; action: menu.commands.quit }
}
