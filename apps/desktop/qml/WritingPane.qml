import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

ScrollView {
    id: pane
    required property var service
    required property bool signatures
    property var row: null
    property string feedback: ""
    property bool saving: false
    readonly property var formats: ["rich", "markdown", "plain"]
    readonly property var delays: [5,10,20,30]
    clip: true
    contentWidth: availableWidth
    function select(index) {
        row = service?.accounts[index] ?? null
        const prefs = row?.writing
        from.currentIndex = Math.max(0, (row?.identities ?? []).indexOf(prefs?.defaultFrom))
        format.currentIndex = formats.indexOf(prefs?.format ?? "plain")
        delay.currentIndex = delays.indexOf(prefs?.undo ?? 10)
        afterSend.load(prefs?.afterSend)
        warning.checked = prefs?.warn ?? true
        signature.text = signatures ? prefs?.signature ?? "" : prefs?.template ?? ""
        feedback = ""
    }
    function reset() {
        if (!visible) { row = null; signature.clear(); return }
        account.currentIndex = 0
        select(0)
        account.forceActiveFocus(Qt.TabFocusReason)
    }
    onVisibleChanged: reset()
    onSignaturesChanged: if (visible) select(account.currentIndex)
    Connections {
        target: pane.service
        function onMailReady(action, name, arg, result, failure) {
            if (action !== "manage" || arg !== "writing" || !pane.saving) return
            pane.saving = false
            pane.feedback = failure ? qsTr("Couldn’t save. Check the account and reopen Preferences.") : qsTr("Saved")
        }
        function onAccountsLoaded() {
            if (!pane.visible) return
            const i = pane.service.accounts.findIndex(a => a.account === pane.row?.account)
            if (i < 0) pane.reset()
            else if (pane.feedback === qsTr("Saved")) {
                account.currentIndex = i
                pane.select(i)
                pane.feedback = qsTr("Saved")
            }
        }
    }
    ColumnLayout {
        x: 24
        width: pane.availableWidth - 48
        spacing: 8
        enabled: !pane.saving
        SettingRow {
            label: qsTr("Account")
            Select {
                id: account
                objectName: "writingAccount"
                model: pane.service?.accounts ?? []
                textRole: "account"
                Accessible.name: parent.label
                onActivated: index => pane.select(index)
            }
        }
        Divider {}
        Ink { styleName: "heading"; text: pane.signatures ? qsTr("New message signature") : qsTr("Writing") }
        SettingRow {
            visible: !pane.signatures && from.count > 1
            label: qsTr("Default From address")
            Select {
                id: from
                objectName: "writingFrom"
                Layout.preferredWidth: Math.min(380, pane.availableWidth - 48)
                model: pane.row?.identities ?? []
                Accessible.name: parent.label
            }
        }
        SettingRow {
            visible: !pane.signatures
            label: qsTr("Default format")
            Select {
                id: format
                objectName: "writingFormat"
                model: [qsTr("Rich text"),qsTr("Markdown"),qsTr("Plain text")]
                Accessible.name: parent.label
            }
        }
        SettingRow {
            visible: !pane.signatures
            label: qsTr("Undo send")
            help: qsTr("Applies when sending is enabled.")
            Select {
                id: delay
                objectName: "writingDelay"
                model: pane.delays.map(n => qsTr("%1 seconds").arg(n))
                Accessible.name: parent.label
            }
        }
        SettingRow {
            visible: !pane.signatures
            label: qsTr("After sending")
            help: qsTr("Apply a local action when the confirmed message appears in Sent.")
            AfterSendSelect { id: afterSend; objectName: "writingAfterSend" }
        }
        SettingRow {
            visible: !pane.signatures
            label: qsTr("Warn about missing attachments")
            SettingSwitch { id: warning; Accessible.name: parent.label }
        }
        Ink {
            text: pane.signatures ? qsTr("Plunder adds this text to new messages. Leave blank for no signature.") :
                qsTr("Message template · Insert at the cursor with {{recipient}}, {{subject}} or {{account}}.")
            muted: true
            Layout.fillWidth: true
            wrapMode: Text.Wrap
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.preferredHeight: pane.signatures ? 160 : 100
            TextArea {
                id: signature
                objectName: pane.signatures ? "signatureText" : "templateText"
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.Wrap
                padding: 12
                color: theme.colors["text-primary"]
                Accessible.name: pane.signatures ? qsTr("Signature") : qsTr("Message template")
                background: Rectangle {
                    color: "transparent"
                    border.color: theme.colors[signature.activeFocus ? "focus" : "control-border"]
                    radius: theme.assets.sizes["radius-md"]
                }
            }
        }
        RowLayout {
            Ink { Layout.fillWidth: true; text: pane.feedback; wrapMode: Text.Wrap }
            Tool {
                objectName: "saveWriting"
                primary: true
                text: qsTr("Save")
                enabled: !!pane.row && !pane.service?.busy
                onClicked: {
                    const settings = {action: "writing", generation: pane.row.generation, revision: pane.row.writing?.revision ?? 0}
                    if (pane.signatures) settings.signature = signature.text
                    else {
                        settings.defaultFrom = from.currentIndex > 0 ? from.currentText : null
                        settings.template = signature.text
                        settings.format = pane.formats[format.currentIndex]
                        settings.undo = pane.delays[delay.currentIndex]
                        settings.warn = warning.checked
                        settings.afterSend = afterSend.choice
                    }
                    pane.saving = true
                    pane.service.manage(pane.row.account, settings)
                }
            }
        }
    }
}
