import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import "controls"

Sheet {
    id: sheet
    required property var mailbox
    property var row: null
    property var info: null
    property var proposal: null
    property string operation: ""
    signal finished(string message, bool failed)
    closePolicy: operation === "apply-review" ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside
    width: Math.min(600, parent.width - 32)
    function begin() {
        if (!mailbox.current || mailbox.app.locked) return
        row = mailbox.current
        open()
        request("review-info")
    }
    function request(action) {
        const args = {action, id: row.id, generation: row.generation, revision: row.revision}
        if (info) {
            args.artifact = info.artifact
            args.permissions = [{kind: "draft.read"}]
            if (file.currentIndex > 0) {
                args.fileToken = info.files[file.currentIndex - 1].token
                args.permissions.push({kind: "attachments.read"})
            }
            if (proposal) {
                args.review = proposal.review
                args.permissions.push({kind: "draft.write", action: "expand-template"})
            }
        }
        operation = action
        if (!mailbox.service.draft(row.account, args)) {
            close()
            finished(qsTr("Mailbox busy. Try reviewing again."), true)
        }
    }
    onClosed: {
        operation = ""
        row = info = proposal = null
        file.currentIndex = 0
    }
    Connections {
        target: sheet.mailbox.app
        function onLockedChanged() { if (sheet.mailbox.app.locked) sheet.close() }
    }
    Connections {
        target: sheet.mailbox.service
        function onMailReady(action, name, arg, result, error) {
            if (!sheet.visible || action !== "draft" || !sheet.operation ||
                arg !== sheet.operation || name !== sheet.row?.account) return
            sheet.operation = ""
            if (error) {
                sheet.close()
                sheet.finished(qsTr("Couldn’t review this draft. Choose a saved plain text draft and an optional text file up to 32 KB."), true)
            } else if (arg === "review-info") {
                sheet.info = result
                file.currentIndex = 0
            } else if (arg === "review-draft") {
                sheet.proposal = result
            } else {
                sheet.close()
                sheet.finished(qsTr("Draft changes saved"), false)
                sheet.mailbox.refreshDue = true
                Qt.callLater(sheet.mailbox.ensure)
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: 12
        Ink { styleName: "heading"; text: qsTr("Draft Tools") }
        Ink { Layout.fillWidth: true; text: sheet.row?.subject || qsTr("No subject") }
        Ink {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            muted: true
            text: !sheet.proposal ? qsTr("Allow Draft Tools to read the To field, subject, body and selected file for this review. Nothing will be sent.")
                : sheet.proposal.issues.length ? sheet.proposal.issues.join("\n")
                : sheet.proposal.changed ? qsTr("Save this text in place of the draft body?") : qsTr("No changes suggested.")
        }
        Select {
            id: file
            Layout.fillWidth: true
            visible: !sheet.proposal && model.length > 1
            enabled: !sheet.operation
            Accessible.name: qsTr("Text attachment to share")
            model: [qsTr("Don’t share an attachment")].concat((sheet.info?.files ?? []).map(f => f.name))
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(300, sheet.parent.height * 0.35)
            visible: !!sheet.proposal
            clip: true
            contentWidth: availableWidth
            Ink {
                width: parent.width
                text: sheet.proposal?.body ?? ""
                wrapMode: Text.Wrap
                elide: Text.ElideNone
            }
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            Tool { text: qsTr("Close"); enabled: sheet.operation !== "apply-review"; framed: true; onClicked: sheet.close() }
            Tool {
                objectName: "draftReviewConfirm"
                primary: true
                enabled: !!sheet.info && !sheet.operation && (!sheet.proposal ||
                    (sheet.proposal.changed && !sheet.proposal.issues.length))
                text: sheet.proposal ? qsTr("Save changes") : qsTr("Allow and preview")
                onClicked: sheet.request(sheet.proposal ? "apply-review" : "review-draft")
            }
        }
    }
}
