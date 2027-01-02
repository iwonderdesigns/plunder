import QtQuick
import Qt.labs.platform as Platform

// Native roles merge Preferences and Quit into the macOS application menu.
Platform.MenuBar {
    id: bar
    required property var commands
    objectName: "macMenuBar"

    component Entry: Platform.MenuItem {
        required property var command
        objectName: "native-" + command.commandId
        role: Platform.MenuItem.NoRole
        enabled: command.available
        shortcut: command.nativeKey && enabled ? command.sequence : ""
        text: command.text + (command.nativeKey || !command.keys ? "" : "    " + command.keys)
        onTriggered: if (command.available) command.trigger()
    }

    Platform.Menu {
        title: qsTr("File")
        Entry { command: bar.commands.compose }
        Entry { command: bar.commands.save }
        Platform.MenuSeparator {}
        Entry { command: bar.commands.lock; visible: !!bar.commands.app.appLock }
        Entry { command: bar.commands.closeWindow }
        Entry { command: bar.commands.preferences; role: Platform.MenuItem.PreferencesRole }
        Entry { command: bar.commands.updates; role: Platform.MenuItem.ApplicationSpecificRole }
        Entry { command: bar.commands.quit; role: Platform.MenuItem.QuitRole }
    }
    Platform.Menu {
        title: qsTr("Edit")
        Entry { command: bar.commands.undo }
        Entry { command: bar.commands.selectAll }
        Platform.MenuSeparator {}
        Entry { command: bar.commands.search }
    }
    Platform.Menu {
        title: qsTr("View")
        visible: bar.commands.app.unified
        Entry { command: bar.commands.sidebar }
    }
    Platform.Menu {
        title: qsTr("Go")
        Entry { command: bar.commands.next }
        Entry { command: bar.commands.previous }
        Entry { command: bar.commands.open }
        Entry { command: bar.commands.back }
    }
    Platform.Menu {
        title: qsTr("Message")
        Entry { command: bar.commands.reply }
        Entry { command: bar.commands.replyAll }
        Entry { command: bar.commands.forward }
        Entry { command: bar.commands.toggleSelection; visible: !!command.sequence }
        Platform.MenuSeparator {}
        Entry { command: bar.commands.read }
        Entry { command: bar.commands.markRead; visible: !!command.sequence }
        Entry { command: bar.commands.markUnread; visible: !!command.sequence }
        Entry { command: bar.commands.star }
        Platform.Menu {
            id: labels
            title: bar.commands.label.text
            enabled: bar.commands.label.available
            Instantiator {
                model: bar.commands.app.locked ? [] : bar.commands.app.labels
                delegate: Platform.MenuItem {
                    id: label
                    required property var modelData
                    text: modelData.name
                    role: Platform.MenuItem.NoRole
                    checkable: true
                    checked: bar.commands.mail?.label === text
                    onTriggered: if (bar.commands.label.available) bar.commands.label.trigger(label)
                }
                onObjectAdded: (index, item) => labels.insertItem(index, item)
                onObjectRemoved: (index, item) => labels.removeItem(item)
            }
            Platform.MenuSeparator {}
            Entry { command: bar.commands.removeLabel }
        }
        Platform.MenuSeparator {}
        Entry { command: bar.commands.archive }
        Entry { command: bar.commands.trash }
    }
    Platform.Menu {
        title: qsTr("Help")
        Entry { command: bar.commands.help }
    }
}
