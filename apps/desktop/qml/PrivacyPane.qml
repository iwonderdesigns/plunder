import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var app
    readonly property var provider: app.providers
    readonly property var policy: app.autoLock
    readonly property var options: policy?.settings ?? ({ enabled: false, minutes: 10, desktop: true, sleep: true })
    readonly property var times: [0, 1, 5, 10, 15, 30, 60]
    clip: true
    contentWidth: availableWidth
    onVisibleChanged: if (visible) {
        contentItem.contentY = 0
        if (images.enabled && (app.connected || !master.enabled)) images.forceActiveFocus(Qt.TabFocusReason)
        else if (master.enabled) master.forceActiveFocus(Qt.TabFocusReason)
    }
    Connections {
        target: pane.provider
        function onMailReady(action, name, arg, result, error) {
            if (!pane.visible || action !== "manage" || !error) return
            if (arg === "attachment-index") {
                feedback.post(qsTr("Couldn’t update attachment search. Check local tools and account access."), true)
                pane.provider.refresh()
                return
            }
            if (arg !== "privacy-report") return
            feedback.post(qsTr("Couldn’t update the privacy report for %1. Try again.").arg(name), true)
            pane.provider.refresh()
        }
    }
    FeedbackToast {
        id: feedback
        parent: pane
        paused: !pane.visible
        undoName: "dismissPrivacyFeedback"
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: 16
        width: Math.min(implicitWidth, parent.width - 32)
    }
    function change(key, value) {
        const next = Object.assign({}, options)
        next[key] = value
        policy.configure(next.enabled, next.minutes, next.desktop, next.sleep)
    }
    function reveal(control) {
        const y = control.mapToItem(contentItem.contentItem, 0, 0).y
        if (y < contentItem.contentY || y + control.height > contentItem.contentY + availableHeight)
            contentItem.contentY = Math.max(0, y - availableHeight / 2)
    }
    component Heading: Ink {
        Layout.topMargin: 16
        Layout.bottomMargin: 4
        styleName: "heading"
    }
    component Choice: Select {
        Layout.preferredWidth: 380
        Accessible.name: parent.label
        onActiveFocusChanged: if (activeFocus) pane.reveal(this)
    }
    component Trigger: SettingSwitch {
        required property string key
        enabled: !!pane.policy && (key === "enabled" || pane.options.enabled)
        Accessible.name: parent.label
        Accessible.description: parent.help
        checked: pane.options[key]
        onToggled: pane.change(key, checked)
        onActiveFocusChanged: if (activeFocus) pane.reveal(this)
    }
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 0
        Heading { text: qsTr("Reading mail") }
        SettingRow {
            label: qsTr("Block remote images")
            help: pane.provider?.imageSupport
                ? qsTr("Turning this off lets senders see when you open mail. You can also show images once in a message.")
                : qsTr("Formatted mail requires Qt WebEngine.")
            SettingSwitch {
                id: images
                objectName: "blockRemoteImages"
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.provider?.blockImages ?? true
                enabled: !!pane.provider?.imageSupport
                onToggled: pane.provider.setImagePolicy(checked, pane.provider.blockPixels)
                onActiveFocusChanged: if (activeFocus) pane.reveal(this)
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Block tracking pixels")
            help: qsTr("Blocks likely tracking pixels even when images are shown.")
            SettingSwitch {
                objectName: "blockTrackingPixels"
                Accessible.name: parent.label
                Accessible.description: parent.help
                checked: pane.provider?.blockPixels ?? true
                enabled: !!pane.provider?.imageSupport
                onToggled: pane.provider.setImagePolicy(pane.provider.blockImages, checked)
                onActiveFocusChanged: if (activeFocus) pane.reveal(this)
            }
        }
        Repeater {
            model: pane.provider?.accounts ?? []
            delegate: SettingRow {
                required property var modelData
                id: report
                readonly property var counts: modelData.privacyReport
                label: qsTr("Privacy report · %1").arg(modelData.account)
                help: counts
                    ? qsTr("Cached messages with remote images: %1. With likely tracking pixels: %2.").arg(counts.remote).arg(counts.tracker)
                    : qsTr("Count remote images and likely tracking pixels in cached mail. Image blocking stays the same.")
                SettingSwitch {
                    objectName: "privacyReport-" + report.modelData.account
                    Accessible.name: parent.label
                    Accessible.description: parent.help
                    checked: !!report.counts
                    enabled: !pane.provider.busy && !!report.modelData.generation
                    onToggled: pane.provider.manage(report.modelData.account, {action: "privacy-report",
                        generation: report.modelData.generation, enabled: checked})
                    onActiveFocusChanged: if (activeFocus) pane.reveal(this)
                }
            }
        }
        Ink {
            visible: !!pane.provider?.imagePolicyError
            text: qsTr("Couldn’t save image settings. Check profile access.")
            color: theme.colors["status-danger"]
        }
        Heading { visible: !!pane.provider?.accounts.length; text: qsTr("Attachment search") }
        Repeater {
            model: pane.provider?.accounts ?? []
            SettingRow {
                id: indexing
                required property var modelData
                readonly property var status: modelData.attachmentIndex ?? ({mode: 0, max: 1})
                label: modelData.account
                help: (status.mode ? qsTr("%1 of %2 indexed · %3 failed. Turn off to erase the index.")
                    .arg(status.ready).arg(status.total).arg(status.failed) :
                    qsTr("Index downloaded files locally. PDF uses Poppler and image OCR uses Tesseract.")) +
                    (status.max < 3 ? qsTr(" Install missing tools for more formats.") : "")
                function change(mode, retry) {
                    pane.provider.manage(modelData.account, {action: "attachment-index",
                        generation: modelData.generation, mode, retry})
                }
                RowLayout {
                    Select {
                        id: indexChoice
                        objectName: "indexMode-" + indexing.modelData.account
                        Accessible.name: qsTr("Attachment search for %1").arg(indexing.label)
                        Accessible.description: indexing.help
                        model: [qsTr("Off"), qsTr("Text"), qsTr("Text and PDF"), qsTr("Text, PDF and OCR")]
                            .slice(0, Math.max(indexing.status.mode, indexing.status.max) + 1)
                        currentIndex: indexing.status.mode
                        enabled: !pane.provider.busy && !!indexing.modelData.generation
                        onActivated: index => {
                            currentIndex = Qt.binding(() => indexing.status.mode)
                            if (index !== currentIndex) indexing.change(index, false)
                        }
                        onActiveFocusChanged: if (activeFocus) pane.reveal(this)
                    }
                    Tool {
                        visible: indexing.status.failed > 0
                        text: qsTr("Retry")
                        enabled: !pane.provider.busy
                        onClicked: indexing.change(indexing.status.mode, true)
                    }
                }
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Remove tracking from links")
            help: qsTr("Links in received mail are currently shown as text.")
            SettingSwitch { Accessible.name: parent.label; enabled: false }
        }
        Divider {}
        SettingRow {
            label: qsTr("Read receipts")
            Choice { model: [qsTr("Not sent in the preview")]; enabled: false }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("App lock") }
        SettingRow {
            label: qsTr("Lock Plunder automatically")
            help: pane.policy?.error ?? ""
            Trigger {
                id: master
                objectName: "automaticLock"
                key: "enabled"
                KeyNavigation.tab: timeout.enabled ? timeout : null
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Unlock with")
            Choice {
                model: [pane.app.appLock?.needsPassword ? qsTr("Login password") : qsTr("Fingerprint or password")]
                enabled: false
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("Lock after")
            help: qsTr("Time without input in Plunder.")
            Choice {
                id: timeout
                objectName: "lockTimeout"
                KeyNavigation.tab: desktop
                enabled: pane.options.enabled
                model: [qsTr("Never"), qsTr("1 minute"), qsTr("5 minutes"), qsTr("10 minutes"),
                        qsTr("15 minutes"), qsTr("30 minutes"), qsTr("1 hour")]
                currentIndex: pane.times.indexOf(pane.options.minutes)
                onActivated: index => pane.change("minutes", pane.times[index])
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("When the desktop locks")
            Trigger {
                id: desktop
                objectName: "lockDesktop"
                key: "desktop"
                KeyNavigation.tab: sleep
            }
        }
        Divider {}
        SettingRow {
            label: qsTr("When the computer sleeps")
            Trigger { id: sleep; objectName: "lockSleep"; key: "sleep" }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("Screen sharing") }
        SettingRow {
            label: qsTr("Hide mail while sharing the screen")
            help: qsTr("Planned for a later version.")
            SettingSwitch { Accessible.name: parent.label; enabled: false }
        }
        Divider { Layout.topMargin: 13 }
        Heading { text: qsTr("Encrypted mail") }
        SettingRow {
            label: qsTr("OpenPGP and S/MIME")
            Ink { Layout.preferredWidth: 380; muted: true; text: qsTr("Planned for a later version") }
        }
    }
}
