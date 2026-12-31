import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "controls"

FocusScope {
    id: reader
    required property var app
    readonly property var mail: app.current ?? ({})
    readonly property bool draft: mail.folder === "drafts"
    readonly property string sender: mail.sender ?? ""
    readonly property string replyName: /^the\s/i.test(sender) ? sender : sender.split(" ")[0]
    // Archived and trashed mail keeps its original role.
    readonly property string role: mail.origin ?? mail.folder ?? ""
    readonly property bool outgoing: role === "drafts" || role === "sent"
    readonly property bool selecting: app.sampleSelection.active
    readonly property bool popupOpen: actions.popupOpen || summaryActions.popupOpen || toolbar.popupOpen || preview.visible || reminder.visible
    readonly property string cover: "data:image/svg+xml," + encodeURIComponent(theme.assets.cover)
    property bool showAddress: false
    readonly property string displayedKey: app.messageKey(app.current)
    function openFollowUp() { if (followUp.visible) reminder.open() }
    function read() { scroll.read() }
    onDisplayedKeyChanged: {
        if (reminder.visible) reminder.close()
        newsletter.plain = false
        preview.close()
        showAddress = false
        earlier.expanded = false
        scroll.contentY = 0
    }
    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        ReaderToolbar {
            id: toolbar
            visible: !reader.selecting
            app: reader.app
            mail: reader.mail
            readonly property int shift: reader.app.bottom ? 0 : reader.app.headerShift
            Layout.preferredHeight: 55 - shift
            Layout.bottomMargin: shift
            Layout.fillWidth: true
            Layout.leftMargin: 16 + (reader.app.narrow ? reader.app.leadingInset : 0)
            Layout.rightMargin: 16 + (reader.app.bottom ? 0 : reader.app.trailingInset)
        }
        SelectionActions {
            id: actions
            visible: reader.selecting
            selection: reader.app.sampleSelection
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16 + reader.app.trailingInset
            Layout.preferredHeight: 55 - toolbar.shift
            Layout.bottomMargin: toolbar.shift
        }
        Divider {
            Layout.bottomMargin: reader.app.bottom ? 0 : reader.app.tabSpace
            color: reader.mail.id && !reader.app.loaded && !reader.app.detailFailed
                ? theme.colors["accent-fill"] : theme.colors.divider
        }
        Item {
            visible: reader.selecting || !reader.mail.id
            Layout.fillWidth: true
            Layout.fillHeight: true
            ColumnLayout {
                anchors.centerIn: parent
                width: parent.width - 32
                spacing: 12
                EmptyState {
                    Layout.fillWidth: true
                    glyph: reader.selecting ? "layers" : "mail"
                    title: !reader.selecting ? qsTr("No conversation selected")
                        : reader.app.sampleSelection.count === 1 ? qsTr("1 conversation selected")
                        : qsTr("%1 conversations selected").arg(reader.app.sampleSelection.count)
                }
                Ink {
                    Layout.fillWidth: true
                    visible: reader.selecting
                    horizontalAlignment: Text.AlignHCenter
                    muted: true
                    text: !reader.app.sampleSelection.count ? qsTr("Select conversations from the list.")
                        : [...new Set(reader.app.sampleSelection.picked.map(m => m.account))].join(", ")
                }
                SelectionActions {
                    id: summaryActions
                    Layout.alignment: Qt.AlignHCenter
                    visible: reader.selecting && reader.app.sampleSelection.count > 0 &&
                        reader.width >= implicitWidth + 32 && reader.height >= 300
                    expanded: true
                    selection: reader.app.sampleSelection
                }
            }
        }
        MessageScroll {
            id: scroll
            objectName: "messageScroll"
            focus: true
            visible: !reader.selecting && !!reader.mail.id
            Layout.fillHeight: true
            Layout.fillWidth: true
            contentHeight: article.implicitHeight + 48
            ColumnLayout {
                id: article
                x: 24; y: 24
                width: scroll.width - 48
                spacing: 16
                RowLayout {
                    spacing: 12
                    Ink {
                        // Takes its natural width, so the label follows the subject.
                        Layout.fillWidth: true
                        Layout.maximumWidth: Math.ceil(implicitWidth)
                        styleName: "title"
                        maximumLineCount: 2
                        wrapMode: Text.Wrap
                        text: reader.mail.subject || qsTr("No subject")
                        Accessible.role: Accessible.Heading
                    }
                    LabelChip {
                        visible: !!reader.mail.label
                        name: reader.mail.label ?? ""
                        hue: reader.app.hueOf(reader.mail.label)
                    }
                    Item { Layout.fillWidth: true }
                    Ink {
                        objectName: "messageDate"
                        text: reader.mail.date ?? ""
                        muted: true
                    }
                }
                EarlierMessage {
                    id: earlier
                    visible: !!reader.mail.earlier
                    Layout.fillWidth: true
                    message: reader.mail.earlier ?? null
                }
                RowLayout {
                    spacing: 4
                    Avatar {
                        name: reader.sender.replace(/^the\s+/i, "")
                        color: theme.colors[reader.mail.sheet ? "chip-orange" : "chip-teal"]
                        Layout.rightMargin: 8
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Ink {
                            Layout.fillWidth: true
                            styleName: "ui-strong"
                            text: reader.outgoing ? qsTr("To %1").arg(reader.mail.sender || qsTr("No recipient")) : reader.mail.sender ?? ""
                        }
                        Ink {
                            Layout.fillWidth: true
                            styleName: "small"
                            muted: true
                            text: [reader.role === "drafts" ? qsTr("Draft") : reader.role === "sent" ? qsTr("Sent") : qsTr("To me"), reader.mail.account,
                                   reader.showAddress ? reader.mail.address : ""].filter(Boolean).join(" · ")
                        }
                    }
                    Ink {
                        Layout.rightMargin: 4
                        text: reader.mail.time ?? ""
                        styleName: "time"
                        muted: true
                    }
                    Tool {
                        objectName: "checkDraft"
                        visible: reader.draft && reader.app.draftChecksEnabled
                        action: reader.app.commands.checkDraft
                        glyph: "check"
                        glyphSize: 18
                        framed: true
                        iconOnly: reader.width < 560
                        showKeys: false
                    }
                    Tool {
                        id: followUp
                        objectName: "followUp"
                        visible: reader.app.followUpsEnabled && !reader.draft
                        iconOnly: reader.width < 560
                        framed: true
                        action: reader.app.commands.followUp
                        showKeys: false
                        glyph: "clock"
                        glyphSize: 18
                        onVisibleChanged: if (!visible) reminder.close()
                        ReminderPopover {
                            id: reminder
                            contact: reader.replyName
                            options: reader.app.readerPrefs?.options ?? ({})
                            onSchedule: (time, cancel) => {
                                if (followUp.visible && reader.app.scheduleReminder(time, cancel)) close()
                            }
                        }
                    }
                    Tool {
                        objectName: "star"
                        iconOnly: true
                        action: reader.app.commands.star
                        glyph: "star"
                        filled: !!reader.mail.starred
                        iconInk: theme.colors[filled ? "status-warning" : "text-primary"]
                    }
                    Tool {
                        visible: !!reader.mail.address
                        iconOnly: true
                        text: reader.showAddress ? qsTr("Hide address") : qsTr("Show address")
                        glyph: "chevron-down"
                        current: reader.showAddress
                        onClicked: reader.showAddress = !reader.showAddress
                    }
                }
                Tool {
                    visible: reader.app.detailFailed
                    text: qsTr("Couldn’t load message. Retry")
                    onClicked: reader.app.fetchDetail()
                }
                Newsletter {
                    id: newsletter
                    Layout.fillWidth: true
                    visible: !!sheet
                    sheet: reader.mail.sheet ?? null
                    messageSize: reader.app.messageSize
                }
                ColumnLayout {
                    objectName: "plainBody"
                    visible: reader.app.loaded && (!newsletter.sheet || newsletter.plain)
                    Layout.maximumWidth: 640
                    spacing: 14
                    Repeater {
                        model: (reader.mail.body ?? "").split(/\n{2,}/)
                        Ink {
                            required property string modelData
                            Layout.fillWidth: true
                            styleName: "reading"
                            font.pixelSize: reader.app.messageSize
                            lineHeight: Math.round(spec.height * font.pixelSize / spec.size)
                            text: modelData
                            wrapMode: Text.Wrap
                            elide: Text.ElideNone
                        }
                    }
                }
                Image {
                    visible: !!reader.mail.previewCover
                    Layout.fillWidth: true
                    objectName: "sampleCover"
                    Layout.preferredHeight: reader.app.coverHeight(article.width)
                    source: visible ? reader.cover : ""
                    fillMode: Image.PreserveAspectCrop
                    clip: true
                    // Paint only the four corner cutouts. Works with the software renderer too.
                    Repeater {
                        model: 4
                        Canvas {
                            required property int index
                            readonly property color surface: theme.colors["surface-window"]
                            width: theme.assets.sizes["radius-sm"]
                            height: width
                            x: index & 1 ? parent.width - width : 0
                            y: index & 2 ? parent.height - height : 0
                            onSurfaceChanged: requestPaint()
                            onPaint: {
                                const ctx = getContext("2d")
                                ctx.reset()
                                ctx.fillStyle = surface
                                ctx.translate(index & 1 ? width : 0, index & 2 ? height : 0)
                                ctx.scale(index & 1 ? -1 : 1, index & 2 ? -1 : 1)
                                ctx.beginPath()
                                ctx.moveTo(0, 0)
                                ctx.arc(width, width, width, Math.PI, 1.5 * Math.PI)
                                ctx.closePath()
                                ctx.fill()
                            }
                        }
                    }
                    Accessible.role: Accessible.Graphic
                    Accessible.name: qsTr("Cover illustration of mountains at sunrise")
                }
                Rectangle {
                    visible: reader.app.loaded && !!reader.mail.attachment
                    Layout.fillWidth: true
                    implicitHeight: 46
                    radius: theme.assets.sizes["radius-md"]
                    color: "transparent"
                    border.color: theme.colors.divider
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 4
                        spacing: 10
                        Glyph { name: "image" }
                        Ink { Layout.fillWidth: true; styleName: "ui-strong"; text: reader.mail.attachment ?? "" }
                        Ink {
                            muted: true
                            styleName: "small"
                            text: reader.mail.previewCover ? qsTr("%1 MB").arg(reader.mail.coverSizeMB) : qsTr("Unavailable")
                        }
                        Tool {
                            objectName: "previewAttachment"
                            visible: !!reader.mail.previewCover
                            plain: true
                            text: qsTr("Preview")
                            Accessible.name: qsTr("Preview %1").arg(reader.mail.attachment ?? "")
                            onClicked: preview.open()
                        }
                    }
                }
            }
        }
        Tool {
            visible: !reader.selecting && !!reader.mail.id
            Layout.fillWidth: true
            Layout.margins: 24
            Layout.topMargin: 8
            Layout.preferredHeight: 48
            framed: true
            muted: true
            objectName: "replyPrompt"
            text: reader.draft ? qsTr("Edit draft") : qsTr("Reply to %1").arg(reader.replyName)
            glyph: reader.draft ? "square-pen" : "reply"
            glyphSize: 18
            action: reader.app.commands.reply
        }
    }
    Sheet {
        id: preview
        objectName: "attachmentPreview"
        width: Math.min(900, parent.width - 64)
        height: (width - 24) * .35 + 24
        padding: 12
        contentItem: Image {
            objectName: "attachmentImage"
            source: preview.visible && reader.mail.previewCover ? reader.cover : ""
            fillMode: Image.PreserveAspectFit
            Accessible.role: Accessible.Graphic
            Accessible.name: reader.mail.attachment ?? ""
            TapHandler { onTapped: preview.close() }
        }
    }
}
