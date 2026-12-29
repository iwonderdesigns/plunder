import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: dialog
    required property var service
    property var account: ({})
    property string action: ""
    property string error: ""
    readonly property bool signing: action === "reauthorize"
    readonly property bool removing: action === "remove"
    readonly property bool busy: service?.busy ?? false
    width: Math.min(496, parent.width - 64)
    padding: 20
    closePolicy: busy ? Popup.NoAutoClose : Popup.CloseOnEscape

    function begin(row) {
        account = row
        action = ""
        error = ""
        open()
    }
    function choose(next) {
        error = ""
        action = next
        if (signing) (client.visible ? client : credential).forceActiveFocus(Qt.TabFocusReason)
        else cancel.forceActiveFocus(Qt.TabFocusReason)
    }
    function submit() {
        if (busy) return
        const data = {action, generation: account.generation}
        if (signing) {
            if (!credential.text || (client.visible && !client.text.trim())) {
                error = qsTr("Enter the requested credentials.")
                return
            }
            if (client.visible) {
                data.client_id = client.text.trim()
                data.client_secret = credential.text
            } else data.secret = credential.text
        }
        error = ""
        service.manage(account.account, data)
        credential.clear()
    }
    onOpened: cancel.forceActiveFocus(Qt.TabFocusReason)
    onClosed: {
        if (signing && busy) service.cancel()
        credential.clear()
        client.clear()
        account = ({})
        action = ""
    }
    Connections {
        target: dialog.service
        function onMailReady(operation, name, arg, result, failure) {
            if (!dialog.visible || operation !== "manage" || name !== dialog.account.account) return
            if (!failure) dialog.close()
            else if (failure === "stale") dialog.error = qsTr("This account changed. Close this dialog and select it again.")
            else if (failure === "authorization") dialog.error = qsTr("Sign in with the original account. Your downloaded mail is still here.")
            else dialog.error = qsTr("Couldn’t update the account. Check your connection and credential store.")
        }
    }
    contentItem: ColumnLayout {
        spacing: 14
        Ink {
            Layout.fillWidth: true
            styleName: "heading"
            wrapMode: Text.Wrap
            text: (dialog.removing ? qsTr("Remove %1 from this computer?") :
                   dialog.signing ? qsTr("Sign in to %1") :
                   dialog.action === "disconnect" ? qsTr("Disconnect %1?") :
                   qsTr("Manage %1")).arg(dialog.account.account ?? "")
        }
        Ink {
            Layout.fillWidth: true
            visible: !!dialog.action
            wrapMode: Text.Wrap
            text: dialog.removing ? qsTr("Downloaded mail, local settings and credentials for this account will be deleted. Mail on the server won’t change.") :
                  dialog.signing ? qsTr("Use the same account to resume syncing your downloaded mail.") :
                  qsTr("This removes the saved credential and stops sync. You can still read downloaded mail.")
        }
        ColumnLayout {
            visible: !dialog.action
            spacing: 8
            Tool {
                objectName: "reauthorizeAccount"
                Layout.fillWidth: true
                text: qsTr("Sign in again…")
                onClicked: dialog.choose("reauthorize")
            }
            Tool {
                objectName: "disconnectAccount"
                Layout.fillWidth: true
                visible: dialog.account.status !== "disconnected"
                text: qsTr("Disconnect…")
                onClicked: dialog.choose("disconnect")
            }
            Tool {
                objectName: "removeLiveAccount"
                Layout.fillWidth: true
                text: qsTr("Remove account…")
                ink: theme.colors["status-danger"]
                onClicked: dialog.choose("remove")
            }
        }
        ColumnLayout {
            visible: dialog.signing
            enabled: !dialog.busy
            spacing: 6
            Ink { visible: client.visible; text: qsTr("Desktop OAuth client ID"); styleName: "ui-strong" }
            Field {
                id: client
                Layout.fillWidth: true
                visible: dialog.account.provider === "gmail"
                Accessible.name: qsTr("Desktop OAuth client ID")
            }
            Ink {
                id: label
                text: client.visible ? qsTr("OAuth client secret") : dialog.account.provider === "imap" ? qsTr("App password") : qsTr("Access token")
                styleName: "ui-strong"
            }
            Field {
                id: credential
                objectName: "reauthorizeSecret"
                Layout.fillWidth: true
                Accessible.name: label.text
                echoMode: TextInput.Password
                inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                onAccepted: dialog.submit()
            }
        }
        Ink {
            Layout.fillWidth: true
            visible: !!text
            text: dialog.error
            wrapMode: Text.Wrap
            color: theme.colors["status-danger"]
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            spacing: 8
            Tool {
                id: cancel
                objectName: "cancelManage"
                text: qsTr("Cancel")
                framed: true
                enabled: !dialog.busy || dialog.signing
                onClicked: dialog.close()
            }
            Tool {
                objectName: "confirmManage"
                visible: !!dialog.action
                text: dialog.busy ? qsTr("Working…") : dialog.removing ? qsTr("Remove account") :
                      dialog.signing ? qsTr("Sign in") : qsTr("Disconnect")
                enabled: !dialog.busy
                framed: true
                ink: dialog.removing ? theme.colors["status-danger"] : theme.colors["accent-text"]
                onClicked: dialog.submit()
            }
        }
    }
}
