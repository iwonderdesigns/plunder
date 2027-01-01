import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import "controls"

Sheet {
    id: sheet
    objectName: "webDavSheet"
    required property var mailbox
    signal finished(string message, bool failed)
    property var file: null
    property string target: ""
    property string operation: ""
    readonly property bool reviewing: !!target
    closePolicy: operation ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside
    function begin(item) {
        file = item
        open()
        folder.forceActiveFocus(Qt.TabFocusReason)
    }
    function submit() {
        if (!file || mailbox.app.locked || operation || mailbox.service.busy) return
        const options = {id: mailbox.openedId, generation: mailbox.openedGeneration,
                         part: file.part, folder: folder.text.trim()}
        if (reviewing) {
            options.approvedTarget = target
            options.username = user.text.trim()
            options.password = password.text
        }
        operation = reviewing ? "upload-part" : "review-upload"
        if (!mailbox.service.transferPart(mailbox.openedAccount, options, reviewing)) {
            operation = ""
            feedback.post(qsTr("Account busy. Try again."), true)
        } else password.clear()
    }
    onClosed: {
        file = null
        target = operation = ""
        folder.clear()
        user.clear()
        password.clear()
        feedback.reset()
    }
    Connections {
        target: sheet.mailbox.app
        function onLockedChanged() { if (sheet.mailbox.app.locked) sheet.close() }
    }
    Connections {
        target: sheet.mailbox.service
        function onMailReady(action, name, arg, result, error) {
            if (!sheet.visible || action !== sheet.operation || name !== sheet.mailbox.openedAccount ||
                    arg !== sheet.mailbox.openedId) return
            sheet.operation = ""
            if (action === "review-upload") {
                if (error || !result.target) {
                    feedback.post(qsTr("Enter an HTTPS folder without credentials or query parameters."), true)
                    return
                }
                sheet.target = result.target
                user.forceActiveFocus(Qt.TabFocusReason)
            } else {
                const failed = !!error || !result.uploaded
                sheet.close()
                sheet.finished(failed ? qsTr("Upload unconfirmed. Check the destination before retrying.") :
                    qsTr("Attachment uploaded"), failed)
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: 10
        Ink { styleName: "heading"; text: qsTr("Upload to WebDAV") }
        Ink { Layout.fillWidth: true; text: sheet.file?.name ?? ""; elide: Text.ElideMiddle }
        Field {
            id: folder
            objectName: "webDavFolder"
            Layout.fillWidth: true
            visible: !sheet.reviewing
            enabled: !sheet.operation
            Accessible.name: qsTr("WebDAV folder URL")
            placeholderText: "https://cloud.example.com/files/"
            onAccepted: if (confirm.enabled) sheet.submit()
        }
        Ink {
            Layout.fillWidth: true
            visible: sheet.reviewing
            text: sheet.target
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 4
            elide: Text.ElideRight
        }
        Ink {
            Layout.fillWidth: true
            text: sheet.reviewing ? qsTr("Allow this file to be downloaded and uploaded once. Use an app password. Plunder won’t save it.") :
                qsTr("Enter your WebDAV folder. Review the destination before sending the file.")
            muted: true
            wrapMode: Text.Wrap
        }
        Field {
            id: user
            objectName: "webDavUser"
            Layout.fillWidth: true
            visible: sheet.reviewing
            enabled: !sheet.operation
            placeholderText: qsTr("Username")
            Accessible.name: placeholderText
        }
        Field {
            id: password
            objectName: "webDavPassword"
            Layout.fillWidth: true
            visible: sheet.reviewing
            enabled: !sheet.operation
            echoMode: TextInput.Password
            placeholderText: qsTr("App password")
            Accessible.name: placeholderText
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            Tool { text: qsTr("Cancel"); enabled: !sheet.operation; onClicked: sheet.close() }
            Tool {
                id: confirm
                objectName: "webDavConfirm"
                primary: true
                text: sheet.operation === "upload-part" ? qsTr("Uploading…") : sheet.reviewing ? qsTr("Upload once") : qsTr("Review")
                enabled: !sheet.operation && !!sheet.mailbox.service && !sheet.mailbox.service.busy &&
                    (sheet.reviewing ? !!user.text.trim() && !!password.text : !!folder.text.trim())
                onClicked: sheet.submit()
            }
        }
    }
    FeedbackToast {
        id: feedback
        parent: sheet.contentItem.parent
        undoName: "dismissUploadFeedback"
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: 52
        width: Math.min(implicitWidth, parent.width - 16)
    }
}
