import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: dialog
    required property var service
    property var account: ({})
    property string action: ""
    property bool stale: false
    property string error: ""
    readonly property bool sending: action === "sender"
    readonly property bool filing: action === "imap-filing"
    readonly property bool filesSent: !!account.imapFiling
    readonly property bool subjectCheck: action === "subject-check"
    readonly property bool revokeCheck: account.subjectCheck === "required"
    readonly property bool smtp: sending && account.provider === "imap" && !account.sender
    readonly property bool configuring: action === "configure"
    readonly property bool enabling: action === "enable-edits"
    readonly property bool disabling: action === "disable-edits"
    readonly property bool signing: action === "reauthorize" || enabling
    readonly property bool removing: action === "remove"
    readonly property bool busy: service?.editBusy ?? false
    width: Math.min(496, parent.width - 64)
    padding: 20
    closePolicy: busy ? Popup.NoAutoClose : Popup.CloseOnEscape

    function begin(row) {
        stale = false
        account = row
        action = ""
        error = ""
        open()
    }
    function choose(next) {
        error = ""
        action = next
        if (sending && !account.sender) sendAddress.forceActiveFocus(Qt.TabFocusReason)
        else if (configuring) {
            const policy = account.policy
            mode.currentIndex = mode.keys.indexOf(policy.mode)
            minutes.text = String(policy.minutes)
            history.currentIndex = policy.days === null ? 1 : 0
            days.text = String(policy.days ?? 90)
            bodyDays.text = String(policy.bodyDays ?? 7)
            mode.forceActiveFocus(Qt.TabFocusReason)
        } else if (signing) (client.visible ? client : credential).forceActiveFocus(Qt.TabFocusReason)
        else cancel.forceActiveFocus(Qt.TabFocusReason)
    }
    function submit() {
        if (busy || stale) return
        const data = {action, generation: account.generation}
        if (filing) {
            data.enabled = !filesSent
            if (data.enabled) data.sender = account.sender
        } else if (subjectCheck) {
            data.expectedApproval = account.subjectApproval ?? null
            data.required = !revokeCheck
            if (data.required) data.permissions = ["mail.headers", "send.cancel"]
        } else if (sending) {
            data.expectedSenders = account.identities ?? (account.sender ? [account.sender] : [])
            data.disable = !!account.sender
            data.address = sendAddress.text.trim()
            if (smtp) {
                data.host = smtpHost.text.trim()
                data.login = smtpLogin.text.trim()
                data.secret = smtpSecret.text
            }
        } else if (configuring) {
            if (!minutes.acceptableInput || !Number.isInteger(Number(minutes.text)) ||
                    (!history.currentIndex && (!days.acceptableInput || !Number.isInteger(Number(days.text))))) {
                error = qsTr("Enter 1–1,440 minutes and 1–36,500 days.")
                return
            }
            if (!bodyDays.acceptableInput || !Number.isInteger(Number(bodyDays.text))) {
                error = qsTr("Enter 0–365 days for offline messages.")
                bodyDays.forceActiveFocus(Qt.TabFocusReason)
                return
            }
            data.bodyDays = Number(bodyDays.text)
            data.mode = mode.keys[mode.currentIndex]
            data.minutes = Number(minutes.text)
            data.days = history.currentIndex === 1 ? null : Number(days.text)
        } else if (signing) {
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
        smtpSecret.clear()
        credential.clear()
    }
    onOpened: cancel.forceActiveFocus(Qt.TabFocusReason)
    onClosed: {
        if (signing && busy) service.cancel()
        credential.clear()
        client.clear()
        clearSender()
        account = ({})
        action = ""
    }
    function clearSender() {
        sendAddress.clear()
        smtpLogin.clear()
        smtpHost.clear()
        smtpSecret.clear()
    }
    Connections {
        target: dialog.service
        function onMailReady(operation, name, arg, result, failure) {
            if (!dialog.visible || operation !== "manage" || name !== dialog.account.account || arg !== dialog.action) return
            if (!failure) dialog.close()
            else if (failure === "stale") {
                dialog.stale = true
                dialog.clearSender()
                dialog.error = qsTr("This account changed. Close this dialog and select it again.")
            }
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
            text: (dialog.filing ? qsTr("Sent copies for %1") :
                   dialog.subjectCheck ? qsTr("Subject check for %1") : dialog.sending ? qsTr("Outgoing mail for %1") : dialog.configuring ? qsTr("Sync settings for %1") : dialog.removing ? qsTr("Remove %1 from this computer?") :
                   dialog.enabling ? qsTr("Allow edits for %1?") :
                   dialog.disabling ? qsTr("Make %1 read-only?") :
                   dialog.signing ? qsTr("Sign in to %1") :
                   dialog.action === "disconnect" ? qsTr("Disconnect %1?") :
                   qsTr("Manage %1")).arg(dialog.account.account ?? "")
        }
        Ink {
            Layout.fillWidth: true
            visible: !!dialog.action && !dialog.configuring
            wrapMode: Text.Wrap
            text: dialog.filing ? (dialog.filesSent ?
                      qsTr("Pending copies: %1. Unconfirmed: %2. Stopping cancels pending work and keeps existing copies on this device and the server.")
                          .arg(dialog.account.imapFiling.pending).arg(dialog.account.imapFiling.unconfirmed) :
                      qsTr("Save new mail sent from %1 to this account’s IMAP Sent folder during sync, including attachments. Enable this only if your provider doesn’t save a copy. Delayed provider copies can cause duplicates.").arg(dialog.account.sender ?? "")) :
                  dialog.subjectCheck ? (dialog.revokeCheck ?
                      qsTr("Stop checking subjects? Queued and scheduled messages will stay in Pending until you review them.") :
                      qsTr("Allow Plunder’s bundled Subject check to read the subject and stop sending if it’s blank. If the check can’t run, the message stays in Pending for review.")) :
                  dialog.sending ? (dialog.account.sender ? qsTr("Disable sending from %1?").arg(dialog.account.sender) :
                      qsTr("Enter the address you send from. Send delivers real mail after the Undo countdown.")) :
                  dialog.removing && dialog.account.drafts > 0 ? qsTr("Delete or copy your local drafts before removing this account.") :
                  dialog.removing ? qsTr("Downloaded mail, local settings and credentials for this account will be deleted. Mail on the server won’t change.") :
                  dialog.disabling ? qsTr("This stops edits in Plunder. To revoke provider access, change your provider settings.") :
                  dialog.enabling ? (dialog.account.provider === "gmail" ?
                      qsTr("Sign in to change read status, stars and labels, archive mail or move it to Trash. Google’s modify permission also allows sending. Sending requires separate setup.") :
                      qsTr("Sign in to change read status and stars, and move messages to Archive or Trash where supported.")) :
                  dialog.signing ? qsTr("Sign in to the same account to resume syncing in read-only mode.") :
                  qsTr("This removes the saved credential and stops sync. You can still read downloaded mail.")
        }
        ColumnLayout {
            visible: !dialog.action
            spacing: dialog.parent.height < 540 ? 4 : 8
            Tool {
                objectName: "syncSettings"
                Layout.fillWidth: true
                text: qsTr("Sync settings…")
                onClicked: dialog.choose("configure")
            }
            Tool {
                objectName: "outgoingSettings"
                visible: !!dialog.account.sendSetup && !!dialog.account.writable
                Layout.fillWidth: true
                text: dialog.account.sender ? qsTr("Disable sending…") : qsTr("Set up sending…")
                onClicked: dialog.choose("sender")
            }
            Tool {
                objectName: "sentCopySettings"
                visible: dialog.account.provider === "imap" && (dialog.filesSent || (!!dialog.account.sendSetup && !!dialog.account.sender && !!dialog.account.writable))
                Layout.fillWidth: true
                text: dialog.filesSent ? qsTr("Manage IMAP Sent copies…") : qsTr("Save IMAP Sent copies…")
                onClicked: dialog.choose("imap-filing")
            }
            Tool {
                objectName: "subjectCheckSettings"
                visible: !!dialog.account.sendSetup && !!dialog.account.writable
                Layout.fillWidth: true
                text: dialog.revokeCheck ? qsTr("Disable subject check…") :
                      dialog.account.subjectCheck === "review" ? qsTr("Review subject check…") : qsTr("Require a subject check…")
                onClicked: dialog.choose("subject-check")
            }
            Tool {
                objectName: "reauthorizeAccount"
                Layout.fillWidth: true
                text: qsTr("Sign in again…")
                onClicked: dialog.choose("reauthorize")
            }
            Tool {
                objectName: "editAccess"
                Layout.fillWidth: true
                text: dialog.account.writable ? qsTr("Make read-only…") : qsTr("Allow mailbox edits…")
                onClicked: dialog.choose(dialog.account.writable ? "disable-edits" : "enable-edits")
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
            visible: dialog.sending && !dialog.account.sender
            enabled: !dialog.busy && !dialog.stale
            Field {
                id: sendAddress
                objectName: "senderAddress"
                Layout.fillWidth: true
                placeholderText: dialog.account.provider === "jmap" ? qsTr("From addresses, separated by commas") : qsTr("From email address")
                Accessible.name: placeholderText
            }
            Field {
                id: smtpHost
                objectName: "smtpHost"
                visible: dialog.smtp
                Layout.fillWidth: true
                placeholderText: qsTr("SMTP server (TLS, port 465)")
                Accessible.name: placeholderText
            }
            Field {
                id: smtpLogin
                objectName: "smtpLogin"
                visible: dialog.smtp
                Layout.fillWidth: true
                placeholderText: qsTr("SMTP username")
                Accessible.name: placeholderText
            }
            Field {
                id: smtpSecret
                objectName: "smtpSecret"
                visible: dialog.smtp
                Layout.fillWidth: true
                placeholderText: qsTr("SMTP app password")
                Accessible.name: placeholderText
                echoMode: TextInput.Password
                inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
            }
        }
        GridLayout {
            visible: dialog.configuring
            enabled: !dialog.busy
            columns: 2
            columnSpacing: 12
            rowSpacing: 8
            Ink { text: qsTr("Check for mail") }
            Select {
                id: mode
                objectName: "syncMode"
                readonly property var keys: ["manual", "poll", "realtime"]
                model: [qsTr("Manually"), qsTr("On a schedule"), qsTr("Real time (polling fallback)")]
                Accessible.name: qsTr("Check for mail")
                Layout.fillWidth: true
            }
            Ink { text: qsTr("Interval (minutes)") }
            Field {
                id: minutes
                enabled: mode.currentIndex !== 0
                Accessible.name: qsTr("Interval in minutes")
                validator: IntValidator { bottom: 1; top: 1440; locale: "C" }
                maximumLength: 4
                Layout.fillWidth: true
            }
            Ink { text: qsTr("Sync mail") }
            Select {
                id: history
                objectName: "syncHistory"
                model: [qsTr("Recent days"), qsTr("All time")]
                Accessible.name: qsTr("Sync mail")
                Layout.fillWidth: true
            }
            Ink { text: qsTr("Days"); visible: days.visible }
            Field {
                id: days
                objectName: "syncDays"
                visible: history.currentIndex === 0
                Accessible.name: qsTr("Days")
                validator: IntValidator { bottom: 1; top: 36500; locale: "C" }
                maximumLength: 5
                Layout.fillWidth: true
            }
            Ink { text: qsTr("Keep offline (days)") }
            Field {
                id: bodyDays
                objectName: "syncBodyDays"
                Accessible.name: qsTr("Days to keep new inbox messages offline")
                validator: IntValidator { bottom: 0; top: 365; locale: "C" }
                maximumLength: 3
                Layout.fillWidth: true
            }
            Ink {
                Layout.columnSpan: 2
                Layout.fillWidth: true
                styleName: "small"
                muted: true
                wrapMode: Text.Wrap
                text: qsTr("Days count from receipt. Archiving or deleting a message clears its offline copy. Enter 0 for on-demand only.")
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
                text: dialog.stale ? qsTr("Close") : qsTr("Cancel")
                onEnabledChanged: if (enabled && dialog.stale && dialog.visible) forceActiveFocus(Qt.TabFocusReason)
                framed: true
                enabled: !dialog.busy || dialog.signing
                onClicked: dialog.close()
            }
            Tool {
                objectName: "confirmManage"
                visible: !!dialog.action
                text: dialog.busy ? qsTr("Working…") : dialog.removing ? qsTr("Remove account") :
                      dialog.disabling ? qsTr("Make read-only") : dialog.enabling ? qsTr("Sign in and allow edits") :
                      dialog.filing ? (dialog.filesSent ? qsTr("Stop saving copies") : qsTr("Save copies")) :
                      dialog.subjectCheck ? (dialog.revokeCheck ? qsTr("Disable check") : qsTr("Allow and require check")) :
                      dialog.sending ? (dialog.account.sender ? qsTr("Disable sending") : qsTr("Enable sending")) :
                      dialog.configuring ? qsTr("Save") : dialog.signing ? qsTr("Sign in") : qsTr("Disconnect")
                enabled: !dialog.busy && !dialog.stale && !(dialog.removing && dialog.account.drafts > 0)
                framed: true
                ink: dialog.removing ? theme.colors["status-danger"] : theme.colors["accent-text"]
                onClicked: dialog.submit()
            }
        }
    }
}
