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
}
