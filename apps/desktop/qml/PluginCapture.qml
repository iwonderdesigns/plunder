import QtQuick
import QtQuick.Layouts
import "controls"

// Still images only. No executable plugin code or mailbox bindings.
Rectangle {
    id: frame
    required property var report
    required property string kind
    required property int slotIndex
    color: theme.colors["surface-window"]

    ColumnLayout {
        visible: frame.kind === "access"
        anchors.fill: parent
        anchors.margins: 32
        spacing: 16
        Ink { styleName: "heading"; text: qsTr("Review access") }
        Divider {}
        Ink { Layout.fillWidth: true; styleName: "heading"; text: frame.report.name }
        Ink { Layout.fillWidth: true; muted: true; text: frame.report.id + " · " + frame.report.version }
        Ink { text: qsTr("Requested permissions"); styleName: "heading" }
        Ink { visible: !frame.report.permissions.length; text: qsTr("No permissions requested") }
        Repeater {
            model: frame.report.permissions
            ColumnLayout {
                required property string modelData
                Layout.fillWidth: true
                spacing: 6
                Ink {
                    text: ({"mail.headers": qsTr("Read message headers"),
                            "storage": qsTr("Store plugin data"),
                            "send.cancel": qsTr("Stop a message before sending")})[parent.modelData] ?? parent.modelData
                }
                Ink { muted: true; text: parent.modelData }
                Divider {}
            }
        }
        Ink {
            Layout.fillWidth: true
            visible: !!frame.report.events.length
            text: frame.report.events.join(" · ")
            muted: true
            wrapMode: Text.Wrap
        }
        Item { Layout.fillHeight: true }
        Ink { text: qsTr("Developer preview · No account access granted"); muted: true }
    }

    ColumnLayout {
        visible: frame.kind === "preferences"
        anchors.fill: parent
        anchors.margins: 32
        spacing: 12
        Ink { text: qsTr("Preferences  /  Plugins"); muted: true }
        Ink { Layout.fillWidth: true; styleName: "heading"; text: frame.report.name }
        Divider {}
        Repeater {
            model: frame.report.preferences
            SettingRow {
                id: pref
                required property var modelData
                label: modelData.label
                SettingSwitch { visible: pref.modelData.type === "toggle"; checked: !!pref.modelData.value }
                Ink { Layout.preferredWidth: 380; visible: pref.modelData.type === "time"; text: String(pref.modelData.value) }
            }
        }
        Item { Layout.fillHeight: true }
        Divider {}
        Ink {
            Layout.fillWidth: true
            text: frame.report.decision?.cancel ?? qsTr("Developer preview · Synthetic settings")
            color: theme.colors[frame.report.decision?.cancel ? "status-danger" : "text-muted"]
        }
    }

    RowLayout {
        anchors.fill: parent
        visible: frame.kind === "view"
        spacing: 0
        Rectangle {
            visible: frame.width >= 1120
            Layout.preferredWidth: 232
            Layout.fillHeight: true
            color: theme.colors["surface-sidebar"]
            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 12
                spacing: 4
                Ink { Layout.preferredHeight: 42; text: qsTr("Plunder"); styleName: "heading" }
                Tool { glyph: "inbox"; text: qsTr("Inbox"); inert: true }
                Divider {}
                Ink { Layout.fillWidth: true; Layout.preferredHeight: 36; text: frame.report.sidebar?.title ?? ""; muted: true }
                Repeater {
                    model: frame.report.views
                    Tool {
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        text: modelData.title
                        current: index === frame.slotIndex
                        inert: true
                        badge: String(modelData.rows.length)
                    }
                }
                Item { Layout.fillHeight: true }
            }
        }
        ColumnLayout {
            id: workspace
            readonly property var view: frame.report.views[frame.slotIndex]
            Layout.fillHeight: true
            Layout.fillWidth: true
            spacing: 0
            RowLayout {
                Layout.leftMargin: 16
                Layout.preferredHeight: 55
                Glyph { visible: frame.width < 1120; name: "menu" }
                Glyph { name: frame.report.sidebar?.icon ?? "" }
                Ink { Layout.fillWidth: true; text: frame.report.name; styleName: "heading" }
            }
            Divider {}
            Ink {
                Layout.leftMargin: 24
                Layout.preferredHeight: 72
                Layout.fillWidth: true
                styleName: "heading"
                text: workspace.view?.title ?? ""
            }
            RowLayout {
                Layout.leftMargin: 24
                Layout.rightMargin: 24
                Layout.preferredHeight: 36
                Ink { Layout.preferredWidth: 112; text: qsTr("Time"); muted: true }
                Ink { Layout.fillWidth: true; text: qsTr("Conversation"); muted: true }
                Ink { Layout.preferredWidth: 144; text: qsTr("Account"); muted: true }
            }
            Divider {}
            Repeater {
                model: workspace.view?.rows ?? []
                RowLayout {
                    required property var modelData
                    Layout.leftMargin: 24
                    Layout.rightMargin: 24
                    Layout.preferredHeight: 64
                    Ink { Layout.preferredWidth: 112; text: Qt.formatTime(new Date(parent.modelData.time), "hh:mm") }
                    ColumnLayout {
                        Layout.fillWidth: true
                        Ink { Layout.fillWidth: true; text: parent.parent.modelData.title }
                        Ink { Layout.fillWidth: true; muted: true; text: parent.parent.modelData.subtitle }
                    }
                    Ink { Layout.preferredWidth: 144; text: parent.modelData.account }
                }
            }
            Ink {
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 64
                visible: !workspace.view?.rows.length
                text: qsTr("No items in this view")
                muted: true
            }
            Item { Layout.fillHeight: true }
        }
    }

    ColumnLayout {
        id: reader
        readonly property var action: frame.report.actions[frame.slotIndex]
        visible: frame.kind === "action"
        anchors.fill: parent
        anchors.margins: 24
        spacing: 12
        Ink { text: frame.report.name; muted: true }
        Divider {}
        Ink { Layout.fillWidth: true; styleName: "heading"; text: frame.report.subject }
        RowLayout {
            Layout.fillWidth: true
            Ink { Layout.fillWidth: true; text: frame.report.sender }
            Tool {
                glyph: reader.action?.icon ?? ""
                text: reader.action?.label ?? ""
                current: true
                inert: true
                Item {
                    anchors.top: parent.bottom
                    anchors.topMargin: 4
                    anchors.right: parent.right
                    width: 320
                    height: choices.implicitHeight
                    Raised { anchors.fill: parent }
                    ColumnLayout {
                        id: choices
                        width: parent.width
                        spacing: 0
                        Ink {
                            Layout.margins: 16
                            Layout.fillWidth: true
                            text: reader.action?.popover.title ?? ""
                            styleName: "heading"
                        }
                        Repeater {
                            model: [qsTr("Later today"), qsTr("Tomorrow"), qsTr("Next Monday"), qsTr("Choose date and time…")]
                            Tool {
                                required property string modelData
                                Layout.fillWidth: true
                                Layout.leftMargin: 8
                                Layout.rightMargin: 8
                                Layout.preferredHeight: 36
                                text: modelData
                                inert: true
                            }
                        }
                        Divider {}
                        RowLayout {
                            Layout.margins: 16
                            CheckMark { on: reader.action?.popover.checked ?? false }
                            Ink { Layout.fillWidth: true; text: reader.action?.popover.checkbox ?? "" }
                        }
                    }
                }
            }
        }
        Item { Layout.fillHeight: true }
    }
}
