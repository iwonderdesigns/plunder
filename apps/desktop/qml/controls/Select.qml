import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ComboBox {
    id: select
    // Optional account color, shown as a dot beside the current value.
    property string hue: ""
    implicitHeight: 36
    implicitWidth: 200
    padding: 0
    opacity: enabled ? 1 : 0.5
    background: Rectangle {
        radius: theme.assets.sizes["radius-md"]
        color: select.hovered ? theme.colors["selection-quiet"] : "transparent"
        border.width: select.visualFocus || select.popup.visible ? 2 : 1
        border.color: theme.colors[select.visualFocus || select.popup.visible ? "focus" : "control-border"]
    }
    contentItem: RowLayout {
        spacing: 8
        Rectangle {
            visible: select.hue.length > 0
            Layout.leftMargin: 12
            implicitWidth: 8; implicitHeight: 8; radius: 4
            color: select.hue ? theme.colors["hue-" + select.hue] : "transparent"
        }
        Ink {
            Layout.leftMargin: select.hue ? 0 : 12
            Layout.rightMargin: 36
            Layout.fillWidth: true
            text: select.displayText
        }
    }
    indicator: Glyph {
        anchors.right: parent.right
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        name: "chevron-down"
        size: 16
        ink: theme.colors["text-muted"]
    }
    delegate: ItemDelegate {
        id: option
        required property int index
        width: ListView.view?.width ?? 0
        height: 36
        text: select.textAt(index)
        highlighted: select.highlightedIndex === index
        contentItem: Ink {
            text: option.text
            font.weight: select.currentIndex === option.index ? Font.DemiBold : Font.Normal
        }
        background: MenuHighlight { on: option.highlighted }
    }
    popup: Popup {
        y: select.height + 4
        width: select.width
        padding: 8
        implicitHeight: contentItem.implicitHeight + 16
        background: Raised {}
        contentItem: ListView {
            clip: true
            implicitHeight: contentHeight
            model: select.popup.visible ? select.delegateModel : null
            currentIndex: select.highlightedIndex
        }
    }
}
