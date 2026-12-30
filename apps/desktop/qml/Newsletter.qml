import QtQuick
import QtQuick.Layouts
import "controls"

// Only the desktop adapter can issue a document URL.
ColumnLayout {
    id: pane
    required property var sheet
    required property int messageSize
    property bool plain: false
    property string documentUrl: ""
    property var service
    property Flickable viewport
    property int imageCount: 0
    property int shown: 0
    property bool busy: false
    signal showImages()
    signal privacy()
    property bool failed: false
    readonly property bool showText: plain || failed
    readonly property bool localPreview: !documentUrl && !!sheet
    readonly property bool fadingOut: outgoing.running
    // Older Qt versions do not expose the system motion preference.
    readonly property bool reduceMotion: !!Qt.styleHints.accessibility?.motionPreference
    function loadDocument() {
        motion.stop()
        failed = false
        if (!documentUrl) {
            plain = false
            browser.item?.stop()
            return
        }
        if (browser.item) {
            browser.item.documentUrl = documentUrl
        } else {
            browser.setSource("qrc:/web/MailWebView.qml",
                {profile: service.htmlProfile(), documentUrl: documentUrl})
        }
    }
    property bool initialized: false
    Component.onCompleted: {
        initialized = true
        loadDocument()
    }
    onPlainChanged: motion.stop()
    onDocumentUrlChanged: if (initialized) {
        // Only the paper survives the switch. Never retain the old message as a texture.
        if (!reduceMotion && !showText && paper.opacity > 0) {
            backing.height = paper.height
            backing.opacity = paper.opacity
            outgoing.restart()
        }
        loadDocument()
    }
    spacing: 16
    Rectangle {
        Layout.fillWidth: true
        opacity: pane.documentUrl || pane.sheet ? 1 : 0
        enabled: opacity > 0
        implicitHeight: Math.max(48, notice.implicitHeight + 12)
        radius: theme.assets.sizes["radius-md"]
        color: theme.colors["surface-raised"]
        border.color: theme.colors.divider
        RowLayout {
            id: notice
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 8
            spacing: 10
            Glyph { name: "image"; size: 16; ink: theme.colors["text-muted"] }
            Ink {
                objectName: "imageNotice"
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: {
                    if (pane.failed) return qsTr("Showing plain text. HTML unavailable.")
                    if (pane.shown > 0) return pane.shown < pane.imageCount ? qsTr("Some images blocked") : qsTr("Images shown")
                    if (pane.imageCount < 0) return qsTr("Remote images blocked")
                    if (pane.imageCount > 0 || pane.sheet?.imagesBlocked) return qsTr("Remote images blocked")
                    return pane.documentUrl ? qsTr("HTML message") : qsTr("Local preview")
                }
            }
            Tool {
                objectName: "showImagesOnce"
                visible: !!pane.documentUrl && !pane.showText && pane.imageCount !== 0 && !pane.shown
                enabled: !pane.busy
                plain: true
                text: qsTr("Show once")
                Accessible.description: qsTr("Load and save images locally for this message only. The sender may see that you opened it.")
                onClicked: pane.showImages()
            }
            Tool {
                objectName: "imagePrivacy"
                visible: !!pane.documentUrl
                iconOnly: true
                glyph: "shield"
                text: qsTr("Privacy and security")
                onClicked: pane.privacy()
            }
            Tool {
                objectName: "togglePlain"
                visible: !pane.failed
                plain: true
                text: pane.plain ? (pane.documentUrl ? qsTr("Show HTML") : qsTr("Show newsletter")) : qsTr("Show plain text")
                onClicked: pane.plain = !pane.plain
            }
        }
    }
    Item {
        visible: !pane.showText
        Layout.fillWidth: true
        // Leave room for the outgoing sheet without stretching the new WebEngine viewport.
        implicitHeight: Math.max(pane.fadingOut ? backing.height : 0, paper.height)
        Rectangle {
            id: backing
            width: parent.width
            radius: paper.radius
            color: theme.assets.palettes.light["surface-window"]
            opacity: 0
            NumberAnimation on opacity {
                id: outgoing
                running: false
                to: 0
                duration: 180
                easing.type: Easing.InQuad
            }
        }
        Rectangle {
            id: paper
            objectName: "newsletterSheet"
            width: parent.width
            height: (pane.localPreview ? article.implicitHeight : browser.height) + 48
            radius: theme.assets.sizes["radius-md"]
            // WebEngine paints an opaque white page. Fade its surround once,
            // without a second coat of white behind the web content.
            border.width: !pane.reduceMotion && pane.documentUrl && opacity < 1 ? 24 : 0
            border.color: backing.color
            color: border.width ? "transparent" : backing.color
            opacity: pane.localPreview || browser.showing ? 1 : 0
            Behavior on opacity {
                enabled: targetValue === 1 && !pane.localPreview
                SequentialAnimation {
                    // Load completion can precede the first Chromium paint.
                    // Without a fade, allow that paint before the instant reveal.
                    PauseAnimation { duration: pane.reduceMotion ? 32 : 0 }
                    NumberAnimation { duration: pane.reduceMotion ? 0 : 120; easing.type: Easing.InOutQuad }
                }
            }
        }
        Loader {
            id: browser
            readonly property bool showing: !!pane.documentUrl && !!item?.ready &&
                                             item.documentUrl.toString() === pane.documentUrl
            enabled: showing
            opacity: showing ? paper.opacity : 0
            anchors.centerIn: paper
            width: Math.max(1, parent.width - 48)
            // Chromium reports at least the viewport height. Shrink before measuring a shorter page.
            height: showing ? Math.min(4096, Math.max(80, Math.ceil(item?.contentsSize?.height ?? 0))) : 80
            onStatusChanged: if (status === Loader.Error) pane.failed = true
            onLoaded: {
                item.failed.connect(() => {
                    if (pane.documentUrl) pane.failed = true
                    browser.source = ""
                })
                item.zoomFactor = Qt.binding(() => pane.messageSize / 16)
            }
        }
        // WebEngine consumes wheel events even when its entire page fits.
        // Keep clicks and selection native. Hand vertical motion to the
        // enclosing reader except within an oversized document.
        MouseArea {
            id: motion
            anchors.fill: browser
            enabled: !!pane.viewport && browser.enabled
            acceptedButtons: Qt.NoButton
            // Linux touchpads can end a swipe without sending momentum.
            // Estimate release speed only while the outer reader owns the
            // whole document. WebEngine handles its own oversized pages.
            property real velocity: 0
            property double lastUpdate: 0
            property bool coasting: false
            property bool outerGesture: false
            function stop() {
                if (coasting && pane.viewport) pane.viewport.cancelFlick()
                coasting = false
                velocity = 0
                lastUpdate = 0
            }
            onEnabledChanged: if (!enabled) stop()
            Component.onDestruction: stop()
            onWheel: wheel => {
                const flick = pane.viewport
                const page = browser.item
                const now = Date.now()
                if (wheel.phase === Qt.ScrollBegin || wheel.phase === Qt.ScrollMomentum ||
                        wheel.phase === Qt.NoScrollPhase) stop()
                if (wheel.phase === Qt.ScrollBegin) outerGesture = false
                if (wheel.phase === Qt.ScrollEnd && outerGesture && !lastUpdate) {
                    outerGesture = false
                    wheel.accepted = true
                    return
                }
                if (wheel.phase === Qt.ScrollEnd && lastUpdate) {
                    const speed = velocity
                    const recent = now - lastUpdate < 80
                    stop()
                    if (recent && Math.abs(speed) >= 200) {
                        coasting = true
                        flick.flick(0, speed)
                    }
                    wheel.accepted = true
                    return
                }
                const delta = wheel.pixelDelta.y || wheel.angleDelta.y * 0.5
                const top = browser.mapToItem(flick, 0, 0).y
                const remaining = page.contentsSize.height - page.height - page.scrollPosition.y
                if (!delta || (delta < 0 && top <= 0 && remaining > 1) ||
                        (delta > 0 && page.scrollPosition.y > 0 && top + page.height >= flick.height)) {
                    // WebEngine needs a complete gesture. If the reader
                    // took the start, forward only ordinary pixel deltas.
                    wheel.accepted = outerGesture && !!wheel.pixelDelta.y &&
                        (wheel.phase === Qt.ScrollUpdate || wheel.phase === Qt.ScrollMomentum) &&
                        pane.service.scrollHtml(page, Qt.point(wheel.x, wheel.y), wheel.pixelDelta.y)
                    return
                }
                if (wheel.phase === Qt.ScrollBegin || wheel.phase === Qt.ScrollUpdate)
                    outerGesture = true
                if (Qt.platform.os === "linux" && wheel.pixelDelta.y &&
                        page.contentsSize.height <= page.height + 1 &&
                        (wheel.phase === Qt.ScrollBegin || wheel.phase === Qt.ScrollUpdate)) {
                    const elapsed = now - lastUpdate
                    if (lastUpdate && elapsed < 80)
                        velocity = Math.max(-3000, Math.min(3000, delta * 1000 / Math.max(16, elapsed)))
                    else velocity = 0
                    lastUpdate = now
                }
                if (flick.flicking) flick.cancelFlick()
                const limit = Math.max(0, flick.contentHeight - flick.height)
                flick.contentY = Math.max(0, Math.min(limit, flick.contentY - delta))
                wheel.accepted = true
            }
        }
        ColumnLayout {
            id: article
            visible: pane.localPreview
            width: parent.width - 48
            anchors.centerIn: parent
            spacing: 12
            Ink {
                objectName: "newsletterTitle"
                Layout.fillWidth: true
                color: theme.assets.palettes.light["text-primary"]
                text: pane.sheet?.heading ?? ""
                font.family: "Georgia"
                font.weight: Font.Bold
                font.pixelSize: 28
                lineHeight: 36
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
            }
            Repeater {
                model: pane.sheet?.paragraphs ?? []
                Ink {
                    required property string modelData
                    Layout.fillWidth: true
                    Layout.maximumWidth: 480
                    Layout.alignment: Qt.AlignHCenter
                    styleName: "reading"
                    font.pixelSize: pane.messageSize
                    lineHeight: Math.round(spec.height * font.pixelSize / spec.size)
                    color: theme.assets.palettes.light["text-primary"]
                    text: modelData
                    wrapMode: Text.Wrap
                    horizontalAlignment: Text.AlignHCenter
                }
            }
        }
    }
}
