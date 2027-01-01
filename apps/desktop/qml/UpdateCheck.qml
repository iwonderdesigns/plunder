import QtQuick
import QtCore

Item {
    id: updates
    required property var app
    required property var backend
    property var installer: null
    property var result: ({})
    property bool busy: false
    property bool failed: false
    property bool manual: false
    property string announced: ""
    readonly property bool automatic: installer ? installer.automatic : preferences.item?.automatic ?? false
    readonly property string version: result.installed ?? Qt.application.version
    readonly property string channel: version.startsWith("0.") ? qsTr("Preview") : qsTr("Stable")
    readonly property string summary: failed ? qsTr("Couldn’t check for updates. Try again.")
        : busy ? qsTr("Checking for updates…")
        : result.available ? qsTr("Plunder %1 is available.").arg(result.latest)
        : result.checked ? qsTr("No newer release at the last check.") : qsTr("Check for new releases on GitHub.")
    visible: false

    Loader {
        id: preferences
        active: !!updates.app.layoutFile.toString() && !updates.installer
        sourceComponent: Component {
            Settings {
                location: updates.app.layoutFile
                category: "updates"
                property bool automatic: updates.app.packagedUpdates
            }
        }
    }
    function setAutomatic(value) {
        if (installer) installer.automatic = value
        else if (preferences.item) preferences.item.automatic = value
    }
    function check(explicit) {
        if (installer) {
            if (explicit) installer.check()
            return
        }
        if (busy) {
            if (explicit) manual = true
            return
        }
        busy = true
        failed = false
        manual = explicit
        backend.check_updates(explicit ? 2 : 1)
    }
    Component.onCompleted: backend.check_updates(0)
    Connections {
        target: updates.backend
        function onUpdate_result(mode, payload) {
            if (!mode && (updates.busy || updates.result.checked)) return
            if (payload) updates.result = JSON.parse(payload)
            if (!mode) return
            updates.busy = false
            updates.failed = !payload && updates.manual
            if (!updates.manual && updates.automatic && payload && updates.result.available &&
                    updates.app.mailActive && updates.announced !== updates.result.latest) {
                updates.announced = updates.result.latest
                updates.app.announceUpdate(updates.summary)
            }
        }
    }
    Timer {
        running: updates.automatic && !updates.installer
        interval: 3600000
        triggeredOnStart: true
        repeat: true
        onTriggered: if (!updates.busy) updates.check(false)
    }
}
