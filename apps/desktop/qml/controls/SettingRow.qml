import QtQuick
import QtQuick.Layouts

GridLayout {
    readonly property bool stacked: width < 666
    id: setting
    required property string label
    property string help: ""
    Layout.fillWidth: true
    Layout.minimumHeight: setting.stacked ? 51 : Math.max(51, implicitHeight + 14)
    Layout.topMargin: setting.stacked ? 8 : 0
    Layout.bottomMargin: setting.stacked ? 8 : 0
    columns: setting.stacked ? 1 : 2
    columnSpacing: 24
    rowSpacing: 4
    ColumnLayout {
        Layout.fillWidth: true
        Layout.fillHeight: false
        spacing: 0
        Ink { Layout.fillWidth: true; text: setting.label }
        Ink {
            visible: !!text
            Layout.fillWidth: true
            text: setting.help
            muted: true
            styleName: "small"
            wrapMode: Text.Wrap
        }
    }
}
