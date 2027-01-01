import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    required property var app
    required property var service
    property bool failed: false
    readonly property var panes: ["inbox", "paintbrush", "keyboard", "settings", "shield", "clock", "bell",
        ...(app.connected && app.hasConnections ? ["square-pen", "signature"] : []), ...(app.profiles ? ["users"] : []), "server"]
    readonly property var titles: [qsTr("Accounts"), qsTr("Appearance"), qsTr("Shortcuts"), qsTr("General"), qsTr("Privacy and security"), qsTr("Follow-ups"), qsTr("Notifications"), ...(app.connected && app.hasConnections ? [qsTr("Composing"), qsTr("Signatures")] : []), ...(app.profiles ? [qsTr("Profiles")] : []), qsTr("About")]
    property int page: 0
    function matchesAbout(term) {
        return qsTr("Restart server").toLowerCase().includes(term) ||
            qsTr("Version").toLowerCase().includes(term) || "plunderd".includes(term)
    }
    function showUpdates() {
        page = 3
        Qt.callLater(general.focusUpdates)
    }
    readonly property bool compact: width < 940
    width: Math.min(1100, parent.width)
    height: Math.min(800, parent.height)
    padding: 0
    background: Rectangle { color: theme.colors["surface-window"] }
    onOpened: if (page === 0) accounts.focusSelected()
    onAboutToHide: accounts.cancelSetup()
    onClosed: app.restoreMailFocus()
    onAboutToShow: {
        page = 0
        search.clear()
        accounts.reset()
    }

    Shortcut {
        sequence: "Ctrl+Tab"
        enabled: sheet.visible && !shortcuts.recording && !accounts.settingUp
        onActivated: {
            search.clear()
            sheet.page = (sheet.page + 1) % sheet.panes.length
        }
    }
    contentItem: RowLayout {
        spacing: 0
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: sheet.compact ? 64 : 247
            color: theme.colors["surface-sidebar"]
            ColumnLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                anchors.bottomMargin: 12
                spacing: 2
                RowLayout {
                    Layout.preferredHeight: 56
                    Layout.leftMargin: 4
                    spacing: 10
                    BrandMark {}
                    Ink { visible: !sheet.compact; text: "Plunder"; styleName: "ui-strong" }
                }
                Ink {
                    visible: !sheet.compact
                    leftPadding: 12
                    topPadding: 4
                    bottomPadding: 8
                    text: qsTr("Preferences")
                    styleName: "heading"
                }
                ScrollView {
                    id: navigation
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    contentWidth: availableWidth
                    Column {
                        width: navigation.availableWidth
                        spacing: 2
                        Repeater {
                            model: [
                                [qsTr("General"), "settings"], [qsTr("Profiles"), "users"],
                                [qsTr("Accounts"), "inbox"], [qsTr("Appearance"), "paintbrush"],
                                [qsTr("Composing"), "square-pen"], [qsTr("Signatures"), "signature"],
                                [qsTr("Notifications"), "bell"], [qsTr("Shortcuts"), "keyboard"],
                                [qsTr("Privacy and security"), "shield"], [qsTr("AI"), "sparkles"],
                                [qsTr("Plugins"), "puzzle"], [qsTr("Follow-ups"), "clock"], [qsTr("Advanced"), "sliders-horizontal"],
                                [qsTr("About"), "server"]
                            ]
                            Tool {
                                id: entry
                                required property var modelData
                                width: parent.width
                                spacing: 12
                                text: modelData[0]
                                glyph: modelData[1]
                                iconOnly: sheet.compact
                                enabled: sheet.panes.includes(glyph)
                                visible: text.toLowerCase().includes(search.text.trim().toLowerCase()) ||
                                    (glyph === "server" && sheet.matchesAbout(search.text.trim().toLowerCase()))
                                current: glyph === sheet.panes[sheet.page]
                                Accessible.selected: current
                                // Ctrl+Tab and search can select a pane below the fold.
                                function revealCurrent() {
                                    if (!current || !visible) return
                                    const view = navigation.contentItem
                                    if (y < view.contentY) view.contentY = y
                                    else if (y + height > view.contentY + view.height)
                                        view.contentY = y + height - view.height
                                }
                                onCurrentChanged: if (current) Qt.callLater(revealCurrent)
                                onYChanged: if (current) Qt.callLater(revealCurrent)
                                Connections {
                                    target: navigation
                                    function onAvailableHeightChanged() { if (entry.current) Qt.callLater(entry.revealCurrent) }
                                }
                                iconInk: theme.colors[current ? "accent-text" : "text-muted"]
                                onClicked: sheet.page = sheet.panes.indexOf(glyph)
                            }
                        }
                    }
                }
                Divider { color: theme.colors["divider-sidebar"]; Layout.bottomMargin: 6 }
                Tool {
                    Layout.fillWidth: true
                    text: qsTr("Back to mail")
                    iconOnly: sheet.compact
                    glyph: "chevron-left"
                    spacing: 12
                    onClicked: sheet.close()
                }
            }
        }
        Rectangle { Layout.fillHeight: true; implicitWidth: 1; color: theme.colors["divider-sidebar"] }
        ColumnLayout {
            Layout.fillHeight: true
            Layout.fillWidth: true
            spacing: 0
            RowLayout {
                Layout.leftMargin: 24
                Layout.rightMargin: 24
                Layout.preferredHeight: 55
                Ink {
                    Layout.fillWidth: true
                    styleName: "heading"
                    text: sheet.titles[sheet.page]
                }
                Field {
                    id: search
                    objectName: "preferencesSearch"
                    Layout.preferredWidth: 260
                    placeholderText: qsTr("Search preferences")
                    Accessible.name: placeholderText
                    glyph: "search"
                    onAccepted: {
                        const term = text.trim().toLowerCase()
                        const index = sheet.titles.findIndex(title => title.toLowerCase().includes(term))
                        if (index >= 0) sheet.page = index
                        else if (term && sheet.matchesAbout(term)) sheet.page = sheet.panes.indexOf("server")
                        else if (term && qsTr("Updates").toLowerCase().includes(term)) sheet.showUpdates()
                    }
                }
            }
            Divider {}
            AboutPane {
                service: sheet.service
                app: sheet.app
                visible: sheet.panes[sheet.page] === "server"
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            ProfilesPane {
                profiles: sheet.app.profiles
                visible: sheet.panes[sheet.page] === "users"
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            WritingPane {
                service: sheet.app.providers
                signatures: sheet.page === 8
                visible: sheet.panes[sheet.page] === "square-pen" || sheet.panes[sheet.page] === "signature"
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            NotificationPane {
                provider: sheet.app.providers
                visible: sheet.page === 6
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            ConnectedFollowUps {
                service: sheet.app.providers
                visible: sheet.page === 5 && sheet.app.connected
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            FollowUpPane {
                app: sheet.app
                visible: sheet.page === 5 && !sheet.app.connected
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            PrivacyPane {
                app: sheet.app
                visible: sheet.page === 4
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            GeneralPane {
                id: general
                updates: sheet.app.updates
                login: sheet.app.login
                visible: sheet.page === 3
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            AccountsPane {
                id: accounts
                Layout.fillWidth: true
                Layout.fillHeight: true
                visible: sheet.page === 0
                sheet: sheet
            }
            ShortcutsPane {
                id: shortcuts
                commands: sheet.app.commands
                visible: sheet.page === 2
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
            AppearancePane {
                app: sheet.app
                visible: sheet.page === 1
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
        }
    }
}
