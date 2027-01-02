import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: setup
    required property var service
    property string provider: ""
    property string problem: ""
    readonly property bool manual: provider !== ""
    readonly property bool gmail: provider === "gmail"
    readonly property bool imap: provider === "imap"
    readonly property bool busy: service?.editBusy ?? false
    width: Math.min(900, parent.width)
    height: Math.min(680, parent.height)
    padding: 0
    closePolicy: Popup.CloseOnEscape
    background: Rectangle { color: theme.colors["surface-window"] }

    function revealFocus() {
        if (!visible) return
        const limit = Math.max(0, scroll.contentHeight - scroll.availableHeight)
        const view = scroll.contentItem
        if (secret.activeFocus || problem) view.contentY = limit
        else {
            const input = [nickname, client, host, port, username, email].find(item => item.activeFocus)
            if (!input) return
            const top = input.mapToItem(form, 0, 0).y + form.y
            view.contentY = Math.max(0, Math.min(limit, top - 32,
                Math.max(view.contentY, top + input.height + 8 - scroll.availableHeight)))
        }
    }
    onHeightChanged: Qt.callLater(revealFocus)
    onProblemChanged: Qt.callLater(revealFocus)
    function choose(kind) {
        provider = kind
        problem = ""
        scroll.contentItem.contentY = 0
        username.text = email.text.trim()
        const suggested = email.text.split("@")[0].replace(/[^A-Za-z0-9-]/g, "").slice(0, 40)
        nickname.text = suggested
        nickname.forceActiveFocus(Qt.TabFocusReason)
        nickname.selectAll()
    }
    function back() {
        secret.clear()
        if (!manual || busy) { close(); return }
        provider = ""
        problem = ""
        host.clear()
        client.clear()
        port.text = "993"
        email.forceActiveFocus(Qt.TabFocusReason)
    }
    function advance() {
        if (busy) return
        if (!manual) {
            if (/@(gmail|googlemail)\.com$/i.test(email.text.trim())) choose("gmail")
            else problem = qsTr("Choose your provider below. Ask your mail administrator if you’re unsure.")
            return
        }
        const name = nickname.text.trim()
        if (!/^[A-Za-z0-9-]{1,40}$/.test(name) || service.accounts.some(a => a.account === name)) {
            problem = qsTr("Use a unique name with 1–40 letters, numbers or hyphens.")
            nickname.forceActiveFocus()
            return
        }
        if (!gmail && !/^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$/.test(host.text.trim())) {
            problem = qsTr("Enter a server name without a URL or port.")
            host.forceActiveFocus()
            return
        }
        if (imap && (!port.acceptableInput || !username.text.trim())) {
            problem = qsTr("Enter your username and a port from 1 to 65535.")
            return
        }
        if (gmail && !client.text.trim()) {
            problem = qsTr("Enter the desktop OAuth client ID.")
            client.forceActiveFocus()
            return
        }
        if (!secret.text) {
            problem = qsTr("Enter the requested credential to sign in.")
            secret.forceActiveFocus()
            return
        }
        const data = {provider: provider, access: access.currentIndex === 0 ? "edit" : "read-only"}
        if (gmail) {
            data.client_id = client.text.trim()
            data.client_secret = secret.text
            if (email.text.trim()) data.email = email.text.trim()
        } else {
            data.host = host.text.trim()
            data.secret = secret.text
            if (imap) {
                data.user = username.text.trim()
                data.port = Number(port.text)
            }
        }
        problem = ""
        service.add(name, data)
        secret.clear()
    }

    onOpened: { access.currentIndex = 0; email.forceActiveFocus(Qt.TabFocusReason) }
    onClosed: {
        service?.cancel()
        for (const input of [email, nickname, host, username, client, secret]) input.clear()
        port.text = "993"
        problem = ""
        provider = ""
    }
    Connections {
        target: setup.service
        function onAdded() { if (setup.visible) setup.close() }
        function onChanged() {
            if (!setup.visible || !setup.service.error) return
            switch (setup.service.error) {
            case "storage": setup.problem = qsTr("Unlock your system credential store and try again."); break
            case "profile": setup.problem = qsTr("Use a persistent profile with the system credential store to add accounts."); break
            case "busy": setup.problem = qsTr("Another account operation is running. Try again shortly."); break
            case "offline": setup.problem = qsTr("Couldn’t connect. Check your server and network, then try again."); break
            case "authorization": setup.problem = qsTr("Sign-in failed. Check the account and credentials, then try again."); break
            default: setup.problem = qsTr("Couldn’t add this account. Check the name and provider settings.")
            }
            secret.forceActiveFocus(Qt.TabFocusReason)
        }
    }
    component LabelText: Ink { Layout.fillWidth: true; styleName: "ui-strong" }
    component Input: Field {
        Layout.fillWidth: true
        Layout.bottomMargin: 8
        onActiveFocusChanged: if (activeFocus) Qt.callLater(setup.revealFocus)
        onAccepted: setup.advance()
    }
    contentItem: ColumnLayout {
        spacing: 0
        Ink {
            Layout.preferredHeight: 56
            Layout.alignment: Qt.AlignRight
            Layout.rightMargin: 16
            muted: true
            text: setup.manual ? qsTr("Step 2 of 2") : qsTr("Step 1 of 2")
        }
        ScrollView {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            contentHeight: form.implicitHeight + 24
            onAvailableHeightChanged: Qt.callLater(setup.revealFocus)
            ColumnLayout {
                id: form
                width: Math.min(520, scroll.availableWidth - 48)
                x: (scroll.availableWidth - width) / 2
                y: Math.max(8, (scroll.availableHeight - implicitHeight) / 2)
                spacing: 6
                enabled: !setup.busy
                Ink {
                    Layout.fillWidth: true
                    styleName: "title"
                    text: !setup.manual ? qsTr("Add your email address") :
                          setup.gmail ? qsTr("Sign in to Gmail") :
                          setup.imap ? qsTr("Enter IMAP settings") : qsTr("Enter JMAP settings")
                }
                Ink {
                    Layout.fillWidth: true
                    Layout.bottomMargin: 14
                    muted: true
                    wrapMode: Text.Wrap
                    text: !setup.manual ? qsTr("Choose your provider and mailbox access on the next step.") :
                          setup.gmail ? qsTr("Use your desktop registration for the Gmail API. Your browser will open for sign-in.") :
                          qsTr("Use your provider’s server settings. Plunder saves your sign-in details in its encrypted database.")
                }
                LabelText { visible: !setup.manual; text: qsTr("Email address") }
                Input {
                    id: email
                    objectName: "setupEmail"
                    KeyNavigation.tab: google
                    visible: !setup.manual
                    Accessible.name: qsTr("Email address")
                    inputMethodHints: Qt.ImhEmailCharactersOnly
                }
                Ink { visible: !setup.manual; muted: true; text: qsTr("Or choose a provider") }
                RowLayout {
                    visible: !setup.manual
                    spacing: 8
                    Tool { id: google; KeyNavigation.tab: imapButton; objectName: "chooseGmail"; framed: true; glyph: "mail"; glyphSize: 18; text: qsTr("Gmail"); onClicked: setup.choose("gmail") }
                    Tool { id: imapButton; KeyNavigation.tab: jmapButton; objectName: "chooseImap"; framed: true; glyph: "server"; glyphSize: 18; text: qsTr("IMAP"); onClicked: setup.choose("imap") }
                    Tool { id: jmapButton; KeyNavigation.tab: backButton; objectName: "chooseJmap"; framed: true; glyph: "server"; glyphSize: 18; text: qsTr("JMAP"); onClicked: setup.choose("jmap") }
                }
                LabelText { visible: setup.manual; text: qsTr("Account name") }
                Input { id: nickname; objectName: "setupAlias"; visible: setup.manual; Accessible.name: qsTr("Account name"); maximumLength: 40 }
                LabelText { visible: setup.gmail; text: qsTr("Desktop OAuth client ID") }
                Input { id: client; objectName: "setupClient"; visible: setup.gmail; Accessible.name: qsTr("Desktop OAuth client ID") }
                RowLayout {
                    visible: setup.manual && !setup.gmail
                    spacing: 12
                    ColumnLayout {
                        spacing: 6
                        LabelText { text: setup.imap ? qsTr("Incoming server (IMAP over TLS)") : qsTr("JMAP server (HTTPS)") }
                        Input { id: host; objectName: "setupHost"; Accessible.name: qsTr("Server name") }
                    }
                    ColumnLayout {
                        visible: setup.imap
                        Layout.maximumWidth: 100
                        spacing: 6
                        LabelText { text: qsTr("Port") }
                        Input { id: port; objectName: "setupPort"; Accessible.name: qsTr("Port"); text: "993"; validator: IntValidator { bottom: 1; top: 65535 } }
                    }
                }
                LabelText { visible: setup.imap; text: qsTr("Username") }
                Input { id: username; objectName: "setupUser"; visible: setup.imap; Accessible.name: qsTr("Username") }
                RowLayout {
                    visible: setup.manual
                    Layout.fillWidth: true
                    spacing: 12
                    LabelText { text: qsTr("Mailbox access") }
                    Select {
                        id: access
                        objectName: "setupAccess"
                        Layout.fillWidth: true
                        model: [qsTr("Read and edit"), qsTr("Read-only")]
                        Accessible.name: qsTr("Mailbox access")
                        onActiveFocusChanged: if (activeFocus) scroll.contentItem.contentY = Math.max(0, scroll.contentHeight - scroll.availableHeight)
                    }
                }
                Ink {
                    visible: setup.manual
                    Layout.fillWidth: true
                    muted: true
                    wrapMode: Text.Wrap
                    text: access.currentIndex === 1 ? qsTr("Plunder won’t change mail on the server.") :
                          setup.gmail ? qsTr("Google’s modify permission allows mailbox changes and sending. Sending requires separate setup.") :
                          qsTr("Allow read status, stars and moves to Archive or Trash where supported.")
                }
                LabelText {
                    id: credentialLabel
                    visible: setup.manual
                    text: setup.gmail ? qsTr("OAuth client secret") : setup.imap ? qsTr("App password") : qsTr("Access token")
                }
                Input {
                    id: secret
                    objectName: "setupSecret"
                    visible: setup.manual
                    Accessible.name: credentialLabel.text
                    KeyNavigation.tab: backButton
                    echoMode: TextInput.Password
                    inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                }
                RowLayout {
                    visible: setup.problem !== ""
                    Glyph { name: "triangle-alert"; ink: theme.colors["status-danger"]; size: 18 }
                    Ink {
                        objectName: "setupProblem"
                        Layout.fillWidth: true
                        color: theme.colors["status-danger"]
                        wrapMode: Text.Wrap
                        text: setup.problem
                    }
                }
            }
        }
        Divider {}
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 71
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            spacing: 8
            Ink { Layout.fillWidth: true; muted: true; text: setup.busy ? qsTr("Signing in…") : "" }
            Tool { id: backButton; KeyNavigation.tab: nextButton; KeyNavigation.backtab: setup.manual ? secret : jmapButton; objectName: "setupBack"; framed: true; text: setup.manual && !setup.busy ? qsTr("Back") : qsTr("Cancel"); onClicked: setup.back() }
            Tool { id: nextButton; KeyNavigation.tab: setup.manual ? nickname : email; objectName: "setupNext"; primary: true; enabled: !setup.busy; text: setup.manual ? (access.currentIndex === 0 ? qsTr("Sign in and allow edits") : qsTr("Sign in read-only")) : qsTr("Continue"); onClicked: setup.advance() }
        }
    }
}
