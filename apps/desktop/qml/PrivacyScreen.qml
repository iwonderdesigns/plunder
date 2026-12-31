import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

// The mail layout with its content replaced by bars. This draws its own copy
// from scrubbed text. It never uncovers or restyles the real window, which
// stays behind an opaque popup.
Item {
    id: screen
    required property var app
    readonly property var live: app.connectedMail
    readonly property bool connected: app.connected
    readonly property bool listShown: !app.inAgenda && !app.awaitingAccounts &&
        (!app.narrow || (connected ? live.listShown : !app.reading))
    readonly property var mail: app.inAgenda ? null : connected ? (live.openedId ? live.current : null) : app.current
    function reveal() { show.forceActiveFocus(Qt.TabFocusReason) }
    // Same shape, none of the characters.
    function scrub(text) { return String(text ?? "").replace(/\S/g, "n") }
    function row(index) {
        const m = (connected ? live.rowMessage(live.headers[index]) : app.rowAt(index)) ?? {}
        return {
            sender: scrub(m.sender || " n"), subject: scrub(m.subject || "nnnnnn"), preview: scrub(m.preview),
            time: m.time, unread: m.unread, starred: m.starred, attachment: !!m.attachment,
            account: connected ? app.accountLabel(m.account) : m.account
        }
    }
    component Bars: Ink {
        id: bars
        color: "transparent"
        Accessible.ignored: true
        Mask { over: bars }
    }
    Item {
        id: tabs
        objectName: "maskedTabs"
        readonly property var source: screen.app.mailTabStrip
        visible: source.pages.length > 1
        y: screen.app.unified ? 56 : 0
        width: parent.width
        height: source.height
        z: 1
        Divider { anchors.bottom: parent.bottom; width: parent.width }
        Row {
            anchors.fill: parent
            spacing: 2
            Repeater {
                model: tabs.source.pages
                Tool {
                    required property var modelData
                    required property int index
                    enabled: false
                    inert: true
                    width: Math.min(200, (tabs.width - 100) / tabs.source.pages.length)
                    current: index === tabs.source.active
                    text: screen.app.maskedName(modelData.view)
                }
            }
        }
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.topMargin: !screen.app.unified && tabs.visible ? tabs.height : 0
        spacing: 0
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            Sidebar {
                visible: screen.app.wide
                enabled: false
                masked: true
                app: screen.app
                Layout.preferredWidth: screen.app.sidebarWidth - 1
                Layout.fillHeight: true
            }
            Rectangle {
                visible: screen.app.wide
                color: screen.app.sidebarDivider
                Layout.fillHeight: true
                implicitWidth: 1
            }
            GridLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                columns: screen.app.bottom || screen.app.narrow ? 1 : 3
                rowSpacing: 0
                columnSpacing: 0
                ColumnLayout {
                    visible: screen.listShown && !screen.app.narrow
                    Layout.preferredWidth: screen.app.bottom ? -1 : screen.app.listWidth
                    Layout.maximumWidth: screen.app.bottom ? Infinity : screen.app.listWidth
                    Layout.preferredHeight: screen.app.bottom ? Math.round(screen.height * 0.4) : -1
                    Layout.maximumHeight: screen.app.bottom ? Math.round(screen.height * 0.4) : Infinity
                    Layout.fillWidth: screen.app.bottom
                    Layout.fillHeight: !screen.app.bottom
                    spacing: 0
                    RowLayout {
                        Layout.preferredHeight: 55
                        Layout.leftMargin: 16 + screen.app.leadingInset
                        Layout.rightMargin: 16
                        spacing: 4
                        Tool { visible: !screen.app.wide; enabled: false; inert: true; iconOnly: true; glyph: screen.app.unified ? "sidebar" : "menu" }
                        Ink {
                            objectName: "maskedTitle"
                            Layout.fillWidth: true
                            styleName: "heading"
                            text: screen.app.maskedName(screen.app.activeView)
                        }
                        Tool { enabled: false; inert: true; iconOnly: true; glyph: "filter" }
                    }
                    Divider { Layout.bottomMargin: screen.app.tabSpace }
                    MaskedList { visible: parent.visible }
                }
                Rectangle {
                    visible: screen.listShown && !screen.app.narrow
                    color: theme.colors.divider
                    Layout.fillHeight: !screen.app.bottom
                    Layout.fillWidth: screen.app.bottom
                    implicitWidth: 1
                    implicitHeight: 1
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 0
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 55
                        Layout.leftMargin: 16 + (screen.app.narrow || !screen.listShown ? screen.app.leadingInset : 0)
                        Layout.rightMargin: 16 + screen.app.trailingInset
                        spacing: 12
                        Glyph { name: "eye-off" }
                        Ink { styleName: "ui-strong"; text: qsTr("Privacy screen is on") }
                        Ink {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            horizontalAlignment: Text.AlignRight
                            styleName: "small"
                            muted: true
                            wrapMode: Text.Wrap
                            maximumLineCount: 2
                            text: screen.app.screenSharing ? qsTr("Turned on because you’re sharing your screen") :
                                qsTr("Screen sharing isn’t detected automatically")
                        }
                        Tool {
                            id: show
                            objectName: "revealMail"
                            framed: true
                            enabled: !screen.app.screenSharing
                            text: qsTr("Show mail")
                            onClicked: screen.app.manualPrivacy = false
                        }
                    }
                    Divider { Layout.bottomMargin: screen.app.bottom ? 0 : screen.app.tabSpace }
                    MaskedList { visible: screen.app.narrow && screen.listShown }
                    Item {
                        id: page
                        visible: !screen.app.narrow || !screen.listShown
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        ColumnLayout {
                            visible: !!screen.mail
                            x: 24
                            y: 24
                            width: page.width - 48
                            spacing: 16
                            Bars {
                                objectName: "maskedSubject"
                                Layout.fillWidth: true
                                styleName: "title"
                                wrapMode: Text.Wrap
                                maximumLineCount: 2
                                text: screen.scrub(screen.mail?.subject || "nnnnnn")
                            }
                            Bars {
                                Layout.fillWidth: true
                                styleName: "ui-strong"
                                text: screen.scrub(screen.mail?.sender || "nnnnnn")
                            }
                            Repeater {
                                // Enough to fill a tall window without scrubbing a huge message.
                                model: screen.scrub(String((screen.connected ? screen.live.body : screen.mail?.body) ?? "").slice(0, 4000))
                                    .split(/\n{2,}/).filter(Boolean)
                                Bars {
                                    required property string modelData
                                    Layout.fillWidth: true
                                    Layout.maximumWidth: 640
                                    styleName: "reading"
                                    font.pixelSize: screen.app.messageSize
                                    lineHeight: Math.round(spec.height * font.pixelSize / spec.size)
                                    wrapMode: Text.Wrap
                                    elide: Text.ElideNone
                                    text: modelData
                                }
                            }
                            Rectangle {
                                visible: !!screen.mail?.previewCover
                                Layout.fillWidth: true
                                Layout.preferredHeight: screen.app.coverHeight(parent.width)
                                radius: theme.assets.sizes["radius-sm"]
                                color: theme.colors["selection-quiet"]
                            }
                        }
                    }
                }
            }
        }
    }
    component MaskedList: ListView {
        id: rows
        objectName: "maskedRows"
        readonly property var source: screen.connected ? screen.live.rowView : screen.app.rowView
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.margins: 4
        clip: true
        enabled: false
        interactive: false
        Accessible.ignored: true
        model: screen.connected ? screen.live.headers.length : screen.app.rowCount
        // Stay where the real list is scrolled to.
        function follow() { if (visible) contentY = source.contentY - source.originY + originY }
        onHeightChanged: Qt.callLater(follow)
        onCountChanged: Qt.callLater(follow)
        Component.onCompleted: Qt.callLater(follow)
        delegate: ConversationRow {
            required property int index
            app: screen.app
            width: rows.width
            masked: true
            message: screen.row(index)
            selected: false
            listFocused: false
            accountHue: screen.connected ? screen.app.accountHue(screen.live.headers[index]?.account)
                : screen.app.accounts.find(a => a.accountId === screen.app.rowAt(index)?.accountId)?.hue ?? "gray"
        }
    }
}
