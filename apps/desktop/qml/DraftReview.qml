import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

Sheet {
    id: sheet
    objectName: "draftReview"
    required property var app
    property var result: null
    readonly property bool valid: !!result && !app.masked && !app.connected && app.draftChecksEnabled
        && app.messageKey(result.target) + "/" + result.revision === app.selectedContent
    onValidChanged: if (!valid && visible) close()
    function present(review) {
        result = review
        if (valid) open()
    }
    onOpened: done.forceActiveFocus()
    onClosed: result = null
    contentItem: ColumnLayout {
        spacing: 12
        Ink { styleName: "heading"; text: qsTr("Draft Tools and Subject Check") }
        Ink { Layout.fillWidth: true; text: sheet.result?.subject || qsTr("No subject") }
        Ink { Layout.fillWidth: true; muted: true; text: sheet.result?.to ?? "" }
        Divider {}
        Ink {
            objectName: "subjectDecision"
            text: sheet.result?.subjectCheck === "allow" ? qsTr("Subject check passed") : qsTr("Subject required")
        }
        Ink {
            Layout.fillWidth: true
            text: sheet.result?.issues.join(" · ") || qsTr("No draft issues found")
            wrapMode: Text.Wrap
        }
        Ink {
            visible: !!sheet.result?.changed
            Layout.fillWidth: true
            text: qsTr("Suggested text")
            muted: true
        }
        ScrollView {
            visible: !!sheet.result?.changed
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(160, sheet.parent.height / 5)
            contentWidth: availableWidth
            Ink { width: parent.width; text: sheet.result?.body ?? ""; wrapMode: Text.Wrap }
        }
        RowLayout {
            Ink { Layout.fillWidth: true; text: qsTr("The saved draft is unchanged."); muted: true }
            Tool {
                id: done
                objectName: "draftReviewDone"
                text: qsTr("Done")
                primary: true
                onClicked: sheet.close()
            }
        }
    }
}
